//! Exact current assistant row pin shared by local Copy and Read actions.
//! The same pin is used by short and retained direct transcript renderers.
use super::*;
use gpui_kit::component::WindowExt as _;
use ring::digest::{Context as DigestContext, SHA256};
use std::{io::Write, rc::Rc};

#[derive(Clone, PartialEq, Eq)]
struct Scope {
    account: Account,
    scroll_generation: Id,
    settings_generation: Id,
}

/// Retain a digest, not a second copy of the private message in the callback.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct DirectCopyPin {
    scope: Arc<Scope>,
    message: Id,
    revision: [u8; 32],
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct DirectAttachmentPin {
    row: DirectCopyPin,
    credential_generation: Id,
    navigation: Id,
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct DirectTaskInspectPin {
    row: DirectCopyPin,
    lifecycle: Option<Id>,
    credential_generation: Id,
    navigation: Id,
    search: Option<(Id, bool, SharedString)>,
}
impl DirectTaskInspectPin {
    pub(super) fn account_id(&self) -> Id {
        self.row.account_id()
    }
    pub(super) fn message_id(&self) -> Id {
        self.row.message_id()
    }
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct DirectOptionInspectPin {
    row: DirectCopyPin,
    lifecycle: Option<Id>,
    credential_generation: Id,
    navigation: Id,
    search: Option<(Id, bool, SharedString)>,
}
impl DirectOptionInspectPin {
    pub(super) fn account_id(&self) -> Id {
        self.row.account_id()
    }
    pub(super) fn message_id(&self) -> Id {
        self.row.message_id()
    }
}
/// Exact local draft/route lifetime, independent of native Reply authority.
#[derive(Clone, PartialEq, Eq)]
struct QuoteScope {
    lifecycle: Option<Id>,
    credential_generation: Option<Id>,
    navigation: Id,
    draft_revision: Id,
    pane: DotPane,
    inspector: bool,
    search: Option<(Id, bool, SharedString)>,
}
#[derive(Clone, PartialEq, Eq)]
struct DirectQuotePin {
    row: DirectCopyPin,
    quote: QuoteScope,
}
#[derive(Clone)]
pub(super) struct CopyRowAction {
    owner: WeakEntity<View>,
    scope: Arc<Scope>,
    expanded: Rc<BTreeMap<Id, DirectCopyPin>>,
    attachment_generation: Option<Id>,
    attachment_navigation: Id,
    attachment_enabled: bool,
    attachment_preview_enabled: bool,
    task_inspect_enabled: bool,
    option_inspect_enabled: bool,
    option_send_enabled: bool,
    task_lifecycle: Option<Option<Id>>,
    task_search: Option<(Id, bool, SharedString)>,
    quote: Option<QuoteScope>,
}

fn attachment_row(message: &Message) -> bool {
    message.role == Role::Assistant
        && message.delivery == Delivery::Accepted
        && message.member.is_none()
        && message
            .remote_id
            .as_deref()
            .is_some_and(conclave::dot::valid_id)
        && !message.dot_attachments.is_empty()
        && message.text != conclave::export::REMOTE_DELETED_NOTICE
}
impl DirectAttachmentPin {
    pub(super) fn account_id(&self) -> Id {
        self.row.account_id()
    }
}
fn quoteable(message: &Message) -> bool {
    matches!(message.role, Role::User | Role::Assistant)
        && message.member.is_none()
        && !message.text.trim().is_empty()
        && message.text != conclave::export::REMOTE_DELETED_NOTICE
}
fn copyable(message: &Message) -> bool {
    message.role == Role::Assistant
        && message.delivery == Delivery::Accepted
        && !message.text.trim().is_empty()
        && message.text != conclave::export::REMOTE_DELETED_NOTICE
}

/// Stream the exact serialized row into the digest rather than allocate a
/// second serialized copy of long private message text during row rendering.
struct DigestWriter(DigestContext);
impl Write for DigestWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
pub(super) fn revision(message: &Message) -> Option<[u8; 32]> {
    let mut writer = DigestWriter(DigestContext::new(&SHA256));
    serde_json::to_writer(&mut writer, message).ok()?;
    writer.0.finish().as_ref().try_into().ok()
}
impl CopyRowAction {
    pub(super) fn pin(&self, message: &Message) -> Option<DirectCopyPin> {
        if !copyable(message) {
            return None;
        }
        Some(DirectCopyPin {
            scope: self.scope.clone(),
            message: message.id,
            revision: revision(message)?,
        })
    }

    pub(super) fn reply_pin(&self, message: &Message) -> Option<DirectCopyPin> {
        if !conclave::dot_reply_send::text_target(message) {
            return None;
        }
        Some(DirectCopyPin {
            scope: self.scope.clone(),
            message: message.id,
            revision: revision(message)?,
        })
    }

    fn quote_pin(
        &self,
        message: &Message,
        existing: Option<&DirectCopyPin>,
    ) -> Option<DirectQuotePin> {
        if !quoteable(message) {
            return None;
        }
        let quote = self.quote.clone()?;
        // Accepted Assistant rows already have this exact digest for Copy/
        // Read. Reuse it rather than hash the same large private row again.
        let row = match existing {
            Some(pin) if pin.message == message.id && pin.scope == self.scope => pin.clone(),
            _ => DirectCopyPin {
                scope: self.scope.clone(),
                message: message.id,
                revision: revision(message)?,
            },
        };
        Some(DirectQuotePin { row, quote })
    }
    pub(super) fn quote_text_button(
        &self,
        message: &Message,
        existing: Option<&DirectCopyPin>,
    ) -> Option<Button> {
        if !quoteable(message) {
            return None;
        }
        let pin = self.quote_pin(message, existing);
        let owner = self.owner.clone();
        Some(Button::new(SharedString::from(format!("direct-quote-text-{}",message.id)))
            .small().ghost().compact().label("Quote text")
            .tooltip("Insert a short literal quote into an empty local draft. Not a native Reply; nothing sent.")
            .accessibility_label("Quote text into empty draft")
            .disabled(pin.is_none())
            .on_click(move|_,w,app| {
                if let Some(pin)=pin.as_ref() {
                    let _=owner.update(app,|view,cx|view.prepare_direct_quote_text(pin,w,cx));
                }
            }))
    }
    pub(super) fn task_inspect_pin(
        &self,
        message: &Message,
        existing: Option<&DirectCopyPin>,
    ) -> Option<DirectTaskInspectPin> {
        if !conclave::dot_attached_task::task_inspect_candidate(&self.scope.account, message) {
            return None;
        }
        let row = match existing {
            Some(pin) if pin.message == message.id && pin.scope == self.scope => pin.clone(),
            _ => DirectCopyPin {
                scope: self.scope.clone(),
                message: message.id,
                revision: revision(message)?,
            },
        };
        Some(DirectTaskInspectPin {
            row,
            lifecycle: self.task_lifecycle?,
            credential_generation: self.attachment_generation?,
            navigation: self.attachment_navigation,
            search: self.task_search.clone(),
        })
    }
    pub(super) fn task_inspect_button(
        &self,
        message: &Message,
        existing: Option<&DirectCopyPin>,
    ) -> Option<Button> {
        if !conclave::dot_attached_task::task_inspect_candidate(&self.scope.account, message) {
            return None;
        }
        let pin = self.task_inspect_pin(message, existing);
        let owner = self.owner.clone();
        Some(Button::new(SharedString::from(format!("direct-task-inspect-{}", message.id)))
            .small().outline().label("Inspect task")
            .tooltip("Review a one-time read of the attached task status. No changes or automatic refresh.")
            .disabled(!self.task_inspect_enabled || pin.is_none())
            .on_click(move|_,w,app| if let Some(pin)=pin.as_ref() {
                let _=owner.update(app, |view,cx| view.open_direct_task_inspect(pin,w,cx));
            }))
    }
    pub(super) fn option_inspect_pin(
        &self,
        message: &Message,
        existing: Option<&DirectCopyPin>,
    ) -> Option<DirectOptionInspectPin> {
        if !conclave::dot_option_inspect::option_inspect_candidate(&self.scope.account, message) {
            return None;
        }
        let row = match existing {
            Some(pin) if pin.message == message.id && pin.scope == self.scope => pin.clone(),
            _ => DirectCopyPin {
                scope: self.scope.clone(),
                message: message.id,
                revision: revision(message)?,
            },
        };
        Some(DirectOptionInspectPin {
            row,
            lifecycle: self.task_lifecycle?,
            credential_generation: self.attachment_generation?,
            navigation: self.attachment_navigation,
            search: self.task_search.clone(),
        })
    }
    pub(super) fn option_inspect_button(
        &self,
        message: &Message,
        existing: Option<&DirectCopyPin>,
    ) -> Option<Button> {
        if !conclave::dot_option_inspect::option_inspect_candidate(&self.scope.account, message) {
            return None;
        }
        let pin = self.option_inspect_pin(message, existing);
        let owner = self.owner.clone();
        Some(Button::new(SharedString::from(format!("direct-option-inspect-{}", message.id)))
            .small().outline().label("Check question")
            .tooltip("Review a bounded one-time check of this question and its replies. No sends or automatic refresh.")
            .disabled(!self.option_inspect_enabled || pin.is_none())
            .on_click(move|_,w,app| if let Some(pin)=pin.as_ref() {
                let _=owner.update(app, |view,cx| view.open_direct_option_inspect(pin,w,cx));
            }))
    }
    pub(super) fn option_send_button(
        &self,
        message: &Message,
        existing: Option<&DirectCopyPin>,
    ) -> Button {
        let pin = self.option_inspect_pin(message, existing);
        let owner = self.owner.clone();
        Button::new(SharedString::from(format!(
            "direct-option-send-{}",
            message.id
        )))
        .small()
        .outline()
        .label("Choose option…")
        .tooltip("Review one exact literal choice. Nothing is sent until confirmed.")
        .disabled(!self.option_send_enabled || pin.is_none())
        .on_click(move |_, w, app| {
            if let Some(pin) = pin.as_ref() {
                let _ = owner.update(app, |view, cx| view.open_direct_option_send(pin, w, cx));
            }
        })
    }
    pub(super) fn attachment_pin(&self, message: &Message) -> Option<DirectAttachmentPin> {
        if !attachment_row(message) {
            return None;
        }
        Some(DirectAttachmentPin {
            row: DirectCopyPin {
                scope: self.scope.clone(),
                message: message.id,
                revision: revision(message)?,
            },
            credential_generation: self.attachment_generation?,
            navigation: self.attachment_navigation,
        })
    }
    pub(super) fn attachment_actions(
        &self,
        message: &Message,
        attachment: &conclave::dot::RemoteAttachment,
    ) -> Option<Div> {
        if !attachment_row(message) {
            return None;
        }
        let identity = attachment
            .file_id
            .as_deref()
            .or(attachment.attachment_id.as_deref())
            .filter(|id| conclave::dot::valid_id(id))?;
        let painted = self.attachment_pin(message);
        let owner = self.owner.clone();
        let enabled = self.attachment_enabled && painted.is_some();
        let save=Button::new(SharedString::from(format!("direct-attachment-save-{}-{identity}",message.id))).small().outline()
            .label("Save attachment…").accessibility_label(format!("Save attachment {}",attachment.name.as_deref().unwrap_or("attachment")))
            .tooltip("Choose a new local file, review the exact latest-history attachment, then explicitly download. Stop active observation first; no automatic fallback.")
            .disabled(!enabled);
        let save_pin = painted.clone();
        let save_attachment = attachment.clone();
        let save_owner = owner.clone();
        let save = save.on_click(move |_, w, app| {
            if let Some(pin) = save_pin.as_ref() {
                let _ = save_owner.update(app, |view, cx| {
                    view.choose_direct_attachment_destination(pin, &save_attachment, w, cx)
                });
            }
        });
        // Known-file review stays on existing verified Media path. An exact
        // part-only identity instead uses the typed in-memory history preview.
        let preview_identity = if let Some(file) = attachment.file_id.as_deref() {
            (conclave::dot::valid_id(file)
                && message
                    .dot_attachments
                    .iter()
                    .filter(|candidate| candidate.file_id.as_deref() == Some(file))
                    .count()
                    == 1
                && attachment.attachment_id.as_ref().is_none_or(|part| {
                    message
                        .dot_attachments
                        .iter()
                        .filter(|candidate| candidate.attachment_id.as_ref() == Some(part))
                        .count()
                        == 1
                }))
            .then_some(file)
        } else {
            attachment.attachment_id.as_deref().filter(|part| {
                conclave::dot::valid_id(part)
                    && message
                        .dot_attachments
                        .iter()
                        .filter(|candidate| candidate.attachment_id.as_deref() == Some(*part))
                        .count()
                        == 1
            })
        };
        let preview=preview_identity.map(|identity| {
            let preview_attachment=attachment.clone();
            let part_only=attachment.file_id.is_none();
            Button::new(SharedString::from(format!("direct-attachment-preview-{}-{identity}",message.id))).small().outline()
                .label("Review preview").accessibility_label(format!("Review preview {}",attachment.name.as_deref().unwrap_or("attachment")))
                .tooltip(if part_only{"Review exact history attachment part for text or image in memory. Nothing fetched before confirmation; no file written."}else{"Open the existing Media review for this exact file. Nothing fetched before confirmation; no output file or alternate route."})
                .disabled(!self.attachment_preview_enabled||painted.is_none())
                .on_click(move|_,w,app|if let Some(pin)=painted.as_ref(){let _=owner.update(app,|view,cx|if part_only{view.open_direct_part_preview(pin,&preview_attachment,w,cx)}else{view.open_direct_attachment_preview(pin,&preview_attachment,w,cx)});})
        });
        Some(
            h_flex()
                .gap_1()
                .flex_wrap()
                .items_center()
                .child(save)
                .when_some(preview, |row, button| row.child(button)),
        )
    }
    pub(super) fn code_button(&self, pin: &DirectCopyPin, range: std::ops::Range<usize>) -> Button {
        let owner = self.owner.clone();
        let pin = pin.clone();
        Button::new(SharedString::from(format!(
            "direct-copy-code-{}-{}",
            pin.message, range.start
        )))
        .small()
        .ghost()
        .compact()
        .icon(gpui_kit::assets::IconName::Copy)
        .label("Copy code")
        .accessibility_label("Copy this code block")
        .tooltip("Copy only the rendered code to the clipboard; never execute")
        .on_click(move |_, w, app| {
            let _ = owner.update(app, |view, cx| {
                view.copy_direct_code(&pin, range.clone(), w, cx)
            });
        })
    }

    pub(super) fn owner(&self) -> WeakEntity<View> {
        self.owner.clone()
    }
    pub(super) fn expanded(&self, pin: &DirectCopyPin) -> bool {
        self.expanded.get(&pin.message) == Some(pin)
    }
    pub(super) fn buttons(&self, pin: &DirectCopyPin) -> impl IntoElement {
        let pin = pin.clone();
        let copy_pin = pin.clone();
        let share_pin = pin.clone();
        let share_owner = self.owner.clone();
        let owner = self.owner.clone();
        let read_owner = self.owner.clone();
        h_flex()
            .gap_1()
            .items_center()
            .child(
                Button::new(SharedString::from(format!(
                    "direct-copy-message-{}",
                    pin.message
                )))
                .small()
                .ghost()
                .icon(gpui_kit::assets::IconName::Copy)
                .tooltip("Copy message")
                .accessibility_label("Copy message")
                .on_click(move |_, w, app| {
                    let _ =
                        owner.update(app, |view, cx| view.copy_direct_message(&copy_pin, w, cx));
                }),
            )
            .child(
                Button::new(SharedString::from(format!(
                    "direct-share-message-{}",
                    pin.message
                )))
                .small()
                .ghost()
                .compact()
                .label("Share")
                .tooltip("Review local export of selected messages")
                .accessibility_label("Share selected message locally")
                .on_click(move |_, w, app| {
                    let _ = share_owner
                        .update(app, |view, cx| view.open_selected_export(&share_pin, w, cx));
                }),
            )
            .child(
                Button::new(SharedString::from(format!(
                    "direct-read-message-{}",
                    pin.message
                )))
                .small()
                .ghost()
                .compact()
                .label("Read")
                .tooltip("Read in side panel")
                .accessibility_label("Read in side panel")
                .on_click(move |_, w, app| {
                    let _ = read_owner.update(app, |view, cx| view.open_direct_reader(&pin, w, cx));
                }),
            )
    }
}
impl DirectCopyPin {
    pub(super) fn account_id(&self) -> Id {
        self.scope.account.id
    }
    pub(super) fn message_id(&self) -> Id {
        self.message
    }
    pub(super) fn resolve<'a>(&self, state: &'a Snapshot) -> Option<&'a Message> {
        self.resolve_with(state, copyable)
    }
    fn resolve_with<'a>(
        &self,
        state: &'a Snapshot,
        eligible: impl FnOnce(&Message) -> bool,
    ) -> Option<&'a Message> {
        let id = self.scope.account.id;
        state
            .active_account_for(
                &self.scope.account,
                conclave::active_route::RouteUse::Direct,
            )
            .ok()?;
        let mut exact = state.messages(id).iter().filter(|m| m.id == self.message);
        let message = exact.next()?;
        if exact.next().is_some()
            || !eligible(message)
            || conclave::export::is_remote_deleted(
                state,
                conclave::export_html::TranscriptTarget::DirectAccount(id),
                message,
            )
            || revision(message)? != self.revision
        {
            return None;
        }
        Some(message)
    }
}
impl View {
    fn direct_copy_route(&self, id: Id) -> Option<&Account> {
        if self.selection != Selection::Account(id)
            || self.group_management
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || self.workbench_tool.is_some()
            || self.command_palette.is_some()
            || self.saved_document.is_some()
            || self.dot_pane == DotPane::Native
        {
            return None;
        }
        self.direct_search_account()
            .filter(|account| account.id == id && account.provider == Provider::Dot)
    }
    pub(super) fn direct_copy_action(&self, id: Id, cx: &Context<Self>) -> Option<CopyRowAction> {
        let account = self.direct_copy_route(id)?.clone();
        let attachment_enabled = self.direct_attachment_button_enabled(id);
        Some(CopyRowAction {
            owner: cx.weak_entity(),
            scope: Arc::new(Scope {
                account,
                scroll_generation: self.direct_scroll_generation,
                settings_generation: self.app_settings_scope_generation,
            }),
            expanded: Rc::new(self.direct_article_expanded.clone()),
            attachment_generation: self.credentials.generation(id),
            attachment_navigation: self.profile_switch_route_generation,
            attachment_enabled,
            attachment_preview_enabled: attachment_enabled
                && self.direct_attachment_preview_local_ready(cx),
            task_inspect_enabled: self.direct_task_inspect_admission(id),
            option_inspect_enabled: self.direct_option_inspect_admission(id),
            option_send_enabled: self.direct_option_send_admission(id),
            task_lifecycle: self.data.account_lifecycle_revision(id).ok(),
            task_search: self.direct_task_search(id, cx),
            quote: self.direct_quote_scope(id, cx),
        })
    }

    fn direct_quote_scope(&self, id: Id, cx: &App) -> Option<QuoteScope> {
        let account = self.direct_copy_route(id)?;
        if self.workbench_page != WorkbenchPage::Chat
            || self.vault_busy
            || self.direct_reader.is_some()
            || self.selected_export_dialog.is_some()
            || self.remote_preview_review.is_some()
            || self.library_url_review_dialog.is_some()
            || self.library_url_picker.is_some()
            || self.room_file_save_active()
            || self.account_file_save_active()
            || self.history_media_save_active()
            || self.history_save_picker.is_some()
            || self.dot_outbox_review.is_some()
            || self.signed_files_dialog.is_some()
            || self.reply_intent_pending()
            || self.reply_files_local_active()
            || self.mixed_attachment_active()
            || self.prompt_fill.is_some()
            || self.restored_draft.is_some()
            || self.native.has_draft(cx)
            || self.attachment_draft_pending(cx)
            || self.dot_picker_request.is_some()
            || !self.composer.read(cx).value().is_empty()
            || self.composer.read(cx).is_composing()
            || self.direct_search_query.read(cx).is_composing()
            || self
                .data
                .accounts
                .iter()
                .any(|other| conclave::room_dispatch_fence::dot_alias(account, other))
        {
            return None;
        }
        Some(QuoteScope {
            lifecycle: self.data.account_lifecycle_revision(id).ok()?,
            credential_generation: self.credentials.generation(id),
            navigation: self.profile_switch_route_generation,
            draft_revision: self.dot_starter_draft_revision,
            pane: self.dot_pane,
            inspector: self.inspector,
            search: self
                .direct_search
                .as_ref()
                .filter(|s| s.account == *account)
                .map(|s| {
                    (
                        s.session,
                        s.filter,
                        self.direct_search_query.read(cx).value(),
                    )
                }),
        })
    }
    fn prepare_direct_quote_text(
        &mut self,
        pin: &DirectQuotePin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || w.has_active_prompt()
            || self.direct_quote_scope(pin.row.account_id(), cx).as_ref() != Some(&pin.quote)
            || !self.direct_row_scope_current(&pin.row)
        {
            return false;
        }
        let Some(message) = pin.row.resolve_with(&self.data, quoteable) else {
            return false;
        };
        if !self.direct_row_visible(&pin.row, message, cx) {
            return false;
        }
        let Some(text) = conclave::local_drafts::quote_text_draft(&message.text) else {
            return false;
        };
        // One explicit draft edit, never an automatic native Reply or send.
        self.dot_starter_draft_revision = Id::new_v4();
        self.composer
            .update(cx, |input, cx| input.set_value(text.clone(), w, cx));
        if self.composer.read(cx).value().as_ref() != text {
            self.composer
                .update(cx, |input, cx| input.set_value("", w, cx));
            self.status = "Quote could not be inserted exactly. Nothing sent.".into();
            cx.notify();
            return false;
        }
        self.composer.read(cx).focus_handle(cx).focus(w, cx);
        self.status = "Literal quote prepared in the local draft. Nothing sent.".into();
        cx.notify();
        true
    }
    fn direct_row_scope_current(&self, pin: &DirectCopyPin) -> bool {
        self.direct_copy_route(pin.scope.account.id) == Some(&pin.scope.account)
            && self.direct_scroll_generation == pin.scope.scroll_generation
            && self.app_settings_scope_generation == pin.scope.settings_generation
    }
    fn direct_row_visible(&self, pin: &DirectCopyPin, message: &Message, cx: &App) -> bool {
        // A retained action cannot reveal a row hidden by Matches-only.
        if self
            .direct_search
            .as_ref()
            .is_some_and(|search| search.account == pin.scope.account && search.filter)
        {
            let query = self.direct_search_query.read(cx).value();
            if !query.trim().is_empty()
                && direct_message_hits(std::slice::from_ref(message), &query).is_empty()
            {
                return false;
            }
        }
        true
    }
    pub(super) fn resolve_current_direct_row<'a>(
        &'a self,
        pin: &DirectCopyPin,
        cx: &App,
    ) -> Option<&'a Message> {
        if !self.direct_row_scope_current(pin) {
            return None;
        }
        let message = pin.resolve(&self.data)?;
        self.direct_row_visible(pin, message, cx).then_some(message)
    }
    pub(super) fn resolve_current_reply_row<'a>(
        &'a self,
        pin: &DirectCopyPin,
        cx: &App,
    ) -> Option<&'a Message> {
        if !self.direct_row_scope_current(pin) {
            return None;
        }
        let message = pin.resolve_with(&self.data, conclave::dot_reply_send::text_target)?;
        self.direct_row_visible(pin, message, cx).then_some(message)
    }
    fn direct_task_search(&self, id: Id, cx: &App) -> Option<(Id, bool, SharedString)> {
        self.direct_search
            .as_ref()
            .filter(|s| s.account.id == id)
            .map(|s| {
                (
                    s.session,
                    s.filter,
                    self.direct_search_query.read(cx).value(),
                )
            })
    }
    pub(super) fn resolve_current_task_row<'a>(
        &'a self,
        pin: &DirectTaskInspectPin,
        cx: &App,
    ) -> Option<&'a Message> {
        if !self.direct_row_scope_current(&pin.row)
            || self.profile_switch_route_generation != pin.navigation
            || self.credentials.generation(pin.account_id()) != Some(pin.credential_generation)
            || self.data.account_lifecycle_revision(pin.account_id()).ok() != Some(pin.lifecycle)
            || self.direct_task_search(pin.account_id(), cx) != pin.search
            || self.direct_search_query.read(cx).is_composing()
        {
            return None;
        }
        let message = pin.row.resolve_with(&self.data, |row| {
            conclave::dot_attached_task::task_inspect_candidate(&pin.row.scope.account, row)
        })?;
        self.direct_row_visible(&pin.row, message, cx)
            .then_some(message)
    }
    pub(super) fn resolve_current_option_row<'a>(
        &'a self,
        pin: &DirectOptionInspectPin,
        cx: &App,
    ) -> Option<&'a Message> {
        if !self.direct_row_scope_current(&pin.row)
            || self.profile_switch_route_generation != pin.navigation
            || self.credentials.generation(pin.account_id()) != Some(pin.credential_generation)
            || self.data.account_lifecycle_revision(pin.account_id()).ok() != Some(pin.lifecycle)
            || self.direct_task_search(pin.account_id(), cx) != pin.search
            || self.direct_search_query.read(cx).is_composing()
        {
            return None;
        }
        let message = pin.row.resolve_with(&self.data, |row| {
            conclave::dot_option_inspect::option_inspect_candidate(&pin.row.scope.account, row)
        })?;
        (self.direct_row_visible(&pin.row, message, cx)
            && conclave::dot_option_picker::current_direct_picker(
                &self.data,
                pin.account_id(),
                pin.message_id(),
            )
            .is_some())
        .then_some(message)
    }
    pub(super) fn resolve_current_attachment_row<'a>(
        &'a self,
        pin: &DirectAttachmentPin,
        cx: &App,
    ) -> Option<&'a Message> {
        if !self.direct_row_scope_current(&pin.row)
            || self.profile_switch_route_generation != pin.navigation
            || self.credentials.generation(pin.account_id()) != Some(pin.credential_generation)
        {
            return None;
        }
        let message = pin.row.resolve_with(&self.data, attachment_row)?;
        self.direct_row_visible(&pin.row, message, cx)
            .then_some(message)
    }
    fn copy_direct_code(
        &mut self,
        pin: &DirectCopyPin,
        range: std::ops::Range<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if w.has_active_dialog(cx) || w.has_active_sheet(cx) {
            return false;
        }
        let Some(code) = self
            .resolve_current_direct_row(pin, cx)
            .and_then(|message| {
                // Article previews are not the full parsed source; no copy action
                // is issued from those cards. Reject stale/malformed block ranges.
                if conclave::article::classify(&message.text).is_some() {
                    return None;
                }
                conclave_markdown::resolve_fenced_code(&message.text, range)
            })
        else {
            return false;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(code));
        self.status = "Code block copied locally".into();
        cx.notify();
        true
    }

    pub(super) fn copy_direct_message(
        &mut self,
        pin: &DirectCopyPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.direct_row_scope_current(pin) || w.has_active_dialog(cx) || w.has_active_sheet(cx)
        {
            return false;
        }
        let Some(message) = pin.resolve(&self.data) else {
            self.status = "Message changed; select it again. Nothing copied.".into();
            cx.notify();
            return false;
        };
        if !self.direct_row_visible(pin, message, cx) {
            return false;
        }
        // Exact original text, never rendered Markdown or attachment metadata.
        cx.write_to_clipboard(ClipboardItem::new_string(message.text.clone()));
        self.status = "Message copied locally".into();
        cx.notify();
        true
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod code_copy_tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn native_direct_quote_text_is_exact_empty_local_draft() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            for count in [24, 600] {
                std::thread::Builder::new()
                    .name(format!("direct-quote-{width}-{count}"))
                    .stack_size(64 * 1024 * 1024)
                    .spawn(move || exercise_quote(width, height, count))
                    .unwrap()
                    .join()
                    .unwrap();
            }
        }
    }
    fn exercise_quote(width: f32, height: f32, count: usize) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut account = Account::new(
            "Quote local",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.remote_profile = Some("fixture-profile".into());
        account.remote_room = Some("fixture-room".into());
        let id = account.id;
        data.add_account(account.clone()).unwrap();
        let member = Account::new(
            "Grouped member",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let member_id = member.id;
        data.add_account(member).unwrap();
        let private = data
            .append(
                member_id,
                Message::new(
                    Role::Assistant,
                    "Private retained text".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        let group = data
            .create_owned_room("Group", vec![member_id], RoomMode::Manual)
            .unwrap();
        let other = Account::new(
            "Other provider",
            Provider::OpenAiCompatible,
            Provider::OpenAiCompatible.default_url(),
            "fixture",
        )
        .unwrap();
        let other_id = other.id;
        data.add_account(other).unwrap();
        let nondot = data
            .append(
                other_id,
                Message::new(
                    Role::User,
                    "Other provider".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        for i in 0..count - 4 {
            data.append(
                id,
                Message::new(
                    Role::User,
                    format!("Earlier local row {i}"),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        }
        let system = data
            .append(
                id,
                Message::new(
                    Role::System,
                    "System line, not a quote".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        let mut assistant = Message::new(
            Role::Assistant,
            "Assistant   β".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        assistant.remote_id = Some("fixture-assistant".into());
        let assistant_id = data.append(id, assistant).unwrap();
        let failed = data
            .append(
                id,
                Message::new(Role::User, "Failed    local".into(), None, Delivery::Failed).unwrap(),
            )
            .unwrap();
        let unknown = data
            .append(
                id,
                Message::new(
                    Role::User,
                    "  Local\n @literal [FINAL]   🧪  ".into(),
                    None,
                    Delivery::Unknown,
                )
                .unwrap(),
            )
            .unwrap();
        store.save(&data).unwrap();
        let baseline = std::fs::read(&path).unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
        let mut cx = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(gpui_kit::init);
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
        let view = slot.borrow_mut().take().unwrap();
        let button = |m| SharedString::from(format!("direct-quote-text-{m}"));
        let capture_pin = |v: &View, cx: &Context<View>, message| {
            let action = v.direct_copy_action(id, cx).unwrap();
            action
                .quote_pin(
                    v.data
                        .messages(id)
                        .iter()
                        .find(|m| m.id == message)
                        .unwrap(),
                    None,
                )
                .unwrap()
        };
        let tail = |w: &mut Window, app: &mut App| {
            w.render_frame(app);
            let jump = ElementId::from((ElementId::from("direct-timeline"), "jump-to-latest"));
            if w.try_find(jump.clone()).is_some_and(|row| row.visible()) {
                w.click(jump, app);
            } else if w
                .try_find("short-direct-jump-latest")
                .is_some_and(|row| row.visible())
            {
                w.click("short-direct-jump-latest", app);
            }
            w.render_frame(app);
        };
        let reach = |w: &mut Window, app: &mut App, message| {
            tail(w, app);
            for _ in 0..16 {
                w.render_frame(app);
                let pane = w.find("messages").bounds();
                if let Some(row) = w.try_find(button(message)) {
                    let c = row.bounds().center();
                    if row.visible()
                        && c.y > pane.origin.y + px(2.)
                        && c.y < pane.origin.y + pane.size.height - px(2.)
                    {
                        return;
                    }
                    let delta = (pane.center().y - c.y).clamp(px(-140.), px(140.));
                    w.scroll("messages", ScrollDelta::Pixels(point(px(0.), delta)), app);
                } else {
                    w.scroll(
                        "messages",
                        ScrollDelta::Pixels(point(px(0.), px(120.))),
                        app,
                    );
                }
            }
            panic!("quote target center not reachable");
        };
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| v.navigate(Selection::Account(id), w, cx))
        })
        .unwrap();
        cx.run_until_parked();
        let old = cx
            .update_window(window, |_, w, app| {
                reach(w, app, unknown);
                assert_eq!(
                    w.find(button(unknown)).label(),
                    Some("Quote text into empty draft")
                );
                assert_ne!(w.find(button(unknown)).disabled(), Some(true));
                assert_eq!(
                    view.read(app).virtual_direct.is_some(),
                    count > virtual_direct::VIRTUAL_THRESHOLD
                );
                view.update(app, |v, cx| capture_pin(v, cx, unknown))
            })
            .unwrap();
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                let original = v.data.clone();
                v.data
                    .conversations
                    .get_mut(&id)
                    .unwrap()
                    .messages
                    .last_mut()
                    .unwrap()
                    .text
                    .push_str(" changed");
                assert!(!v.prepare_direct_quote_text(&old, w, cx));
                v.data = original.clone();
                let source = capture_pin(v, cx, assistant_id);
                v.data
                    .merge_dot_page(
                        id,
                        conclave::dot::tombstone_page_for_desktop_fixture(
                            &account,
                            "fixture-assistant",
                        )
                        .unwrap(),
                    )
                    .unwrap();
                assert!(!v.prepare_direct_quote_text(&source, w, cx));
                v.data = original.clone();
                let mut alias = account.clone();
                alias.id = Id::new_v4();
                alias.name = "Alias".into();
                v.data.add_account(alias).unwrap();
                assert!(!v.prepare_direct_quote_text(&old, w, cx));
                v.data = original.clone();
                v.data
                    .create_owned_room("Changed ownership", vec![id], RoomMode::Manual)
                    .unwrap();
                assert!(!v.prepare_direct_quote_text(&old, w, cx));
                v.data = original.clone();
                let mut json = serde_json::to_value(&v.data).unwrap();
                json["account_lifecycle"] =
                    serde_json::json!([{"account":id,"revision":Id::new_v4(),"state":"active"}]);
                v.data = serde_json::from_value(json).unwrap();
                v.data.validate().unwrap();
                assert!(!v.prepare_direct_quote_text(&old, w, cx));
                v.data = original;
                assert!(
                    v.direct_copy_action(id, cx)
                        .unwrap()
                        .quote_pin(
                            v.data.messages(id).iter().find(|r| r.id == system).unwrap(),
                            None
                        )
                        .is_none()
                );
                v.composer.read(cx).focus_handle(cx).focus(w, cx);
                cx.notify();
            });
            w.render_frame(app);
            // Actual user Change events, including input and clear in this
            // single update. Programmatic set_value/undo emits no equivalent
            // event and can coalesce the observation back to empty.
            w.input("Keep this existing draft", app);
            view.update(app, |v, cx| {
                assert!(!v.prepare_direct_quote_text(&old, w, cx));
                assert_eq!(
                    v.composer.read(cx).value().as_ref(),
                    "Keep this existing draft"
                );
            });
            w.render_frame(app);
            let row = w.find(button(unknown));
            assert_eq!(row.disabled(), Some(true));
            w.press("ctrl-a", app);
            w.press("backspace", app);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            view.update(app, |v, cx| {
                assert!(!v.prepare_direct_quote_text(&old, w, cx));
                let fresh = capture_pin(v, cx, unknown);
                v.composer.update(cx, |i, cx| {
                    i.replace_and_mark_text_in_range(None, "あ", Some(0..1), w, cx);
                    assert!(i.is_composing());
                });
                assert!(!v.prepare_direct_quote_text(&fresh, w, cx));
                assert!(v.composer.read(cx).is_composing());
                v.composer.update(cx, |i, cx| {
                    i.unmark_text(w, cx);
                    i.set_value("", w, cx);
                });
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            let fresh = view.update(app, |v, cx| capture_pin(v, cx, unknown));
            let modal = w.open_dialog(app, |d, _, _| d.title("Synthetic review"));
            view.update(app, |v, cx| {
                assert!(!v.prepare_direct_quote_text(&fresh, w, cx))
            });
            w.close_dialog_by_id(modal, app);
        })
        .unwrap();
        cx.advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            let fresh = view.update(app, |v, cx| capture_pin(v, cx, unknown));
            w.render_frame(app);
            w.click("direct-search-toggle", app);
            w.input("no match whatsoever", app);
            w.render_frame(app);
            w.click("direct-search-filter", app);
            w.render_frame(app);
            assert!(w.try_find(button(unknown)).is_none());
            view.update(app, |v, cx| {
                assert!(!v.prepare_direct_quote_text(&fresh, w, cx))
            });
            w.click("direct-search-toggle", app);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            let stale = view.update(app, |v, cx| capture_pin(v, cx, unknown));
            view.update(app, |v, cx| v.navigate(Selection::Account(other_id), w, cx));
            w.render_frame(app);
            assert!(w.try_find(button(nondot)).is_none());
            view.update(app, |v, cx| {
                v.navigate_inner_with_mode(
                    Selection::Room(group),
                    false,
                    NavigationMode::LocalHistory,
                    w,
                    cx,
                )
            });
            w.render_frame(app);
            assert!(w.try_find(button(private)).is_none());
            view.update(app, |v, cx| v.navigate(Selection::Account(id), w, cx));
            w.render_frame(app);
            view.update(app, |v, cx| {
                assert!(!v.prepare_direct_quote_text(&stale, w, cx))
            });
        })
        .unwrap();
        cx.run_until_parked();
        for (message, expected) in [
            (unknown, "> Local @literal [FINAL] 🧪\n\n"),
            (failed, "> Failed local\n\n"),
            (assistant_id, "> Assistant β\n\n"),
        ] {
            cx.update_window(window, |_, w, app| {
                reach(w, app, message);
                assert_ne!(w.find(button(message)).disabled(), Some(true));
                w.click(button(message), app);
                let v = view.read(app);
                assert_eq!(v.composer.read(app).value().as_ref(), expected);
                assert!(v.composer.read(app).focus_handle(app).is_focused(w));
                assert!(
                    !v.reply_intent_pending()
                        && v.busy.is_empty()
                        && v.dot_live.is_none()
                        && v.dot_watch.is_none()
                        && v.group_watch.is_none()
                );
                assert!(v.credentials.is_empty());
                assert_eq!(std::fs::read(&path).unwrap(), baseline);
                w.render_frame(app);
                assert_eq!(w.find(button(message)).disabled(), Some(true));
                w.press("ctrl-a", app);
                w.press("backspace", app);
            })
            .unwrap();
            cx.run_until_parked();
        }
        assert_eq!(std::fs::read(path).unwrap(), baseline);
    }
    #[::core::prelude::v1::test]
    fn native_direct_code_copy_only_exact_current_visible_block() {
        for retained in [false, true] {
            std::thread::Builder::new()
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise(retained))
                .unwrap()
                .join()
                .unwrap();
        }
    }

    fn exercise(retained: bool) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let a = Account::new(
            "Code fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let b = Account::new(
            "Other fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let (id, other) = (a.id, b.id);
        data.add_account(a).unwrap();
        data.add_account(b).unwrap();
        if retained {
            for i in 0..=virtual_direct::VIRTUAL_THRESHOLD {
                data.append(
                    id,
                    Message::new(
                        Role::User,
                        format!("Earlier local row {i}"),
                        None,
                        Delivery::Accepted,
                    )
                    .unwrap(),
                )
                .unwrap();
            }
        }
        let source = "Not copied.\n\n```txt\nfirst\n```\n\n```rust\nlet text = \"日本語\";\n  // indented\n```";
        let start = source.find("```rust").unwrap();
        let range = start..source.len();
        let expected = "let text = \"日本語\";\n  // indented";
        assert_eq!(
            conclave_markdown::resolve_fenced_code(source, range.clone()).as_deref(),
            Some(expected)
        );
        let message = data
            .append(
                id,
                Message::new(Role::Assistant, source.into(), None, Delivery::Accepted).unwrap(),
            )
            .unwrap();
        store.save(&data).unwrap();
        let baseline = std::fs::read(&path).unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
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
                        size: size(
                            px(if retained { 1024. } else { 1440. }),
                            px(if retained { 768. } else { 900. }),
                        ),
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
        let window = cx.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.navigate(Selection::Account(id), w, cx);
                cx.notify();
            });
        })
        .unwrap();
        cx.run_until_parked();
        if retained {
            // Fresh ordinary Dot chat now starts at the tail. Deliberately
            // scroll away to exercise the actual stock Jump control.
            cx.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                assert!(
                    view.read(cx)
                        .virtual_direct
                        .as_ref()
                        .unwrap()
                        .state()
                        .read(cx)
                        .is_following_tail()
                );
                w.scroll("messages", ScrollDelta::Pixels(point(px(0.), px(560.))), cx);
                w.render_frame(cx);
                let jump = ElementId::from((ElementId::from("direct-timeline"), "jump-to-latest"));
                assert!(w.find(jump.clone()).visible());
                assert!(view.read(cx).virtual_direct.as_ref().is_some());
                w.click(jump, cx);
                w.render_frame(cx);
                assert!(
                    view.read(cx)
                        .virtual_direct
                        .as_ref()
                        .unwrap()
                        .state()
                        .read(cx)
                        .is_following_tail()
                );
            })
            .unwrap();
            cx.run_until_parked();
        }
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            let button = SharedString::from(format!("direct-copy-code-{message}-{start}"));
            for _ in 0..12 {
                if w.try_find(button.clone()).is_some_and(|row| row.visible()) {
                    break;
                }
                w.scroll(
                    "messages",
                    ScrollDelta::Pixels(point(px(0.), px(-200.))),
                    cx,
                );
            }
            assert!(w.find(button.clone()).visible());
            let pin = view.update(cx, |v, cx| {
                v.direct_copy_action(id, cx)
                    .unwrap()
                    .pin(v.data.messages(id).last().unwrap())
                    .unwrap()
            });
            cx.write_to_clipboard(ClipboardItem::new_string("unchanged".into()));
            w.click(button, cx);
            assert_eq!(
                cx.read_from_clipboard().and_then(|c| c.text()).as_deref(),
                Some(expected)
            );
            // A malformed range cannot select a neighboring block.
            view.update(cx, |v, cx| {
                assert!(!v.copy_direct_code(&pin, start + 1..source.len(), w, cx))
            });
            assert_eq!(
                cx.read_from_clipboard().and_then(|c| c.text()).as_deref(),
                Some(expected)
            );
            view.update(cx, |v, cx| {
                v.navigate(Selection::Account(other), w, cx);
                v.navigate(Selection::Account(id), w, cx);
                assert!(!v.copy_direct_code(&pin, range.clone(), w, cx));
                let fresh = v
                    .direct_copy_action(id, cx)
                    .unwrap()
                    .pin(v.data.messages(id).last().unwrap())
                    .unwrap();
                let row = v
                    .data
                    .conversations
                    .get_mut(&id)
                    .unwrap()
                    .messages
                    .last_mut()
                    .unwrap();
                row.text.push_str("\nChanged");
                assert!(!v.copy_direct_code(&fresh, range.clone(), w, cx));
            });
            assert_eq!(
                cx.read_from_clipboard().and_then(|c| c.text()).as_deref(),
                Some(expected)
            );
        })
        .unwrap();
        assert_eq!(std::fs::read(path).unwrap(), baseline);
    }
}
