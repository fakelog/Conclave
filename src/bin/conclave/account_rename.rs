//! Native local-only label review dialog, hosted from account settings.
use super::*;
use conclave::account_rename::{AccountRenameReview, DirectTitleReview};
use conclave::local_drafts::DraftTarget;
use gpui_kit::component::{ActiveTheme, WindowExt as _, dialog::DialogId, form::Field};

#[derive(Clone, PartialEq, Eq)]
pub(super) struct SidebarTitlePin {
    account: Account,
    lifecycle: Option<Id>,
    credential: Option<Id>,
    origin: Account,
    origin_lifecycle: Option<Id>,
    origin_credential: Option<Id>,
    navigation: Id,
    settings: Id,
    sections: Option<Id>,
    layout: Id,
    opening: Id,
}
enum RenameOrigin {
    Settings(Selection, bool, app_settings::SettingsScopePin),
    Sidebar(Box<SidebarTitlePin>),
}
#[derive(Clone, PartialEq, Eq)]
enum RenameReview {
    Settings(AccountRenameReview),
    Sidebar(DirectTitleReview),
}
impl RenameReview {
    fn account(&self) -> &Account {
        match self {
            Self::Settings(r) => r.account(),
            Self::Sidebar(r) => r.account(),
        }
    }
    fn label(&self) -> &str {
        match self {
            Self::Settings(r) => r.label(),
            Self::Sidebar(r) => r.label(),
        }
    }
    fn owner(&self) -> conclave::room_ownership::RoomOwner {
        match self {
            Self::Settings(r) => r.owner(),
            Self::Sidebar(_) => conclave::room_ownership::RoomOwner::Direct,
        }
    }
    fn quarantined_queue(&self) -> &[Id] {
        match self {
            Self::Settings(r) => r.quarantined_queue(),
            Self::Sidebar(_) => &[],
        }
    }
    fn paused_schedules(&self) -> &[Id] {
        match self {
            Self::Settings(r) => r.paused_schedules(),
            Self::Sidebar(_) => &[],
        }
    }
}
#[derive(Clone, PartialEq, Eq)]
struct EditorAction {
    raw: String,
    nonce: Id,
}

pub(super) struct RenameDialog {
    handle: DialogId,
    origin: RenameOrigin,
    account: Account,
    input: Entity<InputState>,
    review: Option<RenameReview>,
    action_nonce: Id,
    raw_value: String,
    review_focus: FocusHandle,
    confirm_focus: FocusHandle,
    cancel_focus: FocusHandle,
    error: Option<String>,
}

impl RenameDialog {
    fn current_review(&self, cx: &App) -> Option<&RenameReview> {
        let value = self.input.read(cx).value();
        self.review
            .as_ref()
            .filter(|r| !value.chars().any(char::is_control) && value.trim() == r.label())
    }
    fn sidebar_action(&self, cx: &App) -> Option<EditorAction> {
        matches!(self.origin, RenameOrigin::Sidebar(_)).then(|| EditorAction {
            raw: self.input.read(cx).value().to_string(),
            nonce: self.action_nonce,
        })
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

    /// The sidebar offers only a nonselected, ordinary direct-chat title
    /// edit. Untargeted async work is deliberately excluded; the active
    /// other account's existing observer and plain composer are allowed.
    fn sidebar_title_ready(&self, id: Id, cx: &App) -> bool {
        let Selection::Account(current) = self.selection else {
            return false;
        };
        if current == id
            || self.dot_pane != DotPane::Chat
            || self.workbench_page != WorkbenchPage::Chat
            || !self
                .data
                .active_account(current, conclave::active_route::RouteUse::Direct)
                .is_ok_and(|a| a.account().provider == Provider::Dot)
            || self.group_management
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || self.sidebar_collapsed
            || self.vault_busy
            || self.workbench_tool.is_some()
            || self.command_palette.is_some()
            || self.saved_document.is_some()
            || self.direct_reader.is_some()
            || self.room_rename_dialog.is_some()
            || self.clear_account_dialog.is_some()
            || self.install_account_dialog.is_some()
            || self.metadata_dialog.is_some()
            || self.sections_dialog.is_some()
            || self.group_forward.is_some()
            || self.group_text_reference_active()
            || self.reply_intent_pending()
            || self.attachment_draft_pending(cx)
            || self.prompt_fill.is_some()
            || self.composer.read(cx).is_composing()
            || self.direct_search_query.read(cx).is_composing()
            || self.native.lifecycle_work_pending(cx)
            || self
                .kept_drafts
                .entries()
                .iter()
                .any(|d| d.pin().target() == DraftTarget::Direct(id))
            || self
                .restored_draft
                .as_ref()
                .is_some_and(|(p, _)| p.target() == DraftTarget::Direct(id))
            || (self.schedule_target == Some(id)
                && (!self.schedule_name.read(cx).value().trim().is_empty()
                    || !self.schedule_prompt.read(cx).value().trim().is_empty()))
            || self
                .dot_primary_observed
                .as_ref()
                .is_some_and(|(_, o)| o.account_id() == id)
            || self.dot_watch.as_ref().is_some_and(|w| w.account() == id)
            || self.outbound_session_busy(id, false)
            || self.signed_files_scope_blocks(id)
            || self.sidebar_title_ambiguous_work(cx)
        {
            return false;
        }
        DirectTitleReview::eligible(&self.data, id, &self.room_caps_busy_ids()).is_ok()
    }
    fn sidebar_title_ambiguous_work(&self, cx: &App) -> bool {
        !self.busy.is_empty()
            || !self.streaming.is_empty()
            || !self.approving.is_empty()
            || !self.unsent_dispatches.is_empty()
            || self.other_profile_runtime_in_flight
            || self.other_profile_runtime_pending.is_some()
            || self.dot_primary_pending.is_some()
            || self.verified_memory_pending.is_some()
            || self.signed_files_lease.is_some()
            || self.signed_files_dialog.is_some()
            || self.reply_files_dialog.is_some()
            || self.mixed_attachment_dialog.is_some()
            || self.reply_files_read.is_some()
            || self.reply_files_lease.is_some()
            || self.mixed_attachment_worker.is_some()
            || self.mixed_send_lease.is_some()
            || self.group_text_worker.is_some()
            || self.library_url_worker.is_some()
            || self.account_file_worker.is_some()
            || self.history_part_worker.is_some()
            || self.room_file_save_active()
            || self.library_url_picker.is_some()
            || self.library_url_review_dialog.is_some()
            || self.account_file_picker.is_some()
            || self.account_file_review.is_some()
            || self.history_part_review.is_some()
            || self.group_preview_dialog.is_some()
            || self.remote_preview_review.is_some()
            || self.remote_preview_worker.is_some()
            || self.dot_picker_request.is_some()
            || self.history_save_picker.is_some()
            || self.saved_document_worker_active()
            || self.sealed_memory.lifecycle_work_pending(cx)
            || self.goal_editor.lifecycle_work_pending()
            || self.page_editor.lifecycle_work_pending()
            || self.profile_create_editor.lifecycle_work_pending()
            || self.selected_runtime_editor.lifecycle_work_pending()
            || self.search_busy
            || self.slack_posting
            || self.workspace_context_chooser.is_some()
            || self.memory_snapshot_choice_pending()
            || self.local_memory_editor.pending()
            || self.verified_memory_review.is_some()
            || self.quick_brief.lifecycle_draft_pending(cx)
            || self.dot_create_draft.is_some()
            || self.dot_delete_draft.is_some()
            || self.dot_page_draft.is_some()
            || self.dot_goal_change.is_some()
            || self.dot_runtime_change.is_some()
            || self.dot_outbox_review.is_some()
            || self.schedule_create_review.is_some()
            || self.schedule_edit.is_some()
            || self.schedule_timing_review.is_some()
            || self.schedule_calendar.is_some()
            || self.artifact_open.is_some()
            || self.artifact_final_target.is_some()
            || self.other_profile_runtime_ui_pin.is_some()
            || self.dot_memory_source_review.is_some()
            || self.dot_memory_draft_origin.is_some()
            || self.dot_memory_save_review.is_some()
            || self.dot_batch_dialog.is_some()
            || self.room_caps_dialog.is_some()
            || self.room_move_dialog.is_some()
            || self.room_notes_dialog.is_some()
            || self.account_notes_dialog.is_some()
            || self.account_facts_dialog.is_some()
            || self.room_note_prompt_dialog.is_some()
            || self.room_remove_empty_dialog.is_some()
            || self.group_queue_removal_dialog.is_some()
            || self.group_queue_resume_dialog.is_some()
            || self.group_final_dialog.is_some()
            || self.selected_export_dialog.is_some()
            || self.prompt_editor_open
            || self.prompt_delete_review.is_some()
            || self.prompt_transfer.is_some()
            || self.schedule_delete_dialog.is_some()
            || self.schedule_retarget_dialog.is_some()
            || self.paused_schedule_run_dialog.is_some()
            || self.memory_migration_dialog.is_some()
            || self.mcp_preview.is_some()
            || self.mcp_import_dialog.is_some()
            || self.mcp_remove_dialog.is_some()
            || self.other_profile_runtime_draft.is_some()
            || self.unsent_ui.lifecycle_review_pending()
            || self.quarantine_settings.lifecycle_review_pending()
            || !self.secret.read(cx).value().trim().is_empty()
            || !self.dot_goal_draft.read(cx).value().trim().is_empty()
            || !self.dot_create_name.read(cx).value().trim().is_empty()
            || !self.dot_create_color.read(cx).value().trim().is_empty()
            || !self.dot_page_title.read(cx).value().trim().is_empty()
            || !self.dot_memory_edit_text.read(cx).value().trim().is_empty()
    }
    fn sidebar_title_capture(&self, id: Id, opening: Id, cx: &App) -> Option<SidebarTitlePin> {
        if !self.sidebar_title_ready(id, cx) {
            return None;
        }
        let Selection::Account(current) = self.selection else {
            return None;
        };
        Some(SidebarTitlePin {
            account: self
                .data
                .active_account(id, conclave::active_route::RouteUse::Direct)
                .ok()?
                .account()
                .clone(),
            lifecycle: self.data.account_lifecycle_revision(id).ok()?,
            credential: self.credentials.generation(id),
            origin: self
                .data
                .active_account(current, conclave::active_route::RouteUse::Direct)
                .ok()?
                .account()
                .clone(),
            origin_lifecycle: self.data.account_lifecycle_revision(current).ok()?,
            origin_credential: self.credentials.generation(current),
            navigation: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
            sections: self.data.local_sections().revision(),
            layout: self.sidebar_keyboard.menu_revision(),
            opening,
        })
    }
    fn sidebar_title_current(&self, pin: &SidebarTitlePin, cx: &App) -> bool {
        self.sidebar_title_capture(pin.account.id, pin.opening, cx)
            .as_ref()
            == Some(pin)
            && self.sidebar_keyboard.menu_row_current(
                &sidebar_keyboard::Roster::capture(&self.data, false),
                sidebar_keyboard::Row::Account(pin.account.id),
                pin.layout,
            )
    }
    pub(super) fn sidebar_account_title_pin(
        &self,
        id: Id,
        opening: Id,
        cx: &App,
    ) -> Option<SidebarTitlePin> {
        if self.sidebar_pin_menu_open != Some(opening) || self.rename_dialog.is_some() {
            return None;
        }
        let pin = self.sidebar_title_capture(id, opening, cx)?;
        self.sidebar_title_current(&pin, cx).then_some(pin)
    }
    pub(super) fn open_sidebar_account_title(
        &mut self,
        pin: &SidebarTitlePin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.keyboard_find_available(w, cx)
            || self
                .sidebar_account_title_pin(pin.account.id, pin.opening, cx)
                .as_ref()
                != Some(pin)
        {
            return false;
        }
        self.sidebar_pin_menu_open = None;
        self.open_account_rename_dialog(
            pin.account.clone(),
            RenameOrigin::Sidebar(Box::new(pin.clone())),
            w,
            cx,
        );
        true
    }
    fn retire_sidebar_title_observations(&mut self, id: Id) {
        self.workspace_quota.forget(id);
        self.observed_unread.forget(id);
        self.dots.remove(&id);
        self.roomless_dots.remove(&id);
        self.model_catalogs.remove(&id);
        self.native.invalidate_accounts(&BTreeSet::from([id]));
        if self
            .last_dot_history_read
            .as_ref()
            .is_some_and(|(a, _)| a.id == id)
        {
            self.last_dot_history_read = None;
        }
        if self
            .dot_threads_observed
            .as_ref()
            .is_some_and(|(a, _)| a.id == id)
        {
            self.dot_threads_observed = None;
        }
        if self
            .dot_goal_observed
            .as_ref()
            .is_some_and(|(a, _)| a.id == id)
        {
            self.dot_goal_observed = None;
        }
        if self
            .dot_usage_limits
            .as_ref()
            .is_some_and(|(a, _)| a.id == id)
        {
            self.dot_usage_limits = None;
        }
        if self
            .dot_usage_models
            .as_ref()
            .is_some_and(|(a, _)| a.id == id)
        {
            self.dot_usage_models = None;
        }
        if self
            .dot_library_observed
            .as_ref()
            .is_some_and(|r| r.account_id() == id)
        {
            self.dot_library_observed = None;
        }
        if self
            .dot_saved_preview
            .as_ref()
            .is_some_and(|r| r.target.id == id)
        {
            self.dot_saved_preview = None;
        }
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
        let origin = RenameOrigin::Settings(
            self.selection,
            self.group_management,
            self.app_settings_scope_pin(cx),
        );
        self.open_account_rename_dialog(account, origin, w, cx);
    }
    fn open_account_rename_dialog(
        &mut self,
        account: Account,
        origin: RenameOrigin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| InputState::new(w, cx).default_value(account.name.clone()));
        cx.observe(&input, |this, observed, cx| {
            if let Some(d) = this
                .rename_dialog
                .as_mut()
                .filter(|d| d.input.entity_id() == observed.entity_id())
            {
                let raw = d.input.read(cx).value().to_string();
                if matches!(d.origin, RenameOrigin::Sidebar(_)) && d.raw_value != raw {
                    d.raw_value = raw;
                    d.action_nonce = Id::new_v4();
                    d.review = None;
                    d.error = None;
                } else if d.review.as_ref().is_some_and(|r| r.label() != raw.trim()) {
                    d.review = None;
                    d.error = None;
                }
            }
            cx.notify();
        })
        .detach();
        // Change events are not coalesced like observations; an edit that
        // returns to the same raw value must still retire the painted review.
        cx.subscribe(&input, |this, observed, event, cx| {
            if matches!(event, gpui_kit::component::input::InputEvent::Change)
                && let Some(d) = this.rename_dialog.as_mut().filter(|d| {
                    d.input.entity_id() == observed.entity_id()
                        && matches!(d.origin, RenameOrigin::Sidebar(_))
                })
            {
                d.raw_value = d.input.read(cx).value().to_string();
                d.action_nonce = Id::new_v4();
                d.review = None;
                d.error = None;
                cx.notify();
            }
        })
        .detach();
        let review_focus = cx.focus_handle();
        let confirm_focus = cx.focus_handle();
        let cancel_focus = cx.focus_handle();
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
                    let d = view.rename_dialog.as_ref().unwrap();
                    let reviewed = d.current_review(cx).is_some();
                    let review_action = d.sidebar_action(cx);
                    let confirm_action = review_action.clone();
                    let sidebar = review_action.is_some();
                    let review_focus = d.review_focus.clone();
                    let confirm_focus = d.confirm_focus.clone();
                    let cancel_focus = d.cancel_focus.clone();
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("account-rename-cancel")
                                .when(sidebar, |b| b.track_focus(&cancel_focus))
                                .label("Cancel")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.close_account_rename(dialog_id, w, cx)
                                })),
                        )
                        .child(
                            Button::new("account-rename-review")
                                .when(sidebar, |b| b.track_focus(&review_focus))
                                .label("Review label")
                                .disabled(reviewed)
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.review_account_rename_painted(
                                        dialog_id,
                                        review_action.as_ref(),
                                        w,
                                        cx,
                                    )
                                })),
                        )
                        .child(
                            Button::new("account-rename-confirm")
                                .when(sidebar, |b| b.track_focus(&confirm_focus))
                                .primary()
                                .label("Rename locally")
                                .disabled(!reviewed)
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.commit_account_rename_painted(
                                        dialog_id,
                                        confirm_action.as_ref(),
                                        w,
                                        cx,
                                    )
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
            raw_value: account.name.clone(),
            account,
            input,
            action_nonce: Id::new_v4(),
            review_focus,
            confirm_focus,
            cancel_focus,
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
    fn rename_review(&self, cx: &Context<Self>) -> conclave::Result<RenameReview> {
        let d = self.rename_dialog.as_ref().ok_or(Error::Conflict)?;
        match &d.origin {
            RenameOrigin::Settings(selection, management, scope) => {
                if (*selection, *management, scope)
                    != (
                        self.selection,
                        self.group_management,
                        &self.app_settings_scope_pin(cx),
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
                .map(RenameReview::Settings)
            }
            RenameOrigin::Sidebar(pin) => {
                if !self.sidebar_title_current(pin, cx) || d.input.read(cx).is_composing() {
                    return Err(Error::Conflict);
                }
                DirectTitleReview::prepare(
                    &self.data,
                    d.account.id,
                    &d.input.read(cx).value(),
                    &self.room_caps_busy_ids(),
                )
                .map(RenameReview::Sidebar)
            }
        }
    }
    fn rename_painted_current(
        &self,
        dialog_id: DialogId,
        action: Option<&EditorAction>,
        w: &mut Window,
        cx: &mut App,
    ) -> bool {
        let Some(d) = self
            .rename_dialog
            .as_ref()
            .filter(|d| d.handle == dialog_id)
        else {
            return false;
        };
        if d.sidebar_action(cx).as_ref() != action {
            return false;
        }
        if !matches!(d.origin, RenameOrigin::Sidebar(_)) {
            return true;
        }
        // The stock Dialog owns the actual focus trap; retain handles on
        // its own input and buttons. A later covering dialog/sheet/prompt
        // cannot authorize actions from this underlying title editor.
        w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
            && !w.has_active_prompt()
            && (d.input.read(cx).focus_handle(cx).contains_focused(w, cx)
                || d.review_focus.contains_focused(w, cx)
                || d.confirm_focus.contains_focused(w, cx)
                || d.cancel_focus.contains_focused(w, cx))
    }
    fn review_account_rename_painted(
        &mut self,
        dialog_id: DialogId,
        action: Option<&EditorAction>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.rename_painted_current(dialog_id, action, w, cx) {
            return;
        }
        self.review_account_rename_impl(dialog_id, cx);
    }
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    fn review_account_rename(&mut self, dialog_id: DialogId, cx: &mut Context<Self>) {
        if self.rename_dialog.as_ref().is_some_and(|d| {
            d.handle == dialog_id && matches!(d.origin, RenameOrigin::Settings(..))
        }) {
            self.review_account_rename_impl(dialog_id, cx);
        }
    }
    fn review_account_rename_impl(&mut self, dialog_id: DialogId, cx: &mut Context<Self>) {
        if !self.rename_dialog_matches(dialog_id) {
            return;
        }
        let result = self.rename_review(cx);
        if let Some(d) = self.rename_dialog.as_mut() {
            d.action_nonce = Id::new_v4();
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
    fn commit_account_rename_painted(
        &mut self,
        dialog_id: DialogId,
        action: Option<&EditorAction>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.rename_painted_current(dialog_id, action, w, cx) {
            return;
        }
        self.commit_account_rename_impl(dialog_id, w, cx);
    }
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    fn commit_account_rename(
        &mut self,
        dialog_id: DialogId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.commit_account_rename_painted(dialog_id, None, w, cx);
    }
    fn commit_account_rename_impl(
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
            match &current {
                RenameReview::Settings(review) => {
                    let busy = self.ownership_busy_ids();
                    self.store
                        .save_account_rename(&mut self.data, review, &busy)?;
                    self.reconcile_local_drafts();
                }
                RenameReview::Sidebar(review) => {
                    let busy = self.room_caps_busy_ids();
                    self.store
                        .save_direct_title(&mut self.data, review, &busy)?;
                    self.retire_sidebar_title_observations(review.account().id);
                }
            }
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
                    d.action_nonce = Id::new_v4();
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
            if matches!(review, RenameReview::Settings(_)) {
                body = body.child(div().text_xs().text_color(cx.theme().muted_foreground).child("Kept drafts tied to the old exact account may require explicit copy or discard."));
            } else {
                body=body.child(div().text_xs().text_color(cx.theme().muted_foreground).child("Only the reviewed local title changes. Current chat, drafts, observers, schedules and queued records stay unchanged."));
            }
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

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod sidebar_tests {
    use super::*;
    use gpui_kit::test::{TestQueryExt, TestWindowExt};
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn native_sidebar_direct_title_only_preserves_other_chat() {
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
        let live_dir = dir.path().join("live");
        std::fs::create_dir(&live_dir).unwrap();
        let path = live_dir.join("state.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let create = |suffix: &str| {
            let mut a =
                Account::new("Same label", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("fixture-profile-{suffix}"));
            a.remote_room = Some(format!("fixture-room-{suffix}"));
            a
        };
        let a = create("a");
        let b = create("b");
        let c = create("blocked");
        for account in [&a, &b, &c] {
            data.add_account(account.clone()).unwrap();
        }
        data.set_account_pinned(b.id, true).unwrap();
        let job = data
            .add_schedule(
                conclave::schedule::Schedule::new(
                    c.clone(),
                    "paused fixture",
                    "local",
                    conclave::now_ms(),
                    10,
                    None,
                )
                .unwrap(),
            )
            .unwrap();
        data.pause_schedule(job).unwrap();
        let before = data.clone();
        let now = conclave::now_ms();
        let stamp =
            time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(now - 10) * 1_000_000)
                .unwrap();
        let timestamp = format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
            stamp.year(),
            u8::from(stamp.month()),
            stamp.day(),
            stamp.hour(),
            stamp.minute(),
            stamp.second(),
            stamp.millisecond()
        );
        for account in [&a, &b] {
            let row=conclave::dot::verified_message_for_desktop_fixture(account,&serde_json::json!({"id":"fixture-msg","room_id":account.remote_room,"account_user_id":"fixture-dot-member","created_at":timestamp,"text":"retained synthetic"})).unwrap();
            data.append(account.id, row).unwrap();
        }
        store.save(&data).unwrap();
        let baseline = std::fs::read(&path).unwrap();
        let mut expected = data.clone();
        expected.account_mut(b.id).unwrap().name = "Second reviewed label".into();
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
                        origin: Default::default(),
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
        let row = |id| SharedString::from(format!("account-{id}"));
        let flag = Arc::new(AtomicBool::new(false));
        let generations = app
            .update_window(handle, |_, w, cx| {
                view.update(cx, |v, cx| {
                    for account in [&a, &b] {
                        v.credentials
                            .set(account.id, format!("fixture-session-{}", account.id))
                            .unwrap();
                        let generation = v.credentials.generation(account.id).unwrap();
                        v.observed_unread.observe_live(
                            &before,
                            &v.data,
                            &v.credentials,
                            conclave::observed_unread::Observation {
                                account,
                                generation,
                                started_ms: now - 1000,
                                now_ms: now,
                                window_inactive: true,
                            },
                        );
                        let quota = workspace_quota::QuotaAccountPin::capture(
                            &v.data,
                            &v.credentials,
                            account.id,
                        )
                        .unwrap();
                        v.workspace_quota.record(
                            &v.data,
                            &v.credentials,
                            quota,
                            conclave::dot_goal::DotRateLimits {
                                plan_type: None,
                                primary: None,
                                secondary: None,
                            },
                            now,
                        );
                    }
                    cx.notify();
                });
                w.render_frame(cx);
                w.click(row(a.id), cx);
                view.update(cx, |v, cx| {
                    v.dot_pane = DotPane::Chat;
                    v.workbench_page = WorkbenchPage::Chat;
                    v.dot_live = Some((a.clone(), flag.clone()));
                    v.composer
                        .update(cx, |i, cx| i.set_value("Current unrelated draft", w, cx));
                    cx.notify();
                });
                w.render_frame(cx);
                let v = view.read(cx);
                assert!(v.sidebar_title_ready(b.id, cx));
                assert!(!v.sidebar_title_ready(c.id, cx));
                assert!(
                    v.workspace_quota.has_observation_for_fixture(a.id)
                        && v.workspace_quota.has_observation_for_fixture(b.id)
                );
                assert!(
                    v.observed_unread
                        .summary(&v.data, &v.credentials, b.id)
                        .is_some()
                );
                (
                    v.profile_switch_route_generation,
                    v.app_settings_scope_generation,
                    v.account_fact_scope_generation,
                    v.schedule_row_action_generation,
                )
            })
            .unwrap();
        app.run_until_parked();
        // The blocked paused-schedule target still offers its ordinary pin,
        // but Sidebar title-only rename stays disabled and points to Settings.
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.right_click(row(c.id), cx);
            w.render_frame(cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let item = w
                .find_all_by_label("Rename (use Settings if unavailable)")
                .into_iter()
                .find(|n| n.role() == Some(gpui_kit::Role::MenuItem))
                .unwrap();
            assert!(item.visible());
            assert_eq!(item.disabled(), Some(true));
            w.press("escape", cx);
        })
        .unwrap();
        app.run_until_parked();
        // Actual context menu of the nonselected pinned row.
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.right_click(row(b.id), cx);
            w.render_frame(cx)
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let item = w
                .find_all_by_label("Rename")
                .into_iter()
                .find(|n| n.role() == Some(gpui_kit::Role::MenuItem))
                .unwrap();
            assert!(item.visible());
            assert_ne!(item.disabled(), Some(true));
            w.within("popup-menu")
                .click(item.path().last().unwrap().clone(), cx);
            w.render_frame(cx);
            assert!(w.find("account-rename-input").visible());
        })
        .unwrap();
        app.run_until_parked();
        fn edit(
            app: &mut gpui_kit::HeadlessAppContext,
            handle: gpui_kit::AnyWindowHandle,
            label: &str,
        ) {
            app.update_window(handle, |_, w, cx| {
                w.render_frame(cx);
                w.click("account-rename-input", cx);
                w.press("ctrl-a", cx);
                w.input(label, cx);
                w.render_frame(cx);
            })
            .unwrap();
            app.run_until_parked();
            app.update_window(handle, |_, w, cx| {
                w.render_frame(cx);
                w.click("account-rename-review", cx);
                w.render_frame(cx);
                assert!(w.find("account-rename-reviewed").visible());
            })
            .unwrap();
            app.run_until_parked();
        }
        edit(&mut app, handle, "First review");
        let (dialog, old_action) = app
            .update_window(handle, |_, _, cx| {
                let d = view.read(cx).rename_dialog.as_ref().unwrap();
                (d.handle, d.sidebar_action(cx).unwrap())
            })
            .unwrap();
        edit(&mut app, handle, "Second reviewed label");
        app.update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.commit_account_rename_painted(dialog, Some(&old_action), w, cx);
                assert_eq!(v.data.account(b.id).unwrap().name, "Same label");
                assert!(v.rename_dialog.as_ref().unwrap().review.is_some());
            });
            assert_eq!(std::fs::read(&path).unwrap(), baseline);
        })
        .unwrap();
        // Bring the raw value back in one input-turn. The actual Change
        // event subscription must retire even this same-value ABA.
        let prior = app
            .update_window(handle, |_, w, cx| {
                let action = view
                    .read(cx)
                    .rename_dialog
                    .as_ref()
                    .unwrap()
                    .sidebar_action(cx)
                    .unwrap();
                w.click("account-rename-input", cx);
                w.press("ctrl-a", cx);
                w.input("Temporary edit", cx);
                w.press("ctrl-a", cx);
                w.input("Second reviewed label", cx);
                w.render_frame(cx);
                action
            })
            .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            let d = view.read(cx).rename_dialog.as_ref().unwrap();
            assert_eq!(d.input.read(cx).value().as_ref(), "Second reviewed label");
            assert!(d.review.is_none());
            view.update(cx, |v, cx| {
                assert!(!v.rename_painted_current(dialog, Some(&prior), w, cx))
            });
        })
        .unwrap();
        edit(&mut app, handle, "Second reviewed label");
        let (cover, covering_action) = app
            .update_window(handle, |_, w, cx| {
                let action = view
                    .read(cx)
                    .rename_dialog
                    .as_ref()
                    .unwrap()
                    .sidebar_action(cx)
                    .unwrap();
                let cover = w.open_dialog(cx, |d, _, _| {
                    d.title("Synthetic covering dialog")
                        .child(div().child("No title authorization"))
                });
                w.render_frame(cx);
                (cover, action)
            })
            .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            view.update(cx, |v, cx| {
                assert!(!v.rename_painted_current(dialog, Some(&covering_action), w, cx));
                v.commit_account_rename_painted(dialog, Some(&covering_action), w, cx);
                assert!(v.rename_dialog.as_ref().unwrap().review.is_some());
                assert_eq!(v.data.account(b.id).unwrap().name, "Same label");
            });
            w.close_dialog_by_id(cover, cx);
            w.render_frame(cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            // Exact current review must not mutate memory on a real moved
            // workspace lease failure. No other filesystem/user data.
            let moved = dir.path().join("moved");
            std::fs::rename(&live_dir, &moved).unwrap();
            std::fs::create_dir(&live_dir).unwrap();
            w.render_frame(cx);
            w.click("account-rename-confirm", cx);
            w.render_frame(cx);
            assert!(w.find("account-rename-error").visible());
            assert_eq!(view.read(cx).data.account(b.id).unwrap().name, "Same label");
            std::fs::remove_dir(&live_dir).unwrap();
            std::fs::rename(&moved, &live_dir).unwrap();
        })
        .unwrap();
        app.run_until_parked();
        edit(&mut app, handle, "Second reviewed label");
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click("account-rename-confirm", cx);
            w.render_frame(cx);
            let v = view.read(cx);
            assert!(v.rename_dialog.is_none());
            assert_eq!(
                serde_json::to_value(&v.data).unwrap(),
                serde_json::to_value(&expected).unwrap()
            );
            assert!(v.selection == Selection::Account(a.id));
            assert_eq!(
                v.composer.read(cx).value().as_ref(),
                "Current unrelated draft"
            );
            assert!(
                v.dot_live
                    .as_ref()
                    .is_some_and(|(account, lease)| account == &a && Arc::ptr_eq(lease, &flag))
            );
            assert!(!flag.load(Ordering::Acquire));
            assert_eq!(
                (
                    v.profile_switch_route_generation,
                    v.app_settings_scope_generation,
                    v.account_fact_scope_generation,
                    v.schedule_row_action_generation
                ),
                generations
            );
            assert!(
                v.workspace_quota.has_observation_for_fixture(a.id)
                    && !v.workspace_quota.has_observation_for_fixture(b.id)
            );
            assert!(
                v.observed_unread
                    .summary(&v.data, &v.credentials, a.id)
                    .is_some()
                    && v.observed_unread
                        .summary(&v.data, &v.credentials, b.id)
                        .is_none()
            );
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap())
                    .unwrap(),
                serde_json::to_value(&expected).unwrap()
            );
        })
        .unwrap();
        app.run_until_parked();
        // Menu authorization and exact target ABA outside the real pointer
        // witness. All changes are synthetic staged state, no target Store writes.
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            view.update(cx, |v, cx| {
                let first = Id::new_v4();
                v.sidebar_pin_menu_open = Some(first);
                let pin = v.sidebar_account_title_pin(b.id, first, cx).unwrap();
                v.sidebar_pin_menu_open = Some(Id::new_v4());
                assert!(!v.open_sidebar_account_title(&pin, w, cx));
                let old = v.data.clone();
                v.data
                    .create_owned_room("group", vec![b.id], conclave::RoomMode::Manual)
                    .unwrap();
                assert!(!v.sidebar_title_current(&pin, cx));
                v.data = old;
                // Exact actual Archive/Restore in a separate fixture changes
                // lifecycle revision, never the displayed workspace.
                let stable = v.data.clone();
                let lifecycle_store = Store::new(dir.path().join("lifecycle.json"))
                    .lock()
                    .unwrap();
                let mut changed = stable.clone();
                lifecycle_store.save(&changed).unwrap();
                for target in [
                    conclave::account_lifecycle::LifecycleState::Archived,
                    conclave::account_lifecycle::LifecycleState::Active,
                ] {
                    let review = conclave::account_lifecycle::LifecycleReview::prepare(
                        &changed,
                        &v.credentials,
                        b.id,
                        target,
                        &BTreeSet::new(),
                    )
                    .unwrap();
                    let approval = review.id();
                    lifecycle_store
                        .confirm_account_lifecycle(
                            &mut changed,
                            &v.credentials,
                            review,
                            approval,
                            &BTreeSet::new(),
                        )
                        .unwrap();
                    v.data = changed.clone();
                    assert!(!v.sidebar_title_current(&pin, cx));
                }
                v.data = stable;
                let nav = v.profile_switch_route_generation;
                v.profile_switch_route_generation = Id::new_v4();
                assert!(!v.sidebar_title_current(&pin, cx));
                v.profile_switch_route_generation = nav;
                v.credentials
                    .set(b.id, "synthetic-replacement".into())
                    .unwrap();
                assert!(!v.sidebar_title_current(&pin, cx));
                v.sidebar_pin_menu_open = None;
                v.dot_live = None;
                cx.notify();
            });
        })
        .unwrap();
    }
}
