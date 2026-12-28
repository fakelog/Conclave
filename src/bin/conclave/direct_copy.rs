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
#[derive(Clone)]
pub(super) struct CopyRowAction {
    owner: WeakEntity<View>,
    scope: Arc<Scope>,
    expanded: Rc<BTreeMap<Id, DirectCopyPin>>,
    attachment_generation: Option<Id>,
    attachment_navigation: Id,
    attachment_enabled: bool,
    attachment_preview_enabled: bool,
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
            // The native MessageScroller deliberately starts at the oldest
            // row. Twelve wheel ticks cannot reach the tail in 258 rows.
            // Exercise the actual stock jump control, not a state shortcut.
            cx.update_window(window, |_, w, cx| {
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
