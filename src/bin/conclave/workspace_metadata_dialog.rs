//! Exact, local-only, reviewed roster metadata export from General Settings.
use super::*;
use conclave::workspace_metadata::MetadataReview;
use gpui_kit::component::{ActiveTheme, WindowExt as _, dialog::DialogId};

#[derive(Clone, PartialEq, Eq)]
struct MetadataOrigin {
    selection: Selection,
    management: bool,
    navigation: Id,
    selected_lifecycle: Option<Id>,
}
#[derive(Clone, PartialEq, Eq)]
struct MetadataActionPin {
    handle: DialogId,
    generation: Id,
    path: String,
}

pub(super) struct MetadataDialog {
    handle: DialogId,
    scope: app_settings::SettingsScopePin,
    origin: MetadataOrigin,
    path: Entity<InputState>,
    path_value: String,
    generation: Id,
    chooser: Option<MetadataActionPin>,
    chooser_status: Option<&'static str>,
    review: Option<MetadataReview>,
    error: Option<String>,
}
impl MetadataDialog {
    fn action_pin(&self, cx: &App) -> MetadataActionPin {
        MetadataActionPin {
            handle: self.handle,
            generation: self.generation,
            path: self.path.read(cx).value().to_string(),
        }
    }
    fn retire_actions(&mut self) {
        self.generation = Id::new_v4();
        self.chooser = None;
        self.review = None;
    }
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
    fn metadata_origin(&self) -> Option<MetadataOrigin> {
        // This is a workspace-wide local export, not an active account
        // operation. Real lifecycle commits also renew the Settings scope.
        let selected_lifecycle = match self.selection {
            Selection::Account(id) => self.data.account_lifecycle_revision(id).ok()?,
            _ => None,
        };
        Some(MetadataOrigin {
            selection: self.selection,
            management: self.group_management,
            navigation: self.profile_switch_route_generation,
            selected_lifecycle,
        })
    }
    fn metadata_scope_current(&self, handle: DialogId, cx: &App) -> bool {
        self.metadata_route_open(cx)
            && self.metadata_dialog.as_ref().is_some_and(|d| {
                d.handle == handle
                    && d.scope == self.app_settings_scope_pin(cx)
                    && self.metadata_origin().as_ref() == Some(&d.origin)
            })
    }
    fn metadata_action_current(&self, pin: &MetadataActionPin, cx: &App) -> bool {
        self.metadata_scope_current(pin.handle, cx)
            && self
                .metadata_dialog
                .as_ref()
                .is_some_and(|d| d.action_pin(cx) == *pin)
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
        let Some(origin) = self.metadata_origin() else {
            return;
        };
        let scope = self.app_settings_scope_pin(cx);
        let path =
            cx.new(|cx| InputState::new(w, cx).placeholder("New absolute .json output path"));
        cx.observe(&path, |this, observed, cx| {
            if let Some(d) = this
                .metadata_dialog
                .as_mut()
                .filter(|d| d.path.entity_id() == observed.entity_id())
            {
                let value = d.path.read(cx).value().to_string();
                if value != d.path_value {
                    d.path_value = value;
                    d.retire_actions();
                    d.error = None;
                    d.chooser_status = None;
                }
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
                    let pin = d.action_pin(cx);
                    let review_pin = pin.clone();
                    let pending = d.chooser.is_some();
                    let approval = d
                        .review
                        .as_ref()
                        .filter(|r| {
                            current
                                && !pending
                                && r.summary().destination.to_str() == Some(pin.path.as_str())
                        })
                        .map(|r| r.summary().approval_sha256.clone());
                    let reviewed = approval.is_some();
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
                                .disabled(!current || pending || reviewed)
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    v.review_metadata_dialog(&review_pin, cx)
                                })),
                        )
                        .child(
                            Button::new("metadata-confirm")
                                .primary()
                                .label("Save reviewed JSON")
                                .disabled(!reviewed)
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    if let Some(approval) = &approval {
                                        v.confirm_metadata_dialog(&pin, approval, w, cx)
                                    }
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
            origin,
            path,
            path_value: String::new(),
            generation: Id::new_v4(),
            chooser: None,
            chooser_status: None,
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
        let current = self.metadata_scope_current(d.handle, cx);
        let pin = d.action_pin(cx);
        let pending = d.chooser.is_some();
        body=body.child(div().text_sm().child("Only local names, UUIDs, provider labels, pin flags and group membership/mode are included. No messages, credentials, routes, endpoints or remote IDs. Names can contain sensitive text you chose; review them before saving. This is not a backup or import file."))
            .child(h_flex().min_w_0().gap_2().items_center()
                .child(div().id("metadata-path").flex_1().min_w_0().test_support().child(Input::new(&d.path)))
                .child(Button::new("metadata-choose-destination").small()
                    .label(if pending {"Choosing…"} else {"Choose…"}).disabled(!current || pending)
                    .on_click(cx.listener(move |v,_,w,cx| v.choose_metadata_destination(&pin,w,cx)))));
        if !current {
            return body.child(
                div()
                    .text_sm()
                    .child("Settings changed. Close this review and reopen it."),
            );
        }
        if let Some(status) = d.chooser_status {
            body = body.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(status),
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
    fn choose_metadata_destination(
        &mut self,
        pin: &MetadataActionPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.metadata_action_current(pin, cx) {
            return;
        }
        let d = self.metadata_dialog.as_mut().unwrap();
        if d.chooser.is_some() {
            return;
        }
        // A new chooser retires the old destination review. It only fills
        // the field; Review JSON and Save reviewed JSON remain separate.
        d.retire_actions();
        d.path_value = pin.path.clone();
        d.error = None;
        let Some(dirs) = directories::BaseDirs::new() else {
            d.chooser_status =
                Some("No local home directory for the system Save chooser. Nothing saved.");
            cx.notify();
            return;
        };
        let pending = d.action_pin(cx);
        d.chooser = Some(pending.clone());
        d.chooser_status = Some("Choose a new local JSON file. Nothing saved.");
        let response = cx.prompt_for_new_path(dirs.home_dir(), Some("workspace.json"));
        cx.notify();
        cx.spawn_in(w, async move |weak, cx| {
            let result = match response.await {
                Ok(Ok(path)) => Ok(path),
                _ => Err(()),
            };
            let _ = weak.update_in(cx, |v, w, cx| {
                v.finish_metadata_destination(&pending, result, w, cx)
            });
        })
        .detach();
    }
    fn finish_metadata_destination(
        &mut self,
        pin: &MetadataActionPin,
        result: std::result::Result<Option<std::path::PathBuf>, ()>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self
            .metadata_dialog
            .as_ref()
            .is_some_and(|d| d.chooser.as_ref() == Some(pin))
        {
            return;
        }
        let current = self.metadata_action_current(pin, cx);
        let d = self.metadata_dialog.as_mut().unwrap();
        d.retire_actions();
        if !current {
            d.chooser_status = Some("Settings or destination changed. Nothing saved.");
            cx.notify();
            return;
        }
        d.chooser_status = Some(match result {
            Ok(Some(path)) => {
                use std::path::Component;
                let value = path.to_str().filter(|raw| {
                    path.is_absolute()
                        && raw.len() <= 4096
                        && !raw.chars().any(char::is_control)
                        && !raw.split('/').any(|p| matches!(p, "." | ".."))
                        && path.extension().and_then(|s| s.to_str()) == Some("json")
                        && !path.components().any(|c| {
                            matches!(
                                c,
                                Component::ParentDir | Component::CurDir | Component::Prefix(_)
                            )
                        })
                });
                if let Some(value) = value {
                    d.path.update(cx, |i, cx| i.set_value(value, w, cx));
                    if d.path.read(cx).value().as_ref() == value {
                        d.path_value = value.to_owned();
                        "Destination selected. Review JSON before saving."
                    } else {
                        d.path.update(cx, |i, cx| i.set_value(&pin.path, w, cx));
                        d.path_value = d.path.read(cx).value().to_string();
                        "Choose a path that can be represented exactly. Nothing saved."
                    }
                } else {
                    "Choose a new absolute JSON (.json) path. Nothing saved."
                }
            }
            Ok(None) => "Save chooser cancelled. Nothing saved.",
            Err(()) => {
                #[cfg(target_os = "linux")]
                {
                    "System Save chooser unavailable. Check XDG desktop portal FileChooser support. Nothing saved."
                }
                #[cfg(not(target_os = "linux"))]
                {
                    "System Save chooser unavailable. Nothing saved."
                }
            }
        });
        cx.notify();
    }
    fn review_metadata_dialog(&mut self, pin: &MetadataActionPin, cx: &mut Context<Self>) {
        if !self.metadata_action_current(pin, cx)
            || self
                .metadata_dialog
                .as_ref()
                .is_some_and(|d| d.chooser.is_some())
        {
            return;
        }
        let result = MetadataReview::prepare(&self.data, std::path::Path::new(&pin.path));
        let d = self.metadata_dialog.as_mut().unwrap();
        d.retire_actions();
        d.path_value = pin.path.clone();
        d.chooser_status = None;
        match result {
            Ok(r) => {
                d.review = Some(r);
                d.error = None;
            }
            Err(e) => {
                d.error = Some(format!("Metadata review unavailable: {e}"));
            }
        }
        cx.notify();
    }
    fn confirm_metadata_dialog(
        &mut self,
        pin: &MetadataActionPin,
        approval: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The old handle-only handler could take a replacement review in
        // the same dialog. Verify the exact painted approval before take.
        if !self.metadata_dialog.as_ref().is_some_and(|d| {
            d.handle == pin.handle
                && d.generation == pin.generation
                && d.review
                    .as_ref()
                    .is_some_and(|r| r.summary().approval_sha256 == approval)
        }) {
            return;
        }
        let current = self.metadata_action_current(pin, cx);
        let d = self.metadata_dialog.as_mut().unwrap();
        let review = d.review.take().unwrap();
        let result = if current
            && d.chooser.is_none()
            && review.summary().destination.to_str() == Some(pin.path.as_str())
        {
            review.save(&self.data, approval)
        } else {
            Err(Error::Conflict)
        };
        d.retire_actions();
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
    fn native_metadata_system_save_chooser_exact_scope() {
        std::thread::Builder::new()
            .name("metadata-save-chooser-fixture".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                let dispatcher = gpui_kit::TestDispatcher::new(0);
                let mut cx =
                    gpui_kit::TestAppContext::build(dispatcher, Some("metadata-save-chooser"));
                exercise_chooser(&mut cx);
                cx.run_until_parked();
                cx.quit();
                cx.run_until_parked();
            })
            .unwrap()
            .join()
            .unwrap();
    }
    fn exercise_chooser(cx: &mut gpui_kit::TestAppContext) {
        use conclave::account_lifecycle::{LifecycleReview, LifecycleState};
        use std::path::PathBuf;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let output = dir.path().join("approved.json");
        let stale = dir.path().join("stale.json");
        let edited = dir.path().join("edited.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let account = Account::new(
            "Synthetic direct",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let direct = account.id;
        data.add_account(account).unwrap();
        let mut member = Account::new(
            "Synthetic member",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        member.remote_profile = Some("PRIVATE-PROFILE".into());
        member.remote_room = Some("PRIVATE-ROOM".into());
        let member_id = member.id;
        data.add_account(member).unwrap();
        data.create_owned_room("Synthetic group", vec![member_id], RoomMode::Manual)
            .unwrap();
        data.append(
            member_id,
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
        let baseline = std::fs::read(&path).unwrap();
        let cell = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = cell.clone();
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
        let window = cx.update(|app| app.windows().last().copied()).unwrap();
        let view = cell.borrow_mut().take().unwrap();
        drop(opening);
        let open_settings = |cx: &mut gpui_kit::TestAppContext| {
            cx.update_window(window, |_, w, app| {
                view.update(app, |v, cx| {
                    v.navigate(Selection::Account(direct), w, cx);
                    v.open_app_settings(w, cx);
                });
                w.render_frame(app);
                crate::app_settings::click_settings_page(w, "General & Security", app);
            })
            .unwrap();
            cx.run_until_parked();
        };
        let open = |cx: &mut gpui_kit::TestAppContext| {
            cx.update_window(window, |_, w, app| {
                view.update(app, |v, cx| v.open_metadata_dialog(w, cx));
                w.render_frame(app);
                assert!(w.find("metadata-dialog-body").visible());
            })
            .unwrap();
            cx.run_until_parked();
        };
        let close = |cx: &mut gpui_kit::TestAppContext| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                w.click("metadata-cancel", app);
                assert!(view.read(app).metadata_dialog.is_none());
            })
            .unwrap();
            cx.run_until_parked();
        };
        let choose = |cx: &mut gpui_kit::TestAppContext| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                assert!(w.find("metadata-choose-destination").visible());
                w.click("metadata-choose-destination", app);
                assert!(
                    view.read(app)
                        .metadata_dialog
                        .as_ref()
                        .unwrap()
                        .chooser
                        .is_some()
                );
                w.render_frame(app);
                for control in [
                    "metadata-choose-destination",
                    "metadata-review",
                    "metadata-confirm",
                ] {
                    assert_eq!(w.find(control).disabled(), Some(true));
                }
            })
            .unwrap();
            assert!(cx.did_prompt_for_new_path());
        };
        let answer = |cx: &mut gpui_kit::TestAppContext, path: Option<PathBuf>| {
            cx.simulate_new_path_selection(|_| path);
            cx.run_until_parked();
        };
        let empty = |cx: &mut gpui_kit::TestAppContext| {
            cx.update(|app| {
                let v = view.read(app);
                let d = v.metadata_dialog.as_ref().unwrap();
                assert!(
                    d.chooser.is_none()
                        && d.review.is_none()
                        && d.path.read(app).value().is_empty()
                );
                assert!(!output.exists() && !stale.exists() && !edited.exists());
                assert_eq!(std::fs::read(&path).unwrap(), baseline);
                assert!(
                    v.credentials.is_empty()
                        && v.busy.is_empty()
                        && v.dot_watch.is_none()
                        && v.dot_live.is_none()
                );
            })
        };
        open_settings(cx);
        open(cx);
        choose(cx);
        answer(cx, None);
        empty(cx);
        cx.update(|app| {
            assert!(
                view.read(app)
                    .metadata_dialog
                    .as_ref()
                    .unwrap()
                    .chooser_status
                    .unwrap()
                    .contains("cancelled")
            )
        });
        choose(cx);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                let pin = v.metadata_dialog.as_ref().unwrap().chooser.clone().unwrap();
                v.finish_metadata_destination(&pin, Err(()), w, cx);
                assert!(
                    v.metadata_dialog
                        .as_ref()
                        .unwrap()
                        .chooser_status
                        .unwrap()
                        .contains("FileChooser support")
                );
            });
        })
        .unwrap();
        answer(cx, Some(stale.clone()));
        empty(cx);
        choose(cx);
        answer(cx, Some(PathBuf::from("relative.json")));
        empty(cx);
        // Real input notifications in separate turns make edit ABA stale.
        choose(cx);
        for value in [edited.to_str().unwrap(), ""] {
            cx.update_window(window, |_, w, app| {
                view.update(app, |v, cx| {
                    v.metadata_dialog
                        .as_ref()
                        .unwrap()
                        .path
                        .update(cx, |i, cx| i.set_value(value, w, cx))
                });
            })
            .unwrap();
            cx.run_until_parked();
        }
        answer(cx, Some(stale.clone()));
        empty(cx);
        choose(cx);
        close(cx);
        open(cx);
        answer(cx, Some(stale.clone()));
        empty(cx);
        // Settings query ABA renews the real Settings scope generation.
        choose(cx);
        for query in ["metadata", ""] {
            cx.update_window(window, |_, w, app| {
                view.update(app, |v, cx| {
                    v.app_settings_state
                        .update(cx, |state, cx| state.set_query(query, w, cx))
                });
            })
            .unwrap();
            cx.run_until_parked();
        }
        answer(cx, Some(stale.clone()));
        empty(cx);
        close(cx);
        open(cx);
        choose(cx);
        // Navigate away and return to the same origin without any provider.
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| v.navigate(Selection::Workspace, w, cx));
        })
        .unwrap();
        open_settings(cx);
        open(cx);
        answer(cx, Some(stale.clone()));
        empty(cx);
        choose(cx);
        // Exact same selected local Account but changed persistent lifecycle
        // revision. Apply Archive/Restore in an isolated temporary snapshot,
        // not the live workspace; no actual lifecycle operation on user data.
        cx.update(|app| {
            view.update(app, |v, _| {
                let temp = tempfile::tempdir().unwrap();
                let store = Store::new(temp.path().join("fixture.json")).lock().unwrap();
                let mut next = v.data.clone();
                store.save(&next).unwrap();
                for state in [LifecycleState::Archived, LifecycleState::Active] {
                    let protected = Default::default();
                    let review =
                        LifecycleReview::prepare(&next, &v.credentials, direct, state, &protected)
                            .unwrap();
                    let approval = review.id();
                    store
                        .confirm_account_lifecycle(
                            &mut next,
                            &v.credentials,
                            review,
                            approval,
                            &protected,
                        )
                        .unwrap();
                }
                assert_ne!(
                    next.account_lifecycle_revision(direct).unwrap(),
                    v.data.account_lifecycle_revision(direct).unwrap()
                );
                v.data = next;
            })
        });
        answer(cx, Some(stale.clone()));
        empty(cx);
        close(cx);
        open(cx);
        choose(cx);
        answer(cx, Some(output.clone()));
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            let d = view.read(app).metadata_dialog.as_ref().unwrap();
            assert_eq!(d.path.read(app).value().as_ref(), output.to_str().unwrap());
            assert!(d.review.is_none() && !output.exists());
            assert_eq!(w.find("metadata-confirm").disabled(), Some(true));
            w.click("metadata-review", app);
            w.render_frame(app);
            assert!(
                view.read(app)
                    .metadata_dialog
                    .as_ref()
                    .unwrap()
                    .review
                    .is_some()
            );
            // Exact public metadata changes after Review: core digest rejects
            // the old approval atomically. No destination created.
            view.update(app, |v, _| {
                v.data.account_mut(direct).unwrap().name = "Changed public name".into()
            });
            w.click("metadata-confirm", app);
            assert!(!output.exists());
            assert!(
                view.read(app)
                    .metadata_dialog
                    .as_ref()
                    .unwrap()
                    .error
                    .as_ref()
                    .unwrap()
                    .contains("Metadata not saved")
            );
            w.render_frame(app);
            w.click("metadata-review", app);
            w.render_frame(app);
            let json = view
                .read(app)
                .metadata_dialog
                .as_ref()
                .unwrap()
                .review
                .as_ref()
                .unwrap()
                .json()
                .to_owned();
            assert!(json.contains("Changed public name") && json.contains("Synthetic group"));
            assert!(!json.contains("PRIVATE-"));
            assert!(!output.exists());
            w.click("metadata-confirm", app);
            assert_eq!(std::fs::read_to_string(&output).unwrap(), json);
            assert!(view.read(app).metadata_dialog.is_none());
        })
        .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        assert!(!stale.exists() && !edited.exists());
    }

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
            let (old_pin, old_approval) = {
                let d = view.read(cx).metadata_dialog.as_ref().unwrap();
                (
                    d.action_pin(cx),
                    d.review.as_ref().unwrap().summary().approval_sha256.clone(),
                )
            };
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
            w.render_frame(cx);
            // Old painted same-dialog confirm carried only handle before
            // this fix and would take the replacement review unconditionally.
            view.update(cx, |v, cx| {
                v.confirm_metadata_dialog(&old_pin, &old_approval, w, cx)
            });
            assert!(
                view.read(cx)
                    .metadata_dialog
                    .as_ref()
                    .unwrap()
                    .review
                    .is_some()
            );
            assert!(!other.exists() && !output.exists());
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
