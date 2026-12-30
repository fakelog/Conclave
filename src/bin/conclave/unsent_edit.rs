//! Local text edit of one never-dispatched queue item. No composer or transport.
use super::*;
use conclave::dot_unsent::{MAX_TEXT_BYTES, UnsentEditReview, UnsentItem};
use gpui_kit::component::dialog::DialogId;

#[derive(Clone)]
struct EditPin {
    target: Account,
    row: Id,
    revision: Id,
    opening: Id,
    navigation: Id,
    settings: Id,
    management: Id,
    pane: DotPane,
    page: WorkbenchPage,
}
pub(crate) struct UnsentEditDialog {
    id: Id,
    handle: DialogId,
    focus: FocusHandle,
    pin: EditPin,
    input: Entity<TextareaState>,
    review: Option<UnsentEditReview>,
    error: Option<String>,
}
fn valid_text(raw: &str) -> bool {
    !raw.trim().is_empty() && !raw.contains('\0') && raw.len() <= MAX_TEXT_BYTES
}
impl View {
    fn unsent_edit_pin(&self, item: &UnsentItem) -> Option<EditPin> {
        let pin = EditPin {
            target: item.target().clone(),
            row: item.id(),
            revision: item.revision(),
            opening: self.unsent_edit_generation,
            navigation: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
            management: self.account_fact_scope_generation,
            pane: self.dot_pane,
            page: self.workbench_page,
        };
        (!item.route_invalidated() && self.unsent_edit_scope_current(&pin)).then_some(pin)
    }
    fn unsent_edit_scope_current(&self, pin: &EditPin) -> bool {
        if !self.unsent_ui.open
            || self.vault_busy
            || self.unsent_account(pin.target.id) != Some(&pin.target)
            || self.saved_document.is_some()
            || self.workbench_page != WorkbenchPage::Chat
            || self.workbench_page != pin.page
            || self.dot_pane != pin.pane
            || self.profile_switch_route_generation != pin.navigation
            || self.app_settings_scope_generation != pin.settings
            || self.account_fact_scope_generation != pin.management
        {
            return false;
        }
        let mut rows = self
            .data
            .dot_unsent
            .items()
            .iter()
            .filter(|row| row.id() == pin.row);
        rows.next().is_some_and(|row| {
            row.target() == &pin.target
                && row.revision() == pin.revision
                && !row.route_invalidated()
        }) && rows.next().is_none()
    }
    pub(super) fn unsent_edit_button(
        &self,
        item: &UnsentItem,
        cx: &mut Context<Self>,
    ) -> Option<Button> {
        let pin = self.unsent_edit_pin(item)?;
        Some(
            Button::new(SharedString::from(format!("unsent-edit-{}", pin.row)))
                .small()
                .ghost()
                .label("Edit…")
                .accessibility_label("Edit local unsent text")
                .tooltip("Edit only this local queued text; nothing is sent")
                .disabled(self.unsent_edit_dialog.is_some())
                .on_click(cx.listener(move |v, _, w, cx| {
                    v.open_unsent_edit(&pin, w, cx);
                })),
        )
    }
    fn open_unsent_edit(&mut self, pin: &EditPin, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.unsent_edit_dialog.is_some()
            || pin.opening != self.unsent_edit_generation
            || !self.unsent_edit_scope_current(pin)
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || w.has_active_prompt()
        {
            return false;
        }
        let review = match self
            .store
            .prepare_dot_unsent_edit(&self.data, pin.target.id, pin.row)
        {
            Ok(r) if r.item().revision() == pin.revision => r,
            _ => {
                self.status = "Local edit expired. Select the current unsent item again.".into();
                cx.notify();
                return false;
            }
        };
        let id = Id::new_v4();
        let input =
            cx.new(|cx| TextareaState::new(w, cx).default_value(review.item().text().to_owned()));
        if input.read(cx).value().as_ref() != review.item().text() {
            self.status =
                "The editor cannot represent this exact queued text. Nothing changed.".into();
            cx.notify();
            return false;
        }
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        let weak = cx.weak_entity();
        let previous = w.focused(cx);
        let handle = w.open_dialog(cx, move |dialog, window, app| {
            let body = weak.upgrade().map(|entity| {
                entity.update(app, |v, cx| {
                    if !v.unsent_edit_dialog_id(id) {
                        return div().into_any_element();
                    }
                    v.unsent_edit_body(id, cx).into_any_element()
                })
            });
            let close = weak.clone();
            let escape = weak.clone();
            dialog
                .title("Edit unsent text")
                .width((window.viewport_size().width - px(48.)).clamp(px(280.), px(560.)))
                .overlay_closable(false)
                // Generic Dialog confirmation is never a Save or Send.
                .on_ok(|_, _, _| false)
                .on_cancel(move |_, w, app| {
                    if w.has_active_sheet(app) || w.has_active_prompt() {
                        return false;
                    }
                    escape.upgrade().is_some_and(|entity| {
                        let v = entity.read(app);
                        v.unsent_edit_dialog.as_ref().is_some_and(|d| {
                            d.id == id
                                && d.focus.contains_focused(w, app)
                                && !d.input.read(app).is_composing()
                        })
                    })
                })
                .child(body.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, _, app| {
                    let _ = close.update(app, |v, cx| {
                        if v.unsent_edit_dialog_id(id) {
                            v.unsent_edit_dialog = None;
                            v.unsent_edit_generation = Id::new_v4();
                            cx.notify();
                        }
                    });
                })
        });
        let Some(focus) = w.focused(cx).filter(|f| previous.as_ref() != Some(f)) else {
            w.close_dialog_by_id(handle, cx);
            return false;
        };
        self.unsent_ui.review = None;
        self.unsent_ui.cancel = None;
        self.unsent_edit_generation = Id::new_v4();
        self.unsent_edit_dialog = Some(UnsentEditDialog {
            id,
            handle,
            focus,
            pin: pin.clone(),
            input: input.clone(),
            review: Some(review),
            error: None,
        });
        let weak = cx.weak_entity();
        w.defer(cx, move |w, app| {
            if w.has_active_sheet(app) || w.has_active_prompt() {
                return;
            }
            if weak.upgrade().is_some_and(|entity| {
                entity
                    .read(app)
                    .unsent_edit_dialog
                    .as_ref()
                    .is_some_and(|d| d.id == id && d.focus.contains_focused(w, app))
            }) {
                input.read(app).focus_handle(app).focus(w, app);
            }
        });
        cx.notify();
        true
    }
    fn unsent_edit_dialog_id(&self, id: Id) -> bool {
        self.unsent_edit_dialog.as_ref().is_some_and(|d| d.id == id)
    }
    fn unsent_edit_dialog_current(&self, d: &UnsentEditDialog) -> bool {
        self.unsent_edit_scope_current(&d.pin)
            && d.review
                .as_ref()
                .is_none_or(|r| r.matches_current(&self.data))
    }
    fn unsent_edit_owned(&self, id: Id, w: &mut Window, cx: &mut App) -> bool {
        w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
            && !w.has_active_prompt()
            && self
                .unsent_edit_dialog
                .as_ref()
                .is_some_and(|d| d.id == id && d.focus.contains_focused(w, cx))
    }
    fn unsent_edit_body(&self, id: Id, cx: &mut Context<Self>) -> impl IntoElement {
        let d = self
            .unsent_edit_dialog
            .as_ref()
            .expect("owned unsent editor");
        let raw = d.input.read(cx).value();
        let valid = self.unsent_edit_dialog_current(d)
            && d.review.is_some()
            && valid_text(raw.as_ref())
            && !d.input.read(cx).is_composing();
        let bytes = raw.len();
        v_flex()
            .id("unsent-edit-dialog")
            .gap_3()
            .w_full()
            .min_w_0()
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("Only this unsent queue item changes. Saving does not send anything."),
            )
            .child(
                div()
                    .id("unsent-edit-input")
                    .w_full()
                    .min_w_0()
                    .capture_action(cx.listener(
                        move |v, _: &gpui_kit::component::input::Escape, w, cx| {
                            if v.unsent_edit_owned(id, w, cx)
                                && let Some(input) =
                                    v.unsent_edit_dialog.as_ref().map(|d| d.input.clone())
                                && input.read(cx).focus_handle(cx).is_focused(w)
                                && input.read(cx).is_composing()
                            {
                                input.update(cx, |i, cx| i.unmark_text(w, cx));
                                cx.stop_propagation();
                            }
                        },
                    ))
                    .child(
                        Textarea::new(&d.input)
                            .h(rems(10.))
                            .aria_label("Edit unsent text"),
                    )
                    .test_support(),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(if bytes > MAX_TEXT_BYTES {
                        cx.theme().danger
                    } else {
                        cx.theme().muted_foreground
                    })
                    .child(format!("{bytes} / {MAX_TEXT_BYTES} bytes")),
            )
            .when_some(d.error.as_ref(), |p, error| {
                p.child(
                    div()
                        .id("unsent-edit-error")
                        .text_sm()
                        .text_color(cx.theme().danger)
                        .child(error.clone().test_text(error.clone()))
                        .test_support(),
                )
            })
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .justify_end()
                    .child(
                        Button::new("unsent-edit-cancel")
                            .outline()
                            .label("Cancel")
                            .on_click(cx.listener(move |v, _, w, cx| {
                                if v.unsent_edit_owned(id, w, cx) {
                                    v.close_unsent_edit(w, cx);
                                }
                            })),
                    )
                    .child(
                        Button::new("unsent-edit-save")
                            .primary()
                            .label("Save edit")
                            .disabled(!valid)
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.confirm_unsent_edit(id, &raw, w, cx);
                            })),
                    ),
            )
            .test_support()
    }
    fn confirm_unsent_edit(
        &mut self,
        id: Id,
        painted: &SharedString,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.unsent_edit_owned(id, w, cx) {
            return false;
        }
        let Some(d) = self.unsent_edit_dialog.as_ref().filter(|d| {
            self.unsent_edit_dialog_current(d)
                && d.review.is_some()
                && d.input.read(cx).value() == *painted
                && !d.input.read(cx).is_composing()
                && valid_text(painted.as_ref())
        }) else {
            return false;
        };
        let input = d.input.read(cx).value().to_string();
        let Some(review) = self
            .unsent_edit_dialog
            .as_mut()
            .and_then(|d| d.review.take())
        else {
            return false;
        };
        match self
            .store
            .confirm_dot_unsent_edit(&mut self.data, review, input)
        {
            Ok(()) => {
                self.unsent_ui.review = None;
                self.unsent_ui.cancel = None;
                self.status = "Unsent edit saved locally • nothing sent".into();
                self.close_unsent_edit(w, cx);
                true
            }
            Err(e) => {
                if let Some(d) = self.unsent_edit_dialog.as_mut() {
                    d.error = Some(format!(
                        "Not saved: {e}. Copy your edit if needed, then close and reopen."
                    ));
                }
                cx.notify();
                false
            }
        }
    }
    pub(crate) fn close_unsent_edit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.unsent_edit_generation = Id::new_v4();
        if let Some(d) = self.unsent_edit_dialog.take() {
            w.close_dialog_by_id(d.handle, cx);
            cx.notify();
        }
    }
    pub(crate) fn invalidate_unsent_edit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.unsent_edit_dialog.as_ref().is_some_and(|d| {
            !self.unsent_edit_dialog_current(d)
                || !w.has_active_dialog(cx)
                || w.has_active_sheet(cx)
                || w.has_active_prompt()
                || (w.focused(cx).is_some() && !d.focus.contains_focused(w, cx))
        }) {
            self.close_unsent_edit(w, cx);
        }
    }
}
