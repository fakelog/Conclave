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
    scope: Rc<Scope>,
    message: Id,
    revision: [u8; 32],
}
#[derive(Clone)]
pub(super) struct CopyRowAction {
    owner: WeakEntity<View>,
    scope: Rc<Scope>,
    expanded: Rc<BTreeMap<Id, DirectCopyPin>>,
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
    fn resolve<'a>(&self, state: &'a Snapshot) -> Option<&'a Message> {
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
        Some(CopyRowAction {
            owner: cx.weak_entity(),
            scope: Rc::new(Scope {
                account: self.direct_copy_route(id)?.clone(),
                scroll_generation: self.direct_scroll_generation,
                settings_generation: self.app_settings_scope_generation,
            }),
            expanded: Rc::new(self.direct_article_expanded.clone()),
        })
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
