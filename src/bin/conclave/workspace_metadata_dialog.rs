//! Exact, local-only, reviewed roster metadata export from General Settings.
use super::*;
use conclave::workspace_metadata::MetadataReview;
use gpui_kit::component::{ActiveTheme, WindowExt as _, dialog::DialogId};

pub(super) struct MetadataDialog {
    handle: DialogId,
    scope: app_settings::SettingsScopePin,
    path: Entity<InputState>,
    review: Option<MetadataReview>,
    error: Option<String>,
}
impl View {
    fn metadata_route_open(&self, cx: &App) -> bool {
        cfg!(target_os = "linux")
            && self.app_settings_open
            && self.app_settings_page(cx) == AppSettingsPage::General
            && !self.vault_busy
            && !self.adding
            && !self.room_creating
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
            && self.rename_dialog.is_none()
            && self.clear_account_dialog.is_none()
            && self.remove_unused_dialog.is_none()
            && self.sections_dialog.is_none()
            && self.install_account_dialog.is_none()
            && self.group_final_dialog.is_none()
            && self.room_caps_dialog.is_none()
            && self.room_rename_dialog.is_none()
            && self.saved_document.is_none()
            && self.memory_migration_dialog.is_none()
            && self.dot_batch_dialog.is_none()
    }
    fn metadata_dialog_matches(&self, handle: DialogId) -> bool {
        self.metadata_dialog
            .as_ref()
            .is_some_and(|d| d.handle == handle)
    }
    fn metadata_scope_current(&self, handle: DialogId, cx: &App) -> bool {
        self.metadata_route_open(cx)
            && self
                .metadata_dialog
                .as_ref()
                .is_some_and(|d| d.handle == handle && d.scope == self.app_settings_scope_pin(cx))
    }
    pub(super) fn close_metadata_dialog(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = self.metadata_dialog.take() {
            w.close_dialog_by_id(d.handle, cx);
            cx.notify();
        }
    }
    pub(super) fn open_metadata_dialog(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.metadata_dialog.is_some() || !self.metadata_route_open(cx) {
            return;
        }
        let scope = self.app_settings_scope_pin(cx);
        let path =
            cx.new(|cx| InputState::new(w, cx).placeholder("New absolute .json output path"));
        cx.observe(&path, |this, observed, cx| {
            if let Some(d) = this
                .metadata_dialog
                .as_mut()
                .filter(|d| d.path.entity_id() == observed.entity_id())
                && d.review.as_ref().is_some_and(|r| {
                    r.summary().destination.to_str() != Some(d.path.read(cx).value().as_ref())
                })
            {
                d.review = None;
                d.error = None;
            }
            cx.notify();
        })
        .detach();
        let weak = cx.weak_entity();
        let handle_cell = std::rc::Rc::new(std::cell::Cell::new(None));
        let close_id = handle_cell.clone();
        let focus_once = std::rc::Rc::new(std::cell::Cell::new(true));
        let handle = w.open_dialog(cx, move |dialog, window, app| {
            let Some(handle) = close_id.get() else {
                return dialog;
            };
            let body = weak.upgrade().map(|entity| {
                entity.update(app, |v, cx| {
                    if !v.metadata_dialog_matches(handle) {
                        return div().into_any_element();
                    }
                    if focus_once.replace(false)
                        && let Some(input) = v.metadata_dialog.as_ref().map(|d| d.path.clone())
                    {
                        let weak_focus = weak.clone();
                        window.defer(cx, move |w, cx| {
                            if weak_focus
                                .upgrade()
                                .is_some_and(|e| e.read(cx).metadata_dialog_matches(handle))
                            {
                                input.read(cx).focus_handle(cx).focus(w, cx);
                            }
                        });
                    }
                    v.metadata_dialog_body(cx).into_any_element()
                })
            });
            let footer = weak.upgrade().map(|entity| {
                entity.update(app, |v, cx| {
                    if !v.metadata_dialog_matches(handle) {
                        return div().into_any_element();
                    }
                    let current = v.metadata_scope_current(handle, cx);
                    let d = v.metadata_dialog.as_ref().unwrap();
                    let reviewed = current
                        && d.review.as_ref().is_some_and(|r| {
                            r.summary().destination.to_str()
                                == Some(d.path.read(cx).value().as_ref())
                        });
                    h_flex()
                        .gap_2()
                        .flex_wrap()
                        .child(Button::new("metadata-cancel").label("Cancel").on_click(
                            cx.listener(move |v, _, w, cx| {
                                if v.metadata_dialog_matches(handle) {
                                    v.close_metadata_dialog(w, cx);
                                }
                            }),
                        ))
                        .child(
                            Button::new("metadata-review")
                                .label("Review JSON")
                                .disabled(!current || reviewed)
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    v.review_metadata_dialog(handle, cx)
                                })),
                        )
                        .child(
                            Button::new("metadata-confirm")
                                .primary()
                                .label("Save reviewed JSON")
                                .disabled(!reviewed)
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    v.confirm_metadata_dialog(handle, w, cx)
                                })),
                        )
                        .into_any_element()
                })
            });
            let on_close = weak.clone();
            dialog
                .title("Export workspace metadata")
                .width(window.rem_size() * 36.)
                .overlay_closable(false)
                .child(body.unwrap_or_else(|| div().into_any_element()))
                .footer(footer.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, _, app| {
                    let _ = on_close.update(app, |v, cx| {
                        if v.metadata_dialog_matches(handle) {
                            v.metadata_dialog = None;
                            cx.notify();
                        }
                    });
                })
        });
        handle_cell.set(Some(handle));
        self.metadata_dialog = Some(MetadataDialog {
            handle,
            scope,
            path,
            review: None,
            error: None,
        });
        cx.notify();
    }
    fn metadata_dialog_body(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = v_flex().id("metadata-dialog-body").gap_2().test_support();
        let Some(d) = self.metadata_dialog.as_ref() else {
            return body;
        };
        body=body.child(div().text_sm().child("Only local names, UUIDs, provider labels, pin flags and group membership/mode are included. No messages, credentials, routes, endpoints or remote IDs. Names can contain sensitive text you chose; review them before saving. This is not a backup or import file."))
            .child(div().id("metadata-path").test_support().child(Input::new(&d.path)));
        if !self.metadata_scope_current(d.handle, cx) {
            return body.child(
                div()
                    .text_sm()
                    .child("Settings changed. Close this review and reopen it."),
            );
        }
        if let Some(review) = &d.review {
            let summary = review.summary();
            body = body
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!(
                            "{} accounts · {} groups · {} bytes · exact review SHA-256 {}",
                            summary.account_count,
                            summary.group_count,
                            summary.bytes,
                            summary.approval_sha256
                        )),
                )
                .child(
                    div()
                        .id("metadata-json-preview")
                        .max_h(rems(12.))
                        .overflow_y_scroll()
                        .child(
                            div()
                                .text_sm()
                                .child(review.json().to_owned())
                                .test_text(review.json().to_owned()),
                        )
                        .test_support(),
                );
        }
        if let Some(error) = &d.error {
            body = body.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(error.clone()),
            );
        }
        body
    }
    fn review_metadata_dialog(&mut self, handle: DialogId, cx: &mut Context<Self>) {
        if !self.metadata_dialog_matches(handle) {
            return;
        }
        let current = self.metadata_scope_current(handle, cx);
        let d = self.metadata_dialog.as_ref().unwrap();
        let result = if current {
            MetadataReview::prepare(
                &self.data,
                &std::path::PathBuf::from(d.path.read(cx).value().as_ref()),
            )
        } else {
            Err(Error::Conflict)
        };
        let d = self.metadata_dialog.as_mut().unwrap();
        match result {
            Ok(r) => {
                d.review = Some(r);
                d.error = None;
            }
            Err(e) => {
                d.review = None;
                d.error = Some(format!("Metadata review unavailable: {e}"));
            }
        }
        cx.notify();
    }
    fn confirm_metadata_dialog(
        &mut self,
        handle: DialogId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.metadata_dialog_matches(handle) {
            return;
        }
        let current = self.metadata_scope_current(handle, cx);
        let d = self.metadata_dialog.as_mut().unwrap();
        let Some(review) = d.review.take() else {
            return;
        };
        let result = if current
            && review.summary().destination.to_str() == Some(d.path.read(cx).value().as_ref())
        {
            review.save(&self.data, &review.summary().approval_sha256)
        } else {
            Err(Error::Conflict)
        };
        match result {
            Ok(()) => {
                self.status = "Reviewed workspace metadata saved locally. Nothing uploaded.".into();
                self.close_metadata_dialog(w, cx);
            }
            Err(e) => {
                d.error = Some(format!("Metadata not saved: {e}. Review again."));
                cx.notify();
            }
        }
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, rc::Rc};
    #[::core::prelude::v1::test]
    fn native_metadata_settings_exact_preview_and_save() {
        std::thread::Builder::new()
            .name("metadata-settings-fixture".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise)
            .unwrap()
            .join()
            .unwrap();
    }
    fn exercise() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let state_path = root.join("workspace.json");
        let output = root.join("approved.json");
        let other = root.join("unapproved.json");
        let store = Store::new(state_path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut a = Account::new(
            "Fixture member",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        a.remote_profile = Some("PRIVATE-PROFILE".into());
        a.remote_room = Some("PRIVATE-ROOM".into());
        let id = a.id;
        data.add_account(a).unwrap();
        data.create_owned_room("Fixture group", vec![id], RoomMode::Manual)
            .unwrap();
        data.append(
            id,
            Message::new(
                Role::Assistant,
                "PRIVATE-CHAT".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
        store.save(&data).unwrap();
        let before = std::fs::read(&state_path).unwrap();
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
                        size: size(px(1024.), px(768.)),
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
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click("app-settings-open", cx);
            crate::app_settings::click_settings_page(w, "General & Security", cx);
            let state = view.read(cx).app_settings_state.clone();
            state.read(cx).focus_handle(cx).focus(w, cx);
            w.input("metadata", cx);
            w.render_frame(cx);
            assert!(w.find("metadata-export-open").visible());
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click("metadata-export-open", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.find("metadata-dialog-body").visible());
            assert_eq!(w.find("metadata-confirm").disabled(), Some(true));
            view.update(cx, |v, cx| {
                let input = v.metadata_dialog.as_ref().unwrap().path.clone();
                input.update(cx, |i, cx| i.set_value(other.to_str().unwrap(), w, cx));
                cx.notify();
            });
            w.render_frame(cx);
            w.click("metadata-review", cx);
            assert!(w.find("metadata-json-preview").visible());
            let text = view
                .read(cx)
                .metadata_dialog
                .as_ref()
                .unwrap()
                .review
                .as_ref()
                .unwrap()
                .json();
            assert!(!text.contains("PRIVATE-"));
            assert!(text.contains("Fixture member"));
            assert!(!other.exists());
            view.update(cx, |v, cx| {
                let input = v.metadata_dialog.as_ref().unwrap().path.clone();
                input.update(cx, |i, cx| i.set_value(output.to_str().unwrap(), w, cx));
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(w.find("metadata-confirm").disabled(), Some(true));
            assert!(!other.exists());
            assert!(!output.exists());
            w.click("metadata-review", cx);
        })
        .unwrap();
        cx.run_until_parked();
        let approved = cx
            .update_window(handle, |_, w, cx| {
                w.render_frame(cx);
                let approved = view
                    .read(cx)
                    .metadata_dialog
                    .as_ref()
                    .unwrap()
                    .review
                    .as_ref()
                    .unwrap()
                    .json()
                    .to_owned();
                assert!(w.find("metadata-json-preview").visible());
                w.click("metadata-confirm", cx);
                approved
            })
            .unwrap();
        cx.run_until_parked();
        assert_eq!(std::fs::read_to_string(&output).unwrap(), approved);
        assert!(!other.exists());
        assert_eq!(std::fs::read(&state_path).unwrap(), before);
        cx.update(|app| {
            assert!(view.read(app).metadata_dialog.is_none());
            assert!(view.read(app).credentials.get(id).is_none());
            assert!(view.read(app).busy.is_empty());
        });
    }
}
