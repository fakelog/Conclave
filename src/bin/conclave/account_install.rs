//! Local-only reviewed installation of a single user-entered Dot credential.
use super::*;
use conclave::{
    credential_fence::InstallSessionReview, dot_account_create::NewDotCredentialKind,
    room_ownership::RoomOwner,
};
use gpui_kit::component::{WindowExt as _, dialog::DialogId};

pub(super) struct InstallAccountDialog {
    handle: DialogId,
    review: InstallSessionReview,
    management: bool,
}
impl View {
    /// Abandon only the unsubmitted masked input for the selected Dot.
    /// set_value also clears its undo/redo history; no credential is read,
    /// installed, saved or revoked. An unconfirmed review cannot outlive
    /// the route which displayed it.
    pub(super) fn discard_dot_credential_draft(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.selection, Selection::Account(id) if self.data.account(id).is_ok_and(|a| a.provider == Provider::Dot))
        {
            self.secret
                .update(cx, |input, cx| input.set_value("", w, cx));
            self.close_install_review(w, cx);
        }
    }
    pub(super) fn install_account_route_idle(&self, id: Id, cx: &Context<Self>) -> bool {
        self.selection == Selection::Account(id)
            && self.dot_pane == DotPane::Settings
            && self.details_visible()
            && self.workbench_page == WorkbenchPage::Chat
            && self.workbench_section_closed
                != Some((self.selection, self.dot_pane, WorkbenchPage::Chat))
            && !self.app_settings_open
            && !self.proxy_locked(id)
            && !self.native.has_job_for(id)
            && !self.ownership_busy_ids().contains(&id)
            && !self.app_settings_has_draft(cx)
            && !self.adding
            && !self.room_creating
            && self.rename_dialog.is_none()
            && self.clear_account_dialog.is_none()
            && self.memory_migration_dialog.is_none()
            && self.group_final_dialog.is_none()
            && self.command_palette.is_none()
            && self.saved_document.is_none()
            && self.workbench_tool.is_none()
            && !self
                .dot_watch
                .as_ref()
                .is_some_and(|watch| watch.account() == id)
            && !self.group_watch.as_ref().is_some_and(|(room, _, _, _)| {
                self.data.room_owner(id).ok() == Some(RoomOwner::Group(*room))
            })
            && self
                .data
                .active_account(id, conclave::active_route::RouteUse::Management)
                .is_ok_and(|active| {
                    active.account().provider == Provider::Dot
                        && matches!(active.owner(), RoomOwner::Group(_)) == self.group_management
                })
    }
    pub(super) fn open_account_install(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if self.install_account_dialog.is_some() || !self.install_account_route_idle(id, cx) {
            self.status = "Finish active work or copy drafts before reviewing a credential.".into();
            cx.notify();
            return;
        }
        let draft = {
            let raw = self.secret.read(cx).value();
            InstallSessionReview::prepare_pasted(&self.data, &self.credentials, id, raw.as_bytes())
        };
        // The masked input is not the retained approval. Never display the new
        // token or reuse edited input on confirmation, and drop on cancellation.
        self.secret
            .update(cx, |input, cx| input.set_value("", w, cx));
        let (review, kind) = match draft {
            Ok(prepared) => prepared,
            Err(e) => {
                self.status = match e {
                    Error::Invalid("select matching workspace before session JSON import") =>
                        "Credential not changed: session JSON requires this account’s matching workspace. Set it explicitly before profile selection, or paste only accessToken.".into(),
                    Error::Conflict =>
                        "Credential not changed: workspace/account conflicts with this existing destination. No route was changed.".into(),
                    Error::Invalid("Dot credential workspace ID") =>
                        "Credential not changed: invalid workspace ID in JSON.".into(),
                    Error::Invalid("malformed Dot JSON") =>
                        "Credential not changed: JSON is malformed or incomplete. Paste one complete JSON object.".into(),
                    Error::Invalid("Dot session JSON") =>
                        "Credential not changed: session JSON does not match the supported schema. Expected accessToken and account.id strings; missing fields, wrong types, duplicate keys and additional credentials or ambiguous identity fields are rejected.".into(),
                    Error::Invalid("Dot credential JSON") =>
                        "Credential not changed: JSON does not match the supported object format. Duplicate keys, collections and credential bundles are unsupported.".into(),
                    Error::Invalid("Dot access token") =>
                        "Credential not changed: paste accessToken without quotes (optional Bearer prefix), or supported ChatGPT session JSON. No refresh tokens.".into(),
                    _ => format!("Credential not changed: {e}"),
                };
                cx.notify();
                return;
            }
        };
        self.status = "Review the credential destination; nothing changed yet.".into();
        let account = review.account();
        let label = if review.replacing() {
            "Replace"
        } else {
            "Install"
        };
        let title = format!("{label} session credential for {}?", account.name);
        let owner = match review.owner() {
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
            "{owner} · Local account {id}\nWorkspace: {}\n{} · session only. Changed credentials pause this account’s active schedules. Other accounts, transcripts and encrypted vault remain. No remote identity or authentication verified.",
            account
                .dot_account_id
                .as_deref()
                .unwrap_or("default / not selected"),
            match kind {
                NewDotCredentialKind::AccessToken => "Reviewed raw access-token syntax",
                NewDotCredentialKind::MinimalJson => "Reviewed single JSON record",
                NewDotCredentialKind::SessionJson =>
                    "Reviewed pasted session JSON; only access token retained, other metadata discarded",
            }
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
                            Button::new("account-install-cancel")
                                .label("Cancel")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.close_account_install(dialog_id, w, cx);
                                    this.status =
                                        "Credential review cancelled; nothing changed.".into();
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("account-install-confirm")
                                .primary()
                                .label(format!("{label} session credential"))
                                .disabled(!view.account_install_current(dialog_id, cx))
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.confirm_account_install(dialog_id, w, cx)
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
                            .install_account_dialog
                            .as_ref()
                            .is_some_and(|d| d.handle == dialog_id)
                        {
                            view.install_account_dialog = None;
                            cx.notify();
                        }
                    });
                })
        });
        opening_id.set(Some(handle));
        self.install_account_dialog = Some(InstallAccountDialog {
            handle,
            review,
            management: self.group_management,
        });
        cx.notify();
    }
    fn account_install_current(&self, handle: DialogId, cx: &Context<Self>) -> bool {
        self.install_account_dialog.as_ref().is_some_and(|d| {
            d.handle == handle
                && d.management == self.group_management
                && self.install_account_route_idle(d.review.account().id, cx)
                && d.review.matches(&self.data, &self.credentials)
        })
    }
    /// Navigation drops the secret-bearing review before another route opens.
    pub(super) fn close_install_review(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(dialog) = self.install_account_dialog.take() {
            w.close_dialog_by_id(dialog.handle, cx);
            cx.notify();
        }
    }
    fn close_account_install(&mut self, handle: DialogId, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .install_account_dialog
            .as_ref()
            .is_some_and(|d| d.handle == handle)
        {
            self.install_account_dialog = None;
            w.close_dialog_by_id(handle, cx);
            cx.notify();
        }
    }
    fn confirm_account_install(
        &mut self,
        handle: DialogId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.account_install_current(handle, cx) {
            self.status = "Credential review expired; nothing changed.".into();
            self.close_account_install(handle, w, cx);
            return;
        }
        let Some(dialog) = self.install_account_dialog.take() else {
            return;
        };
        let a = dialog.review.account().clone();
        let id = a.id;
        let result = dialog
            .review
            .candidate(&self.data, &self.credentials, true)
            .and_then(|candidate| self.install_credential_map(candidate, &[a]));
        self.status = match result {
            Ok(report) if report.changed_accounts.contains(&id) => {
                self.invalidate_changed_dot(id, w, cx);
                format!(
                    "Session credential updated; {} schedules paused for review. Remote authentication not checked.",
                    report.paused_schedules
                )
            }
            Ok(_) => "Same session credential; no changes made. Remote authentication not checked."
                .into(),
            Err(e) => format!("Credential not changed: {e}"),
        };
        w.close_dialog_by_id(handle, cx);
        cx.notify();
    }
}
