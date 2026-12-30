//! Local public group web links. Separate from direct/retained history and
//! external URI review; no browser, transport, file, queue or relay action.
use super::*;
use conclave::{
    artifact_gallery::GroupReplyPin,
    group_web_links::{GroupWebLinkPin, GroupWebLinks},
    markdown_source::WebLink,
};
use gpui_kit::component::{WindowExt as _, dialog::DialogId};

#[derive(Clone, Copy)]
struct GroupLinkViewScope {
    group: Id,
    navigation: Id,
    settings: Id,
    viewport: Id,
    scroll_intent: Id,
}
impl GroupLinkViewScope {
    fn capture(view: &View, group: Id) -> Self {
        Self {
            group,
            navigation: view.profile_switch_route_generation,
            settings: view.app_settings_scope_generation,
            viewport: view.group_viewport_owner_generation,
            scroll_intent: view.group_scroll_intent,
        }
    }
    fn current(self, view: &View) -> bool {
        view.group_reply_route_ok(self.group)
            && view.workbench_page == WorkbenchPage::Chat
            && !view.vault_busy
            && self.navigation == view.profile_switch_route_generation
            && self.settings == view.app_settings_scope_generation
            && self.viewport == view.group_viewport_owner_generation
            && self.scroll_intent == view.group_scroll_intent
    }
}
#[derive(Clone)]
struct GroupLinksOpenPin {
    source: GroupWebLinkPin,
    scope: GroupLinkViewScope,
    open_generation: Id,
}
#[derive(Clone)]
struct GroupLinksCopyPin {
    handle: DialogId,
    dialog: Id,
    slot: usize,
    candidate: WebLink,
}
pub(super) struct GroupLinksDialog {
    handle: DialogId,
    id: Id,
    focus: FocusHandle,
    scope: GroupLinkViewScope,
    review: GroupWebLinks,
}

impl View {
    pub(super) fn group_web_link_button(
        &self,
        pin: &GroupReplyPin,
        row: &Message,
        actions: &group_transcript_rows::GroupRowActions,
    ) -> Option<Button> {
        let source = GroupWebLinkPin::painted(&self.data, &self.credentials, pin, row)?;
        let scope = GroupLinkViewScope::capture(self, source.group());
        let opening = GroupLinksOpenPin {
            source,
            scope,
            open_generation: self.group_links_open_generation,
        };
        Some(
            Button::new(SharedString::from(format!("group-links-{}", pin.message())))
                .small()
                .ghost()
                .compact()
                .label("Links")
                .accessibility_label("Copy web links from this public group contribution")
                .tooltip("Review plain web links from this exact public contribution")
                .disabled(!scope.current(self) || self.group_links_dialog.is_some())
                .on_click(actions.listener(move |v, _, w, cx| {
                    v.open_group_links(&opening, w, cx);
                })),
        )
    }

    fn open_group_links(
        &mut self,
        opening: &GroupLinksOpenPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.group_links_dialog.is_some()
            || opening.scope.group != opening.source.group()
            || !opening.scope.current(self)
            || opening.open_generation != self.group_links_open_generation
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || w.has_active_prompt()
            || !self.group_public_row_in_viewport(opening.source.group(), opening.source.message())
        {
            return false;
        }
        let Some(review) = opening.source.open(&self.data, &self.credentials) else {
            return false;
        };
        let scope = opening.scope;
        let id = Id::new_v4();
        let weak = cx.weak_entity();
        let cell = std::rc::Rc::new(std::cell::Cell::new(None));
        let dialog_id = cell.clone();
        let handle = w.open_dialog(cx, move |dialog, window, app| {
            let Some(handle) = dialog_id.get() else {
                return dialog;
            };
            let height = (window.viewport_size().height - window.rem_size() * 14.).max(px(120.));
            let body = weak.upgrade().map(|entity| {
                entity.update(app, |v, cx| {
                    if !v.group_links_current(handle, id) {
                        return div().into_any_element();
                    }
                    v.group_links_body(handle, id, height, cx)
                })
            });
            let close = weak.clone();
            dialog
                .title("Public group links")
                .width((window.viewport_size().width - window.rem_size() * 4.).max(px(280.)))
                .max_w(window.rem_size() * 40.)
                .overlay_closable(false)
                .child(body.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, _, app| {
                    let _ = close.update(app, |v, cx| {
                        if v.group_links_dialog
                            .as_ref()
                            .is_some_and(|d| d.handle == handle && d.id == id)
                        {
                            v.group_links_dialog = None;
                            v.group_links_open_generation = Id::new_v4();
                            cx.notify();
                        }
                    });
                })
        });
        cell.set(Some(handle));
        // Stock Dialog owns synchronous initial focus; no deferred
        // application focus request that could steal from a newer overlay.
        let Some(focus) = w.focused(cx) else {
            w.close_dialog_by_id(handle, cx);
            return false;
        };
        self.group_links_open_generation = Id::new_v4();
        self.group_links_dialog = Some(GroupLinksDialog {
            handle,
            id,
            focus,
            scope,
            review,
        });
        cx.notify();
        true
    }

    fn group_links_current(&self, handle: DialogId, id: Id) -> bool {
        self.group_links_dialog.as_ref().is_some_and(|d| {
            d.handle == handle
                && d.id == id
                && d.scope.current(self)
                && d.scope.group == d.review.group()
                && d.review.current(&self.data, &self.credentials)
        })
    }

    pub(super) fn close_group_links(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(dialog) = self.group_links_dialog.take() {
            self.group_links_open_generation = Id::new_v4();
            w.close_dialog_by_id(dialog.handle, cx);
            cx.notify();
        }
    }
    pub(super) fn invalidate_group_links(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.group_links_dialog.as_ref().is_some_and(|d| {
            !self.group_links_current(d.handle, d.id)
                || !w.has_active_dialog(cx)
                || w.has_active_sheet(cx)
                || w.has_active_prompt()
        }) {
            self.close_group_links(w, cx);
        }
    }

    fn copy_group_web_link(
        &mut self,
        pin: &GroupLinksCopyPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(dialog) = self.group_links_dialog.as_ref().filter(|d| {
            d.handle == pin.handle
                && d.id == pin.dialog
                && d.scope.current(self)
                && d.scope.group == d.review.group()
                && w.has_active_dialog(cx)
                && !w.has_active_sheet(cx)
                && !w.has_active_prompt()
                && d.focus.contains_focused(w, cx)
        }) else {
            return false;
        };
        let Some(literal) = dialog
            .review
            .resolve(&self.data, &self.credentials, pin.slot, &pin.candidate)
            .map(str::to_owned)
        else {
            return false;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(literal));
        self.status = "Public group web link copied locally; not opened.".into();
        cx.notify();
        true
    }

    fn group_links_body(
        &self,
        handle: DialogId,
        id: Id,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(dialog) = self.group_links_dialog.as_ref() else {
            return div().into_any_element();
        };
        let mut list = v_flex()
            .id("group-links-dialog-body")
            .min_w_0().gap_2()
            .child(div().text_xs().text_color(cx.theme().muted_foreground)
                .child("Up to 16 plain web links from this public contribution. Copy the literal URL; nothing is opened or fetched."));
        if dialog.review.candidates().is_empty() {
            list = list.child(
                div()
                    .text_sm()
                    .child("No eligible plain web links in this contribution."),
            );
        }
        for (slot, candidate) in dialog.review.candidates().iter().enumerate() {
            let pin = GroupLinksCopyPin {
                handle,
                dialog: id,
                slot,
                candidate: candidate.clone(),
            };
            let url = candidate.destination().to_owned();
            list = list.child(
                h_flex()
                    .min_w_0()
                    .gap_2()
                    .items_start()
                    .flex_shrink_0()
                    .child(
                        div()
                            .id(SharedString::from(format!("group-link-{slot}")))
                            .flex_1()
                            .min_w_0()
                            .overflow_x_scroll()
                            .font_family("monospace")
                            .text_sm()
                            .whitespace_nowrap()
                            .child(url.clone().test_text(url))
                            .test_support(),
                    )
                    .child(
                        Button::new(SharedString::from(format!("group-link-copy-{slot}")))
                            .small()
                            .ghost()
                            .compact()
                            .icon(gpui_kit::assets::IconName::Copy)
                            .label("Copy")
                            .accessibility_label(format!("Copy public group web link {}", slot + 1))
                            .tooltip("Copy only this literal web link; not opened")
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.copy_group_web_link(&pin, w, cx);
                            })),
                    ),
            );
        }
        v_flex()
            .gap_2()
            .max_h(height)
            .min_w_0()
            .child(
                div()
                    .id("group-links-dialog-scroll")
                    .min_h_0()
                    .min_w_0()
                    .overflow_y_scroll()
                    .child(list.test_support()),
            )
            .child(
                h_flex().justify_end().flex_shrink_0().child(
                    Button::new("group-links-close")
                        .small()
                        .label("Close")
                        .on_click(cx.listener(move |v, _, w, cx| {
                            if v.group_links_dialog.as_ref().is_some_and(|d| {
                                d.handle == handle && d.id == id && d.focus.contains_focused(w, cx)
                            }) && !w.has_active_sheet(cx)
                                && !w.has_active_prompt()
                            {
                                v.close_group_links(w, cx);
                            }
                        })),
                ),
            )
            .into_any_element()
    }
}
