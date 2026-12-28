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
            || self.metadata_dialog.is_some()
            || self.room_caps_dialog.is_some()
            || self.room_rename_dialog.is_some()
            || self.schedule_delete_dialog.is_some()
            || self.mcp_import_dialog.is_some()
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
