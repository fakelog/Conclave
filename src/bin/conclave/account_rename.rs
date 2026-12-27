//! Native local-only label review dialog, hosted from account settings.
use super::*;
use conclave::account_rename::AccountRenameReview;
use gpui_kit::component::{ActiveTheme, WindowExt as _, dialog::DialogId, form::Field};

pub(super) struct RenameDialog {
    handle: DialogId,
    origin: (Selection, bool, app_settings::SettingsScopePin),
    account: Account,
    input: Entity<InputState>,
    review: Option<AccountRenameReview>,
    error: Option<String>,
}

impl RenameDialog {
    fn current_review(&self, cx: &App) -> Option<&AccountRenameReview> {
        let value = self.input.read(cx).value();
        self.review
            .as_ref()
            .filter(|r| !value.chars().any(char::is_control) && value.trim() == r.label())
    }
}

impl View {
    fn rename_route_idle(&self, id: Id, cx: &Context<Self>) -> bool {
        self.app_settings_account_visible(id, cx)
            && matches!(
                self.app_settings_page(cx),
                AppSettingsPage::Connections | AppSettingsPage::DotAccounts
            )
            && !self.proxy_locked(id)
            && !self.app_settings_has_draft(cx)
            && !self.adding
            && !self.room_creating
            && self.command_palette.is_none()
            && self.saved_document.is_none()
            && self.workbench_tool.is_none()
            && self.group_forward.is_none()
            && self
                .group_recipients
                .as_ref()
                .is_none_or(|r| r.selected.is_empty())
            && self.dot_create_draft.is_none()
            && self.dot_delete_draft.is_none()
            && self.dot_page_draft.is_none()
            && self.dot_goal_change.is_none()
            && self.dot_runtime_change.is_none()
            && self.dot_outbox_review.is_none()
            && !self.dot_watch.as_ref().is_some_and(|w| w.account() == id)
            && !self.group_watch.as_ref().is_some_and(|(room, _, _, _)| {
                self.data.room_owner(id).ok()
                    == Some(conclave::room_ownership::RoomOwner::Group(*room))
            })
            && !self.ownership_busy_ids().contains(&id)
            && self.data.room_owner(id).is_ok()
    }
    pub(super) fn open_account_rename(
        &mut self,
        pin: &app_settings::SettingsAccountRowPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.settings_account_row_current(pin, cx) {
            return;
        }
        let id = pin.account_id();
        if self.rename_dialog.is_some()
            || self.clear_account_dialog.is_some()
            || self.install_account_dialog.is_some()
            || !self.rename_route_idle(id, cx)
        {
            self.status =
                "Finish active work or copy drafts before renaming a local account.".into();
            cx.notify();
            return;
        }
        let Ok(account) = self.data.account(id).cloned() else {
            return;
        };
        let origin = (
            self.selection,
            self.group_management,
            self.app_settings_scope_pin(cx),
        );
        let input = cx.new(|cx| InputState::new(w, cx).default_value(account.name.clone()));
        cx.observe(&input, |this, observed, cx| {
            if let Some(d) = this
                .rename_dialog
                .as_mut()
                .filter(|d| d.input.entity_id() == observed.entity_id())
                && d.review
                    .as_ref()
                    .is_some_and(|review| review.label() != d.input.read(cx).value().trim())
            {
                d.review = None;
                d.error = None;
            }
            cx.notify();
        })
        .detach();
        let weak = cx.weak_entity();
        let opening_id = std::rc::Rc::new(std::cell::Cell::new(None));
        let close_id = opening_id.clone();
        let focus_once = std::rc::Rc::new(std::cell::Cell::new(true));
        let handle = w.open_dialog(cx, move |dialog, window, app| {
            let Some(dialog_id) = close_id.get() else {
                return dialog;
            };
            let body = weak.upgrade().map(|entity| {
                entity.update(app, |view, cx| {
                    if !view.rename_dialog_matches(dialog_id) {
                        return div().into_any_element();
                    }
                    if focus_once.replace(false) {
                        let focus = view.rename_dialog.as_ref().map(|d| d.input.clone());
                        if let Some(input) = focus {
                            let weak_focus = weak.clone();
                            window.defer(cx, move |w, cx| {
                                if weak_focus.upgrade().is_some_and(|entity| {
                                    entity.read(cx).rename_dialog_matches(dialog_id)
                                }) {
                                    input.read(cx).focus_handle(cx).focus(w, cx);
                                }
                            });
                        }
                    }
                    view.account_rename_body(cx).into_any_element()
                })
            });
            let footer = weak.upgrade().map(|entity| {
                entity.update(app, |view, cx| {
                    if !view.rename_dialog_matches(dialog_id) {
                        return div().into_any_element();
                    }
                    let reviewed = view
                        .rename_dialog
                        .as_ref()
                        .and_then(|d| d.current_review(cx))
                        .is_some();
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("account-rename-cancel")
                                .label("Cancel")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.close_account_rename(dialog_id, w, cx)
                                })),
                        )
                        .child(
                            Button::new("account-rename-review")
                                .label("Review label")
                                .disabled(reviewed)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.review_account_rename(dialog_id, cx)
                                })),
                        )
                        .child(
                            Button::new("account-rename-confirm")
                                .primary()
                                .label("Rename locally")
                                .disabled(!reviewed)
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.commit_account_rename(dialog_id, w, cx)
                                })),
                        )
                        .into_any_element()
                })
            });
            let on_close = weak.clone();
            let close_id = close_id.clone();
            dialog
                .title("Rename local account")
                .width(px(480.))
                .overlay_closable(false)
                .child(body.unwrap_or_else(|| div().into_any_element()))
                .footer(footer.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, _, app| {
                    let _ = on_close.update(app, |view, cx| {
                        if view
                            .rename_dialog
                            .as_ref()
                            .is_some_and(|d| Some(d.handle) == close_id.get())
                        {
                            view.rename_dialog = None;
                            cx.notify();
                        }
                    });
                })
        });
        opening_id.set(Some(handle));
        self.rename_dialog = Some(RenameDialog {
            handle,
            origin,
            account,
            input,
            review: None,
            error: None,
        });
        cx.notify();
    }
    fn rename_dialog_matches(&self, dialog_id: DialogId) -> bool {
        self.rename_dialog
            .as_ref()
            .is_some_and(|d| d.handle == dialog_id)
    }
    fn close_account_rename(
        &mut self,
        dialog_id: DialogId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.rename_dialog_matches(dialog_id) {
            return;
        }
        if let Some(d) = self.rename_dialog.take() {
            w.close_dialog_by_id(d.handle, cx);
            cx.notify();
        }
    }
    fn rename_review(&self, cx: &Context<Self>) -> conclave::Result<AccountRenameReview> {
        let d = self.rename_dialog.as_ref().ok_or(Error::Conflict)?;
        if d.origin
            != (
                self.selection,
                self.group_management,
                self.app_settings_scope_pin(cx),
            )
            || self.data.account(d.account.id)? != &d.account
            || !self.rename_route_idle(d.account.id, cx)
        {
            return Err(Error::Conflict);
        }
        AccountRenameReview::prepare(
            &self.data,
            d.account.id,
            &d.input.read(cx).value(),
            &self.ownership_busy_ids(),
        )
    }
    fn review_account_rename(&mut self, dialog_id: DialogId, cx: &mut Context<Self>) {
        if !self.rename_dialog_matches(dialog_id) {
            return;
        }
        let result = self.rename_review(cx);
        if let Some(d) = self.rename_dialog.as_mut() {
            match result {
                Ok(review) => {
                    d.review = Some(review);
                    d.error = None;
                }
                Err(e) => {
                    d.review = None;
                    d.error = Some(format!("Cannot review label: {e}"));
                }
            }
        }
        cx.notify();
    }
    fn commit_account_rename(
        &mut self,
        dialog_id: DialogId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.rename_dialog_matches(dialog_id) {
            return;
        }
        let result = (|| -> conclave::Result<usize> {
            let current = self.rename_review(cx)?;
            let d = self.rename_dialog.as_ref().ok_or(Error::Conflict)?;
            if d.review.as_ref() != Some(&current) {
                return Err(Error::Conflict);
            }
            let busy = self.ownership_busy_ids();
            self.store
                .save_account_rename(&mut self.data, &current, &busy)?;
            self.reconcile_local_drafts();
            Ok(current.paused_schedules().len())
        })();
        match result {
            Ok(paused) => {
                self.status = if paused == 0 {
                    "Local label renamed. Remote profile and history unchanged.".into()
                } else {
                    format!(
                        "Local label renamed. {paused} pinned schedules paused; no pins changed."
                    )
                };
                self.close_account_rename(dialog_id, w, cx);
            }
            Err(e) => {
                if let Some(d) = self.rename_dialog.as_mut() {
                    d.review = None;
                    d.error = Some(format!("Label not saved: {e}. Review again."));
                }
            }
        }
        cx.notify();
    }
    fn account_rename_body(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(d) = self.rename_dialog.as_ref() else {
            return v_flex().id("account-rename-body");
        };
        let mut body=v_flex().id("account-rename-body").gap_3()
            .child(div().text_sm().child(format!("Current local label: {}",d.account.name)))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!("Local ID: {}",d.account.id)))
            .child(Field::new().label("New local label").required(true).child(Input::new(&d.input).id("account-rename-input").aria_label("New local label").accessibility_id("conclave.account-rename.label")))
            .child(div().text_sm().child("Only this local account label changes. The remote Dot profile, credentials, route and stored transcripts stay unchanged."));
        if let Some(review) = d.current_review(cx) {
            body = body.child(
                div()
                    .id("account-rename-reviewed")
                    .text_sm()
                    .child(format!(
                        "Reviewed: {} → {}",
                        review.account().name,
                        review.label()
                    ))
                    .test_support(),
            );
            if let conclave::room_ownership::RoomOwner::Group(_) = review.owner() {
                body = body.child(div().text_sm().child(format!(
                    "Group mention changes: @{} → @{}",
                    conclave::group_address::group_alias(&review.account().name),
                    conclave::group_address::group_alias(review.label())
                )));
            }
            if !review.quarantined_queue().is_empty() {
                body = body.child(div().id("account-rename-queue").text_sm().child(format!(
                    "{} queued messages tied to the old exact account will be quarantined. They are not retargeted or sent.",
                    review.quarantined_queue().len()
                )).test_support());
            }
            body = body.child(div().text_xs().text_color(cx.theme().muted_foreground).child("Kept drafts tied to the old exact account may require explicit copy or discard."));
            if !review.paused_schedules().is_empty() {
                body=body.child(div().id("account-rename-paused").text_sm().child(format!("{} enabled schedules will be paused. Existing exact target pins are retained, not rewritten. Recreate changed schedules explicitly before running them.",review.paused_schedules().len())).test_support());
                body = body.child(
                    v_flex()
                        .id("account-rename-schedule-list")
                        .max_h(px(132.))
                        .overflow_y_scroll()
                        .gap_1()
                        .children(
                            self.data
                                .schedules
                                .iter()
                                .filter(|j| review.paused_schedules().contains(&j.id))
                                .map(|j| div().text_xs().child(format!("{} · {}", j.name, j.id))),
                        )
                        .test_support(),
                );
            }
        }
        if let Some(error) = &d.error {
            body = body.child(
                div()
                    .id("account-rename-error")
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(error.clone())
                    .test_support(),
            );
        }
        body
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::View;
    use conclave::{Account, Provider, Snapshot, Store};
    use gpui_kit::{
        AppContext as _, Bounds, Entity, SharedString, WindowBounds, WindowOptions, px, size,
        test::TestWindowExt,
    };
    use std::{cell::RefCell, rc::Rc, sync::Arc};

    #[test]
    fn local_rename_dialog_offscreen() {
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                for (width, height) in [(1440., 900.), (1024., 768.)] {
                    exercise(width, height);
                }
            })
            .unwrap()
            .join()
            .unwrap();
    }
    fn exercise(width: f32, height: f32) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut data = Snapshot::default();
        let mut a =
            Account::new("Old label", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_room = Some("fixture-room".into());
        a.remote_profile = Some("fixture-profile".into());
        let id = a.id;
        data.add_account(a.clone()).unwrap();
        data.set_account_pinned(id, true).unwrap();
        let schedule = data
            .add_schedule(
                conclave::schedule::Schedule::new(
                    a.clone(),
                    "Pinned schedule",
                    "Synthetic later",
                    conclave::now_ms(),
                    10,
                    Some(10),
                )
                .unwrap(),
            )
            .unwrap();
        store.save(&data).unwrap();
        let baseline = std::fs::read(store.path()).unwrap();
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
        cx.run_until_parked();
        let handle = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = cell.borrow_mut().take().unwrap();
        let rename = SharedString::from(format!("app-account-rename-{id}"));
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click("app-settings-open", cx);
            w.render_frame(cx);
            crate::app_settings::click_settings_page(w, "Bot Connections", cx);
            w.render_frame(cx);
            // A pending composer draft never opens the dialog or changes the account.
            view.update(cx, |v, cx| {
                v.composer.update(cx, |i, cx| i.set_value("unsent", w, cx));
                cx.notify();
            });
            w.render_frame(cx);
            w.click(rename.clone(), cx);
            w.render_frame(cx);
            assert!(view.read(cx).rename_dialog.is_none());
            assert_eq!(view.read(cx).composer.read(cx).value().as_ref(), "unsent");
            view.update(cx, |v, cx| {
                v.composer.update(cx, |i, cx| i.set_value("", w, cx));
                cx.notify();
            });
            w.render_frame(cx);
            w.click(rename.clone(), cx);
            w.render_frame(cx);
            let input = w.find("account-rename-input");
            assert!(input.visible());
            assert_eq!(input.label(), Some("New local label"));
            w.click("account-rename-input", cx);
            w.press("ctrl-a", cx);
            w.input("New label", cx);
            w.render_frame(cx);
            w.click("account-rename-review", cx);
            w.render_frame(cx);
            assert!(w.find("account-rename-reviewed").visible());
            assert!(w.find("account-rename-paused").visible());
            assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
            // Actual edits invalidate previously reviewed immutable proposal.
            w.click("account-rename-input", cx);
            w.press("ctrl-a", cx);
            w.input("Edited label", cx);
            w.render_frame(cx);
            assert_eq!(
                view.read(cx)
                    .rename_dialog
                    .as_ref()
                    .unwrap()
                    .input
                    .read(cx)
                    .value()
                    .as_ref(),
                "Edited label"
            );
            assert!(w.try_find("account-rename-reviewed").is_none());
            w.click("account-rename-review", cx);
            w.render_frame(cx);
            assert!(w.find("account-rename-reviewed").visible());
            let stale = view.read(cx).rename_dialog.as_ref().unwrap().handle;
            w.press("escape", cx);
            w.render_frame(cx);
            assert!(view.read(cx).rename_dialog.is_none());
            assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
            w.click(rename, cx);
            w.render_frame(cx);
            w.click("account-rename-input", cx);
            w.press("ctrl-a", cx);
            w.input("Final label", cx);
            w.render_frame(cx);
            w.click("account-rename-review", cx);
            w.render_frame(cx);
            assert!(w.find("account-rename-reviewed").visible());
            view.update(cx, |v, cx| {
                // An old dialog closing/confirm callback cannot touch a new review.
                v.close_account_rename(stale, w, cx);
                v.commit_account_rename(stale, w, cx);
                v.review_account_rename(stale, cx);
                assert!(v.rename_dialog.is_some());
                assert_eq!(v.data.account(id).unwrap().name, "Old label");
            });
            w.click("account-rename-confirm", cx);
            w.render_frame(cx);
            let v = view.read(cx);
            assert!(v.rename_dialog.is_none());
            assert_eq!(v.data.account(id).unwrap().name, "Final label");
            assert!(v.data.is_account_pinned(id));
            let job = v.data.schedules.iter().find(|s| s.id == schedule).unwrap();
            assert_eq!(job.target, a);
            assert!(job.next_at_ms.is_none());
            assert!(v.busy.is_empty());
            assert!(!v.credentials.contains(id));
            assert_eq!(
                v.store.load().unwrap().account(id).unwrap().name,
                "Final label"
            );
        })
        .unwrap();
        cx.run_until_parked();
        let frame = cx.capture_screenshot(handle).unwrap();
        assert!(frame.pixels().any(|p| p.0 != frame.get_pixel(0, 0).0));
        println!(
            "local rename exact review, edit invalidation, Escape, atomic commit, retained pin, paused schedule, no accounts: {width}x{height}"
        );
    }
}
