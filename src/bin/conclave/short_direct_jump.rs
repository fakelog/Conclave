//! Explicit scroll-only action for the ordinary (nonvirtual) direct history.
//! Large history continues to use GPUI Kit's builtin MessageScroller action.
use super::*;
use gpui_kit::component::WindowExt as _;
use std::rc::Rc;

#[derive(Clone)]
pub(super) struct JumpPin {
    account: Account,
    generation: Id,
    settings_generation: Id,
    rows: Vec<Id>,
}

// BotArk MessageList.tsx uses this threshold for the away-from-tail affordance.
// GPUI's offset is negative as the viewport scrolls toward its positive max.
fn away_from_tail(scroll: &ScrollHandle) -> bool {
    scroll.max_offset().y + scroll.offset().y >= px(120.)
}

impl View {
    pub(super) fn reset_direct_scroll(&mut self) {
        self.direct_search_scroll = ScrollHandle::new();
        self.direct_scroll_generation = Id::new_v4();
        self.direct_eager_map = None;
        self.direct_settings_scroll = None;
    }

    fn short_jump_account(&self, id: Id) -> Option<&Account> {
        if self.app_settings_open
            || self.room_creating
            || self.group_management
            || self.virtual_direct.is_some()
        {
            return None;
        }
        let account = self.direct_search_account().filter(|a| a.id == id)?;
        if account.provider == Provider::Dot && self.dot_pane == DotPane::Native {
            return None;
        }
        if self
            .direct_search
            .as_ref()
            .is_some_and(|search| search.account == *account && search.filter)
        {
            return None;
        }
        Some(account)
    }

    pub(super) fn short_direct_jump_pin(&self, id: Id, messages: &[Message]) -> Option<JumpPin> {
        if messages.is_empty() || messages.len() > virtual_direct::VIRTUAL_THRESHOLD {
            return None;
        }
        Some(JumpPin {
            account: self.short_jump_account(id)?.clone(),
            generation: self.direct_scroll_generation,
            settings_generation: self.app_settings_scope_generation,
            rows: messages.iter().map(|m| m.id).collect(),
        })
    }

    fn short_jump_current(&self, pin: &JumpPin) -> bool {
        self.short_jump_account(pin.account.id) == Some(&pin.account)
            && self.direct_scroll_generation == pin.generation
            && self.app_settings_scope_generation == pin.settings_generation
            && !pin.rows.is_empty()
            && pin.rows.len() <= virtual_direct::VIRTUAL_THRESHOLD
            // Current transcript can change between paint and activation;
            // exact visible row IDs/order must still match the presented list.
            && self.data.messages(pin.account.id).iter().map(|m|m.id).eq(pin.rows.iter().copied())
    }

    pub(super) fn apply_short_direct_jump(
        &mut self,
        pin: &JumpPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.short_jump_current(pin)
            || !away_from_tail(&self.direct_search_scroll)
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
        {
            return false;
        }
        self.direct_search_scroll.scroll_to_bottom();
        // This button disappears at the tail; return focus to the existing
        // conversational input rather than leave it on a removed control.
        if self.direct_search.is_some() {
            self.direct_search_query
                .read(cx)
                .focus_handle(cx)
                .focus(w, cx);
        } else {
            self.composer.read(cx).focus_handle(cx).focus(w, cx);
        }
        cx.notify();
        true
    }

    pub(super) fn short_direct_jump_view(
        &self,
        id: Id,
        messages: &[Message],
        list: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Empty / Matches only: leave ordinary list exactly as it was.
        let Some(pin) = self.short_direct_jump_pin(id, messages) else {
            return list;
        };
        let pin = Rc::new(pin);
        let away = away_from_tail(&self.direct_search_scroll);
        let scroll = self.direct_search_scroll.clone();
        let weak = cx.weak_entity();
        let measurement_pin = pin.clone();
        v_flex()
            .relative()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(list)
            // max_offset is resolved in the list's prepaint, not on its first
            // render. Correct the affordance on initial layout/resize only
            // if the measured value differs from the rendered value. GPUI's
            // normal scroll-handle dependency handles user wheel movement.
            // This absent drawing registers no pointer/keyboard hitbox.
            .child(
                canvas(
                    move |_, w, cx| {
                        if away_from_tail(&scroll) != away {
                            w.defer(cx, move |_, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    if this.short_jump_current(&measurement_pin)
                                        && away_from_tail(&this.direct_search_scroll) != away
                                    {
                                        cx.notify();
                                    }
                                });
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size(px(1.)),
            )
            .when(away, |viewport| {
                viewport.child(
                    // Same centered, bottom overlay composition as MessageScroller.
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom(rems(1.))
                        .flex()
                        .justify_center()
                        .child(
                            Button::new("short-direct-jump-latest")
                                .secondary()
                                .small()
                                .icon(gpui_kit::assets::IconName::ArrowDown)
                                .rounded_full()
                                .tooltip("Jump to latest")
                                .accessibility_label("Jump to latest")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.apply_short_direct_jump(&pin, w, cx);
                                })),
                        ),
                )
            })
            .into_any_element()
    }
}
