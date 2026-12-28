//! Explicit local session credential removal, scoped to one Dot account.
use super::*;
use conclave::{credential_fence::ClearSessionReview, room_ownership::RoomOwner};
use gpui_kit::component::{WindowExt as _, dialog::DialogId};

pub(super) struct ClearAccountDialog {
    handle: DialogId,
    origin: (Selection, bool, app_settings::SettingsScopePin),
    review: ClearSessionReview,
}

impl View {
    pub(super) fn clear_account_route_idle(&self, id: Id, cx: &App) -> bool {
        self.app_settings_account_visible(id, cx)
            && matches!(
                self.app_settings_page(cx),
                AppSettingsPage::Connections | AppSettingsPage::DotAccounts
            )
            && !self.proxy_locked(id)
            && !self.native.has_job_for(id)
            && !self.ownership_busy_ids().contains(&id)
            && !self.app_settings_has_draft(cx)
            && !self.adding
            && !self.room_creating
            && self.command_palette.is_none()
            && self.saved_document.is_none()
            && self.workbench_tool.is_none()
            && self.rename_dialog.is_none()
            && self.install_account_dialog.is_none()
            && !self.dot_watch.as_ref().is_some_and(|w| w.account() == id)
            && !self.group_watch.as_ref().is_some_and(|(room, _, _, _)| {
                self.data.room_owner(id).ok() == Some(RoomOwner::Group(*room))
            })
            && self.data.room_owner(id).is_ok()
    }

    pub(super) fn open_account_clear(
        &mut self,
        pin: &app_settings::SettingsAccountRowPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.settings_account_row_current(pin, cx) {
            return;
        }
        let id = pin.account_id();
        if self.clear_account_dialog.is_some() || !self.clear_account_route_idle(id, cx) {
            self.status =
                "Stop active work or copy drafts before clearing this session credential.".into();
            cx.notify();
            return;
        }
        let review = match ClearSessionReview::prepare(&self.data, &self.credentials, id) {
            Ok(review) => review,
            Err(e) => {
                self.status = format!("No credential changed: {e}");
                cx.notify();
                return;
            }
        };
        let origin = (
            self.selection,
            self.group_management,
            self.app_settings_scope_pin(cx),
        );
        let title = format!("Clear session credential for {}?", review.account().name);
        let label = match review.owner() {
            RoomOwner::Direct => "Direct account".into(),
            RoomOwner::Group(room) => format!(
                "Group-owned: {}",
                self.data
                    .rooms
                    .iter()
                    .find(|r| r.id == room)
                    .map_or("Unknown group", |r| r.name.as_str())
            ),
        };
        let description = format!(
            "{label} · Local account {id}\nOnly this in-memory credential will be cleared and its active schedules paused. The account, transcripts, group membership, other credentials and encrypted vault remain. No remote sign-out or revocation."
        );
        let weak = cx.weak_entity();
        let opening_id = std::rc::Rc::new(std::cell::Cell::new(None));
        let close_id = opening_id.clone();
        let handle = w.open_alert_dialog(cx, move |dialog, _, app| {
            let Some(dialog_id) = close_id.get() else {
                return dialog;
            };
            let footer = weak.upgrade().map(|entity| {
                entity.update(app, |view, cx| {
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("account-clear-cancel")
                                .label("Cancel")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.close_account_clear(dialog_id, w, cx)
                                })),
                        )
                        .child(
                            Button::new("account-clear-confirm")
                                .danger()
                                .label("Clear session credential")
                                .disabled(!view.account_clear_current(dialog_id, cx))
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.confirm_account_clear(dialog_id, w, cx)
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
                    let _ = on_close.update(app, |view, cx| {
                        if view
                            .clear_account_dialog
                            .as_ref()
                            .is_some_and(|d| d.handle == dialog_id)
                        {
                            view.clear_account_dialog = None;
                            cx.notify();
                        }
                    });
                })
        });
        opening_id.set(Some(handle));
        self.clear_account_dialog = Some(ClearAccountDialog {
            handle,
            origin,
            review,
        });
        cx.notify();
    }

    fn account_clear_current(&self, handle: DialogId, cx: &Context<Self>) -> bool {
        self.clear_account_dialog.as_ref().is_some_and(|d| {
            d.handle == handle
                && d.origin
                    == (
                        self.selection,
                        self.group_management,
                        self.app_settings_scope_pin(cx),
                    )
                && self.clear_account_route_idle(d.review.account().id, cx)
                && d.review.matches(&self.data, &self.credentials)
        })
    }

    fn close_account_clear(&mut self, handle: DialogId, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .clear_account_dialog
            .as_ref()
            .is_some_and(|d| d.handle == handle)
        {
            self.clear_account_dialog = None;
            w.close_dialog_by_id(handle, cx);
            cx.notify();
        }
    }

    fn confirm_account_clear(&mut self, handle: DialogId, w: &mut Window, cx: &mut Context<Self>) {
        if !self.account_clear_current(handle, cx) {
            self.status = "Credential review expired; nothing changed.".into();
            self.close_account_clear(handle, w, cx);
            return;
        }
        let Some(dialog) = self.clear_account_dialog.take() else {
            return;
        };
        let account = dialog.review.account().clone();
        let id = account.id;
        let result = dialog
            .review
            .candidate(&self.data, &self.credentials)
            .and_then(|candidate| self.install_credential_map(candidate, &[account]));
        match result {
            Ok(report) => {
                self.invalidate_changed_dot(id, w, cx);
                self.status = format!(
                    "Session credential cleared; {} schedules paused for review. Other accounts and encrypted vault unchanged.",
                    report.paused_schedules
                );
            }
            Err(e) => self.status = format!("No credential changed: {e}"),
        }
        w.close_dialog_by_id(handle, cx);
        cx.notify();
    }

    pub(super) fn invalidate_changed_dot(
        &mut self,
        id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dots.remove(&id);
        self.roomless_dots.remove(&id);
        self.group_history_gaps.remove(&id);
        // Single-slot caches may belong to an unrelated account. Remove by
        // account identity, not merely the exact current remote route.
        macro_rules! invalidate {
            ($field:ident, $matches:expr) => {
                if self.$field.as_ref().is_some_and($matches) {
                    self.$field = None;
                }
            };
        }
        invalidate!(dot_threads_observed, |(a, _)| a.id == id);
        invalidate!(dot_goal_observed, |(a, _)| a.id == id);
        invalidate!(dot_usage_limits, |(a, _)| a.id == id);
        invalidate!(dot_usage_models, |(a, _)| a.id == id);
        invalidate!(dot_goal_change, |(a, _)| a.id == id);
        invalidate!(dot_runtime_status, |o| o.account_id() == id);
        invalidate!(dot_outbox_review, |(a, _)| a.id == id);
        invalidate!(dot_library_observed, |d| d.account_id() == id);
        invalidate!(dot_page_draft, |d| d.account_id() == id);
        invalidate!(dot_create_draft, |d| d.account_id() == id);
        invalidate!(dot_delete_draft, |d| d.account_id() == id);
        invalidate!(dot_runtime_change, |d| d.account_id() == id);
        if self
            .other_profile_runtime_draft
            .as_ref()
            .is_some_and(|d| d.account_id() == id)
        {
            self.other_profile_runtime_draft = None;
            self.other_profile_runtime_generation = None;
        }
        invalidate!(dot_image, |d| d.target.id == id);
        self.invalidate_picker_grant(Some(id));
        invalidate!(dot_files, |d| d.prepared.target().id == id);
        invalidate!(dot_saved_preview, |d| d.target.id == id);
        invalidate!(group_recipients, |d| d.roster.contains_key(&id));
        if self.selection == Selection::Account(id) {
            self.dot_auth_hints_open = false;
            self.secret
                .update(cx, |input, cx| input.set_value("", w, cx));
        }
    }
}
