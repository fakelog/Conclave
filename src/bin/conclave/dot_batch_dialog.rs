//! Explicit, local, reviewed Dot batch creation from one user paste. No
//! multiline secret widget (native Textarea cannot mask), clipboard polling,
//! browser, refresh, credential persistence or provider requests.
use super::*;
use conclave::dot_account_batch::NewDotBatchReview;
use gpui_kit::component::{ActiveTheme as _, WindowExt as _, dialog::DialogId};
use zeroize::Zeroizing;

pub(super) struct DotBatchDialog {
    handle: DialogId,
    origin: account_create::AddOrigin,
    workspace: Entity<InputState>,
    input_id: Id,
    cancel_focus: FocusHandle,
    observed_workspace: SharedString,
    review: Option<NewDotBatchReview>,
    error: Option<String>,
}
impl View {
    fn dot_batch_route_open(&self, cx: &App) -> bool {
        self.app_settings_open
            && self.app_settings_page(cx) == AppSettingsPage::DotAccounts
            && !self.app_settings_has_draft(cx)
            && !self.vault_busy
            && !self.adding
            && !self.room_creating
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
            && self.rename_dialog.is_none()
            && self.clear_account_dialog.is_none()
            && self.install_account_dialog.is_none()
            && self.group_final_dialog.is_none()
            && self.metadata_dialog.is_none()
            && self.room_caps_dialog.is_none()
            && self.room_rename_dialog.is_none()
            && self.saved_document.is_none()
            && self.memory_migration_dialog.is_none()
    }
    fn dot_batch_matches(&self, handle: DialogId) -> bool {
        self.dot_batch_dialog
            .as_ref()
            .is_some_and(|d| d.handle == handle)
    }
    fn dot_batch_scope_current(&self, handle: DialogId, cx: &App) -> bool {
        self.dot_batch_route_open(cx)
            && self
                .dot_batch_dialog
                .as_ref()
                .is_some_and(|d| d.handle == handle && d.origin == self.current_add_origin(cx))
    }
    fn dot_batch_review_current(&self, handle: DialogId, review: Id, cx: &App) -> bool {
        self.dot_batch_scope_current(handle, cx)
            && self.dot_batch_dialog.as_ref().is_some_and(|d| {
                d.review.as_ref().is_some_and(|r| r.id() == review)
                    && d.workspace.read(cx).value() == d.observed_workspace
            })
    }
    pub(super) fn close_dot_batch_dialog(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = self.dot_batch_dialog.take() {
            w.close_dialog_by_id(d.handle, cx);
            cx.notify();
        }
    }
    pub(super) fn open_dot_batch_dialog(
        &mut self,
        pin: &app_settings::SettingsScopePin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dot_batch_dialog.is_some()
            || !self.dot_batch_route_open(cx)
            || &self.app_settings_scope_pin(cx) != pin
        {
            return;
        }
        let origin = self.current_add_origin(cx);
        let workspace = cx.new(|cx| InputState::new(w, cx).placeholder("Default / not selected"));
        cx.observe(&workspace, |v, observed, cx| {
            if let Some(d) = v
                .dot_batch_dialog
                .as_mut()
                .filter(|d| d.workspace.entity_id() == observed.entity_id())
            {
                let value = observed.read(cx).value();
                if value != d.observed_workspace {
                    d.observed_workspace = value;
                    d.input_id = Id::new_v4();
                    d.review = None;
                    d.error = None;
                    cx.notify();
                }
            }
        })
        .detach();

        let weak = cx.weak_entity();
        let handle_cell = std::rc::Rc::new(std::cell::Cell::new(None));
        let close_id = handle_cell.clone();
        let handle = w.open_dialog(cx, move |dialog, window, app| {
            let Some(handle) = close_id.get() else {
                return dialog;
            };
            let body = weak.upgrade().map(|entity| {
                entity
                    .read(app)
                    .dot_batch_body(handle, window.viewport_size().height * 0.52, app)
            });
            let footer = weak.upgrade().map(|entity| {
                entity.update(app, |v, cx| {
                    let Some(d) = v.dot_batch_dialog.as_ref().filter(|d| d.handle == handle) else {
                        return div().into_any_element();
                    };
                    let current = v.dot_batch_scope_current(handle, cx);
                    let draft = d.input_id;
                    let workspace = d.workspace.read(cx).value();
                    h_flex()
                        .gap_2()
                        .flex_wrap()
                        .child(
                            Button::new("dot-batch-cancel")
                                .label("Cancel")
                                .track_focus(&d.cancel_focus)
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    if v.dot_batch_matches(handle) {
                                        v.close_dot_batch_dialog(w, cx);
                                    }
                                })),
                        )
                        .map(|row| {
                            if let Some(review) = d.review.as_ref() {
                                let id = review.id();
                                row.child(
                                    Button::new("dot-batch-back")
                                        .label("Discard review")
                                        .on_click(cx.listener(move |v, _, w, cx| {
                                            v.discard_dot_batch(handle, id, w, cx)
                                        })),
                                )
                                .child(
                                    Button::new("dot-batch-confirm")
                                        .primary()
                                        .label(format!(
                                            "Create {} accounts",
                                            review.accounts().len()
                                        ))
                                        .disabled(!v.dot_batch_review_current(handle, id, cx))
                                        .on_click(cx.listener(move |v, _, w, cx| {
                                            v.confirm_dot_batch(handle, id, w, cx)
                                        })),
                                )
                            } else {
                                row.child(
                                    Button::new("dot-batch-paste")
                                        .primary()
                                        .label("Paste batch for review")
                                        .disabled(!current)
                                        .on_click(cx.listener(move |v, _, w, cx| {
                                            v.paste_dot_batch(handle, draft, &workspace, w, cx)
                                        })),
                                )
                            }
                        })
                        .into_any_element()
                })
            });
            let on_close = weak.clone();
            dialog
                .title("Import multiple Dot accounts")
                .width(window.rem_size() * 35.)
                .overlay_closable(false)
                .child(body.unwrap_or_else(|| div().into_any_element()))
                .footer(footer.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, _, app| {
                    let _ = on_close.update(app, |v, cx| {
                        if v.dot_batch_matches(handle) {
                            v.dot_batch_dialog = None;
                            cx.notify();
                        }
                    });
                })
        });
        handle_cell.set(Some(handle));
        self.dot_batch_dialog = Some(DotBatchDialog {
            handle,
            origin,
            workspace,
            input_id: Id::new_v4(),
            cancel_focus: cx.focus_handle().tab_stop(true),
            observed_workspace: SharedString::default(),
            review: None,
            error: None,
        });
        cx.notify();
    }

    fn dot_batch_body(&self, handle: DialogId, height: Pixels, cx: &App) -> AnyElement {
        let Some(d) = self
            .dot_batch_dialog
            .as_ref()
            .filter(|d| d.handle == handle)
        else {
            return div().into_any_element();
        };
        let muted = cx.theme().muted_foreground;
        let mut body = v_flex()
            .id("dot-batch-body")
            .gap_3()
            .min_h_0()
            .min_w_0()
            .max_h(height)
            .overflow_y_scroll()
            .test_support();
        if !self.dot_batch_scope_current(handle, cx) {
            return body
                .child("Settings changed. Close the dialog and reopen it.")
                .into_any_element();
        }
        body = body.child(div().text_sm().child("Creates new local, unbound Dot accounts only. Access tokens remain session-only. No remote authentication or refresh is performed."));
        if let Some(review) = d.review.as_ref() {
            body = body
                .child(div().font_weight(FontWeight::SEMIBOLD).child(format!("Review {} new accounts", review.accounts().len())))
                .child(div().text_sm().text_color(muted).child(format!(
                    "Workspace for every account: {} · Fixed Dot endpoint · Direct network route",
                    review.accounts()[0].account().dot_account_id.as_deref().unwrap_or("Default / not selected")
                )))
                .child(div().text_xs().text_color(muted).child("Every row will be created together or none will be installed. Different tokens do not prove different remote identities."))
                .children(review.accounts().iter().map(|row| {
                    let account = row.account();
                    v_flex().id(SharedString::from(format!("dot-batch-row-{}",account.id)))
                        .gap_1().p_2().border_1().border_color(cx.theme().border).rounded_md()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(account.name.clone()))
                        .child(div().text_xs().text_color(muted).child(account.id.to_string()))
                        .child(div().text_xs().text_color(muted).child(row.kind().label()))
                        .test_support()
                }));
        } else {
            body = body
                .child(v_flex().gap_1().child(div().text_sm().child("Shared ChatGPT workspace ID (optional)"))
                    .child(Input::new(&d.workspace).id("dot-batch-workspace")
                        .accessibility_id("conclave.dot-batch.workspace")
                        .aria_label("Shared ChatGPT workspace ID (optional)")))
                .child(div().text_sm().text_color(muted).child("Enter the exact workspace for all entries, or leave it unset. Minimal JSON records must match it."))
                .child(div().text_sm().child("Copy 2–16 access-token lines (one per account) or a JSON array of access-token strings / minimal access-token objects. Then choose Paste batch for review."))
                .child(div().text_xs().text_color(muted).child("Only clipboard text is read on that click; it is not displayed, stored on disk, copied back, or sent. Refresh tokens, other JSON shapes and duplicate session tokens are rejected."));
        }
        if let Some(error) = &d.error {
            body = body.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(error.clone()),
            );
        }
        body.into_any_element()
    }

    fn paste_dot_batch(
        &mut self,
        handle: DialogId,
        input_id: Id,
        workspace: &SharedString,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.dot_batch_scope_current(handle, cx)
            || !self.dot_batch_dialog.as_ref().is_some_and(|d| {
                d.input_id == input_id
                    && d.review.is_none()
                    && d.workspace.read(cx).value() == *workspace
                    && d.observed_workspace == *workspace
            })
        {
            return;
        }
        // Do not use ClipboardItem::text(): GPUI concatenates entries and
        // can synthesize text from ExternalPaths. Exactly one plain String.
        let result = cx
            .read_from_clipboard()
            .and_then(plain_clipboard_text)
            .ok_or_else(|| "Copy one plain-text batch, then paste for review.".to_owned())
            .and_then(|raw| {
                NewDotBatchReview::prepare(raw.as_bytes(), workspace, &self.data, &self.credentials)
                    .map_err(|error| error.to_string())
            });
        let d = self.dot_batch_dialog.as_mut().unwrap();
        d.input_id = Id::new_v4(); // invalidate retained Paste action, incl. failures
        match result {
            Ok(review) => {
                d.review = Some(review);
                d.error = None;
                d.cancel_focus.focus(w, cx);
            }
            Err(error) => {
                d.review = None;
                d.error = Some(error);
            }
        }
        cx.notify();
    }
    fn discard_dot_batch(
        &mut self,
        handle: DialogId,
        id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(d) = self
            .dot_batch_dialog
            .as_mut()
            .filter(|d| d.handle == handle && d.review.as_ref().is_some_and(|r| r.id() == id))
        {
            d.review = None;
            d.input_id = Id::new_v4();
            d.error = None;
            d.workspace.read(cx).focus_handle(cx).focus(w, cx);
            cx.notify();
        }
    }
    fn confirm_dot_batch(
        &mut self,
        handle: DialogId,
        id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.dot_batch_review_current(handle, id, cx) {
            // An obsolete callback may never discard a newer review.
            self.discard_dot_batch(handle, id, w, cx);
            return;
        }
        let Some(review) = self.dot_batch_dialog.as_mut().and_then(|d| d.review.take()) else {
            return;
        };
        match review.commit(&self.store, &mut self.data, &mut self.credentials, true) {
            Ok(ids) => {
                self.close_dot_batch_dialog(w, cx);
                self.status = format!(
                    "Created {} local Dot accounts with session-only credentials. Remote authentication not checked.",
                    ids.len()
                );
            }
            Err(error) => {
                if let Some(d) = self.dot_batch_dialog.as_mut() {
                    d.input_id = Id::new_v4();
                    d.error = Some(format!(
                        "Batch not confirmed: {error}. No credentials installed; verify local metadata before retrying."
                    ));
                }
            }
        }
        cx.notify();
    }
}

fn plain_clipboard_text(item: ClipboardItem) -> Option<Zeroizing<String>> {
    let mut result = None;
    let mut count = 0;
    for entry in item.into_entries() {
        count += 1;
        if let ClipboardEntry::String(text) = entry {
            let raw = Zeroizing::new(text.text);
            let metadata = text.metadata.map(Zeroizing::new);
            if count == 1 && metadata.is_none() {
                result = Some(raw);
            }
        }
    }
    if count == 1 { result } else { None }
}
