//! Explicit local removal of one unused Dot account. The active Settings row,
//! exact account and credential generation remain pinned until confirmation.
use super::*;
use conclave::{
    account_remove_unused::{UnusedDotRemovalReview, unused_dot_account},
    local_drafts::DraftTarget,
};
use gpui_kit::component::{WindowExt as _, dialog::DialogId};

pub(super) struct RemoveUnusedAccountDialog {
    handle: DialogId,
    origin: account_create::AddOrigin,
    row: app_settings::SettingsAccountRowPin,
    review: UnusedDotRemovalReview,
}
impl View {
    fn removal_protected_accounts(&self, id: Id, cx: &App) -> BTreeSet<Id> {
        let mut protected = self.ownership_busy_ids();
        if !self.clear_account_route_idle(id, cx)
            || self.clear_account_dialog.is_some()
            || self.dot_batch_dialog.is_some()
            || self.sections_dialog.is_some()
            || self.metadata_dialog.is_some()
            || self.room_caps_dialog.is_some()
            || self.room_rename_dialog.is_some()
            || self.schedule_delete_dialog.is_some()
            || self.mcp_import_dialog.is_some()
            || self.mcp_remove_dialog.is_some()
            || self
                .kept_drafts
                .entries()
                .iter()
                .any(|draft| draft.pin().target() == DraftTarget::Direct(id))
            || self
                .restored_draft
                .as_ref()
                .is_some_and(|(pin, _)| pin.target() == DraftTarget::Direct(id))
        {
            protected.insert(id);
        }
        protected
    }

    pub(super) fn unused_dot_removal_idle(&self, id: Id, cx: &App) -> bool {
        unused_dot_account(&self.data, id, &self.removal_protected_accounts(id, cx)).is_ok()
    }

    pub(super) fn open_remove_unused_account(
        &mut self,
        row: &app_settings::SettingsAccountRowPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.remove_unused_dialog.is_some() || !self.settings_account_row_current(row, cx) {
            return;
        }
        let id = row.account_id();
        let review = match UnusedDotRemovalReview::prepare(
            &self.data,
            &self.credentials,
            id,
            &self.removal_protected_accounts(id, cx),
        ) {
            Ok(review) => review,
            Err(error) => {
                self.status = format!(
                    "Account not removed: {error}. Bound accounts and retained references must be preserved."
                );
                cx.notify();
                return;
            }
        };
        let origin = self.current_add_origin(cx);
        let title = format!(
            "Remove unused local Dot account \"{}\"?",
            review.account().name
        );
        let description = format!(
            "Local account {id}. {} {} Only this unused local account is removed. No conversation, schedule, group history, remote profile, sign-out or revocation. The encrypted vault is not changed: an older stored credential may remain there until you explicitly save the vault. It cannot be installed for this removed local ID.",
            if review.pinned() {
                "Its local sidebar pin will be removed."
            } else {
                "No local sidebar pin."
            },
            if review.has_session_credential() {
                "Its in-memory session credential will be dropped."
            } else {
                "No in-memory session credential."
            },
        );
        let weak = cx.weak_entity();
        let opening = std::rc::Rc::new(std::cell::Cell::new(None));
        let close_id = opening.clone();
        let handle = w.open_alert_dialog(cx, move |dialog, _, app| {
            let Some(handle) = close_id.get() else {
                return dialog;
            };
            let footer = weak.upgrade().map(|entity| {
                entity.update(app, |v, cx| {
                    if !v
                        .remove_unused_dialog
                        .as_ref()
                        .is_some_and(|d| d.handle == handle)
                    {
                        return div().into_any_element();
                    }
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("remove-unused-dot-cancel")
                                .label("Cancel")
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    v.close_remove_unused_account(handle, w, cx)
                                })),
                        )
                        .child(
                            Button::new("remove-unused-dot-confirm")
                                .danger()
                                .label("Remove local account")
                                .disabled(!v.remove_unused_current(handle, cx))
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    v.confirm_remove_unused_account(handle, w, cx)
                                })),
                        )
                        .into_any_element()
                })
            });
            let on_close = weak.clone();
            dialog
                .title(title.clone())
                .description(description.clone())
                .footer(footer.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, _, app| {
                    let _ = on_close.update(app, |v, cx| {
                        if v.remove_unused_dialog
                            .as_ref()
                            .is_some_and(|d| d.handle == handle)
                        {
                            v.remove_unused_dialog = None;
                            cx.notify();
                        }
                    });
                })
        });
        opening.set(Some(handle));
        self.remove_unused_dialog = Some(RemoveUnusedAccountDialog {
            handle,
            origin,
            row: row.clone(),
            review,
        });
        cx.notify();
    }

    fn remove_unused_current(&self, handle: DialogId, cx: &App) -> bool {
        self.remove_unused_dialog.as_ref().is_some_and(|d| {
            let id = d.review.account().id;
            d.handle == handle
                && self.current_add_origin(cx) == d.origin
                && self.settings_account_row_pin(id, cx).as_ref() == Some(&d.row)
                && d.review.current(
                    &self.data,
                    &self.credentials,
                    &self.removal_protected_accounts(id, cx),
                )
        })
    }

    fn close_remove_unused_account(
        &mut self,
        handle: DialogId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .remove_unused_dialog
            .as_ref()
            .is_some_and(|d| d.handle == handle)
        {
            self.remove_unused_dialog = None;
            w.close_dialog_by_id(handle, cx);
            cx.notify();
        }
    }
    pub(super) fn close_remove_unused_review(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(handle) = self.remove_unused_dialog.as_ref().map(|d| d.handle) {
            self.close_remove_unused_account(handle, w, cx);
        }
    }
    fn confirm_remove_unused_account(
        &mut self,
        handle: DialogId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.remove_unused_current(handle, cx) {
            // Obsolete callbacks must not close or affect a newer dialog.
            if self
                .remove_unused_dialog
                .as_ref()
                .is_some_and(|d| d.handle == handle)
            {
                self.status = "Account removal review expired; nothing changed.".into();
                self.close_remove_unused_account(handle, w, cx);
            }
            return;
        }
        let Some(d) = self.remove_unused_dialog.take() else {
            return;
        };
        let id = d.review.account().id;
        let protected = self.removal_protected_accounts(id, cx);
        let result = d.review.confirm(
            &self.store,
            &mut self.data,
            &mut self.credentials,
            &protected,
            true,
        );
        w.close_dialog_by_id(handle, cx);
        match result {
            Ok(id) => {
                self.invalidate_changed_dot(id, w, cx);
                self.native.invalidate_accounts(&BTreeSet::from([id]));
                if self.selection == Selection::Account(id) {
                    self.navigate_inner(Selection::Workspace, false, w, cx);
                }
                self.status="Unused local Dot account removed. No remote operation or encrypted vault change.".into();
            }
            Err(error) => {
                self.status = format!(
                    "Local account removal not confirmed: {error}. Verify the workspace before trying again."
                )
            }
        }
        cx.notify();
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::test::{TestQueryExt, TestWindowExt};
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn native_unused_dot_removal_local_only_and_stale_scope() {
        std::thread::Builder::new()
            .name("remove-unused-local-dot-fixture".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise)
            .unwrap()
            .join()
            .unwrap();
    }

    fn exercise() {
        const KEY: &str = "synthetic-unused-private-credential";
        const OTHER_KEY: &str = "synthetic-other-private-credential";
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let vault = dir.path().join("credentials.vault");
        let vault_fixture = b"synthetic opaque vault bytes";
        std::fs::write(&vault, vault_fixture).unwrap();
        let store = Store::new(path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let a = Account::new(
            "Unused batch account",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let mut other = Account::new(
            "Bound retained account",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        other.remote_profile = Some("fixture-bound-profile".into());
        other.remote_room = Some("fixture-bound-room".into());
        let id = a.id;
        let other_id = other.id;
        data.add_account(a).unwrap();
        data.add_account(other).unwrap();
        data.set_account_pinned(id, true).unwrap();
        data.append(
            other_id,
            Message::new(
                Role::Assistant,
                "Retained fixture conversation".into(),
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
        let window = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = cell.borrow_mut().take().unwrap();
        let other_generation = cx.update(|app| {
            view.update(app, |v, cx| {
                v.credentials.set(id, KEY.into()).unwrap();
                v.credentials.set(other_id, OTHER_KEY.into()).unwrap();
                cx.notify();
                v.credentials.generation(other_id)
            })
        });
        let button = SharedString::from(format!("app-account-remove-unused-{id}"));
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click("app-settings-open", app);
            crate::app_settings::click_settings_page(w, "ChatGPT Dot accounts", app);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            // Native search makes the exact local Settings row visible even
            // in compact layouts. Search contains no credential data.
            let state = view.read(app).app_settings_state.clone();
            state.read(app).focus_handle(app).focus(w, app);
            w.input("Unused batch account", app);
        })
        .unwrap();
        cx.run_until_parked();
        let old_handle = cx
            .update_window(window, |_, w, app| {
                w.render_frame(app);
                assert!(w.find(button.clone()).visible());
                assert_ne!(w.find(button.clone()).disabled(), Some(true));
                w.click(button.clone(), app);
                let d = view.read(app).remove_unused_dialog.as_ref().unwrap();
                assert_eq!(d.review.account().id, id);
                assert!(d.review.pinned() && d.review.has_session_credential());
                assert_eq!(std::fs::read(&path).unwrap(), baseline);
                assert!(w.elements().iter().all(|e| {
                    [e.label(), e.description(), e.value()]
                        .into_iter()
                        .flatten()
                        .all(|s| !s.contains(KEY) && !s.contains(OTHER_KEY))
                }));
                let handle = d.handle;
                w.click("remove-unused-dot-cancel", app);
                assert!(view.read(app).remove_unused_dialog.is_none());
                assert_eq!(std::fs::read(&path).unwrap(), baseline);
                handle
            })
            .unwrap();
        cx.run_until_parked();
        let current = cx
            .update_window(window, |_, w, app| {
                w.render_frame(app);
                w.click(button.clone(), app);
                let current = view.read(app).remove_unused_dialog.as_ref().unwrap().handle;
                view.update(app, |v, cx| {
                    v.confirm_remove_unused_account(old_handle, w, cx)
                });
                assert_eq!(
                    view.read(app).remove_unused_dialog.as_ref().unwrap().handle,
                    current
                );
                assert_eq!(std::fs::read(&path).unwrap(), baseline);
                current
            })
            .unwrap();
        cx.run_until_parked();
        // A real Settings scope transition is delivered by its retained
        // SettingsState observer, dropping the review, before returning.
        cx.update_window(window, |_, w, app| {
            let state = view.read(app).app_settings_state.clone();
            state.update(app, |s, cx| {
                s.set_query("", w, cx);
                s.set_selected_index(
                    gpui_kit::component::setting::SelectIndex {
                        page_ix: 3,
                        group_ix: None,
                    },
                    cx,
                );
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            assert!(view.read(app).remove_unused_dialog.is_none());
            view.update(app, |v, cx| v.confirm_remove_unused_account(current, w, cx));
            assert_eq!(std::fs::read(&path).unwrap(), baseline);
            crate::app_settings::click_settings_page(w, "ChatGPT Dot accounts", app);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            let state = view.read(app).app_settings_state.clone();
            state.read(app).focus_handle(app).focus(w, app);
            w.input("Unused batch account", app);
        })
        .unwrap();
        cx.run_until_parked();
        // Retained (quarantined or active) Direct draft independently protects
        // a currently unbound local account from removal.
        let draft = cx.update(|app| {
            view.update(app, |v, cx| {
                let mut previous = v.data.clone();
                let a = previous.account_mut(id).unwrap();
                a.remote_profile = Some("fixture-old-profile".into());
                a.remote_room = Some("fixture-old-room".into());
                let pin = conclave::local_drafts::RoutePin::capture(
                    &previous,
                    &v.credentials,
                    DraftTarget::Direct(id),
                )
                .unwrap();
                let draft = v
                    .kept_drafts
                    .keep(pin, "Retained unsent fixture".into())
                    .unwrap();
                v.kept_drafts.reconcile(&v.data, &v.credentials);
                cx.notify();
                draft
            })
        });
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            assert_eq!(w.find(button.clone()).disabled(), Some(true));
            view.update(app, |v, cx| {
                v.kept_drafts.discard(draft).unwrap();
                // Selection comes from synthetic fixture, not remote
                // navigation; exercise fallback of removing selected account.
                v.selection = Selection::Account(id);
                cx.notify();
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click(button.clone(), app);
            assert!(view.read(app).remove_unused_dialog.is_some());
            w.click("remove-unused-dot-confirm", app);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|app| {
            let v = view.read(app);
            assert!(v.remove_unused_dialog.is_none());
            assert!(v.data.account(id).is_err() && !v.credentials.contains(id));
            assert!(v.selection == Selection::Workspace);
            assert_eq!(v.credentials.generation(other_id), other_generation);
            assert_eq!(v.credentials.get(other_id).unwrap().as_str(), OTHER_KEY);
            assert_eq!(
                v.data.messages(other_id)[0].text,
                "Retained fixture conversation"
            );
            assert!(v.busy.is_empty());
        });
        assert_eq!(std::fs::read(&vault).unwrap(), vault_fixture);
        assert!(!std::fs::read_to_string(path).unwrap().contains(KEY));
    }
}
