//! Only the exact stored Room presentation is eligible for disclosure.
//! Expanded sections are view state; the canonical transcript is untouched.
use super::*;
use conclave::group_text_reference::{ReferencePresentation, ReferencePresentationView};
use gpui_kit::component::{Icon, IconName, collapsible::Collapsible};

#[derive(Clone, Eq, PartialEq)]
struct ReferencePin {
    room: Id,
    row: Id,
    revision: [u8; 32],
    presentation: ReferencePresentation,
    navigation: Id,
    settings: Id,
}

pub(super) struct ReferenceExpansion {
    pin: ReferencePin,
    mask: u16,
    nonce: Id,
}

pub(super) struct ReferenceControl {
    pin: ReferencePin,
    index: usize,
    manual_open: bool,
    nonce: Option<Id>,
}

impl View {
    fn reference_route_ok(&self, room: Id) -> bool {
        self.selection == Selection::Room(room)
            && !self.group_management
            && !self.app_settings_open
            && !self.adding
            && !self.room_creating
            && self.workbench_page == WorkbenchPage::Chat
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
            && self.saved_document.is_none()
    }

    fn reference_pin(
        &self,
        room: &conclave::Room,
        row: &Message,
        revision: [u8; 32],
    ) -> Option<ReferencePin> {
        Some(ReferencePin {
            room: room.id,
            row: row.id,
            revision,
            presentation: room.reference_presentation_revision(row.id)?.clone(),
            navigation: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
        })
    }

    fn reference_manual_state(
        &self,
        room: &conclave::Room,
        row: &Message,
        revision: [u8; 32],
    ) -> (u16, Option<Id>) {
        let Some(expanded) = self.group_reference_expanded.get(&row.id) else {
            return (0, None);
        };
        if self.reference_pin(room, row, revision).as_ref() == Some(&expanded.pin) {
            (expanded.mask, Some(expanded.nonce))
        } else {
            (0, None)
        }
    }

    // Find still uses the canonical complete body. Open matching text sections
    // transiently, without modifying the user's manual disclosure choices.
    fn reference_find_mask(
        &self,
        room: Id,
        row: Id,
        presentation: &ReferencePresentationView<'_>,
        selected: bool,
    ) -> u16 {
        let Some(query) = selected
            .then(|| self.group_find_reference_query(room, row))
            .flatten()
        else {
            return 0;
        };
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            return 0;
        }
        let mut visible_match = presentation.caption.to_lowercase().contains(&query);
        let mut mask = 0;
        for (i, (label, text)) in presentation.references.iter().enumerate() {
            visible_match |= label.to_lowercase().contains(&query);
            if text.to_lowercase().contains(&query) {
                mask |= 1 << i;
            }
        }
        // A canonical Find hit can span a formatter boundary, which isn't a
        // single visible text node. In that case expose all its references.
        if mask == 0 && !visible_match {
            mask = (1 << presentation.references.len()) - 1;
        }
        mask
    }

    pub(super) fn reference_shape_mask(
        &self,
        room: &conclave::Room,
        row: &Message,
        revision: [u8; 32],
        selected: bool,
    ) -> (u16, u16) {
        if room.reference_presentation_revision(row.id).is_none() {
            return (0, 0);
        }
        let manual = self.reference_manual_state(room, row, revision).0;
        if !selected {
            // The pin for manual expansion was validated on activation.
            // Offscreen rows need no additional whole-body validation.
            return (manual, 0);
        }
        room.reference_presentation(row)
            .map_or((0, 0), |presentation| {
                (
                    manual,
                    self.reference_find_mask(room.id, row.id, &presentation, selected),
                )
            })
    }

    fn toggle_group_reference(
        &mut self,
        control: &ReferenceControl,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pin = &control.pin;
        let index = control.index;
        if !self.group_forward_action_visible(pin.room, w, cx)
            || w.has_active_prompt()
            || !self.reference_route_ok(pin.room)
        {
            return;
        }
        let mut rooms = self.data.rooms.iter().filter(|r| r.id == pin.room);
        let Some(room) = rooms.next().filter(|_| rooms.next().is_none()) else {
            return;
        };
        let mut rows = room.messages.iter().filter(|r| r.id == pin.row);
        let Some(row) = rows.next().filter(|_| rows.next().is_none()) else {
            return;
        };
        let Some(revision) = direct_copy::revision(row) else {
            return;
        };
        let Some(presentation) = room.reference_presentation(row) else {
            return;
        };
        if index >= presentation.references.len()
            || self.reference_pin(room, row, revision).as_ref() != Some(pin)
        {
            return;
        }
        let bit = 1 << index;
        let (manual, nonce) = self.reference_manual_state(room, row, revision);
        if nonce != control.nonce
            || (manual & bit != 0) != control.manual_open
            || self.reference_find_mask(
                room.id,
                row.id,
                &presentation,
                self.group_find_selected(room.id) == Some(row.id),
            ) & bit
                != 0
        {
            return;
        }
        let mask = manual ^ bit;
        // Prune stale room/route entries only on a user action, not every
        // transcript frame. Local state is bounded by current public rows.
        let live: BTreeSet<_> = room.messages.iter().map(|m| m.id).collect();
        self.group_reference_expanded.retain(|id, entry| {
            entry.pin.room == pin.room
                && entry.pin.navigation == pin.navigation
                && entry.pin.settings == pin.settings
                && live.contains(id)
        });
        // Keep a nonce for even the closed state to reject a held callback
        // after an open/close ABA round trip. Scoped to this room visit.
        self.group_reference_expanded.insert(
            pin.row,
            ReferenceExpansion {
                pin: pin.clone(),
                mask,
                nonce: Id::new_v4(),
            },
        );
        cx.notify();
    }

    pub(super) fn group_reference_cards(
        &self,
        room: &conclave::Room,
        row: &Message,
        presentation: &ReferencePresentationView<'_>,
        selected: bool,
        actions: &group_transcript_rows::GroupRowActions,
        cx: &App,
    ) -> Option<Div> {
        let revision = direct_copy::revision(row)?;
        let pin = self.reference_pin(room, row, revision)?;
        let (manual, nonce) = self.reference_manual_state(room, row, revision);
        let forced = self.reference_find_mask(room.id, row.id, presentation, selected);
        Some(
            v_flex()
                .w_full()
                .max_w(relative(0.76))
                .min_w_0()
                .gap_1()
                .mt_1()
                .children(presentation.references.iter().enumerate().map(
                    |(index, (label, text))| {
                        let bit = 1 << index;
                        let manually_open = manual & bit != 0;
                        let find_open = forced & bit != 0;
                        let expanded = manually_open || find_open;
                        let control = ReferenceControl {
                            pin: pin.clone(),
                            index,
                            manual_open: manually_open,
                            nonce,
                        };
                        let label = SharedString::from((*label).to_owned());
                        let trigger =
                            Button::new(SharedString::from(format!(
                                "group-reference-toggle-{}-{index}",
                                row.id
                            )))
                            .small()
                            .ghost()
                            .w_full()
                            .h_auto()
                            .min_h_6()
                            .py_1()
                            .tooltip(label.clone())
                            .aria_expanded(expanded)
                            .disabled(find_open)
                            .accessibility_label(format!(
                                "{} reference: {label}",
                                if expanded { "Hide" } else { "Show" }
                            ))
                            .child(
                                h_flex()
                                    .w_full()
                                    .min_w_0()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        Icon::new(if expanded {
                                            IconName::ChevronDown
                                        } else {
                                            IconName::ChevronRight
                                        })
                                        .xsmall()
                                        .flex_shrink_0(),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_left()
                                            .text_xs()
                                            .whitespace_normal()
                                            .child(label.clone().test_text(label)),
                                    ),
                            )
                            .on_click(actions.listener(
                                move |v, _, w, cx| v.toggle_group_reference(&control, w, cx),
                            ));
                        let card = Collapsible::new()
                            .w_full()
                            .min_w_0()
                            .rounded_lg()
                            .border_1()
                            .border_color(cx.theme().border)
                            .open(expanded)
                            .child(trigger);
                        if expanded {
                            let body = (*text).to_owned();
                            card.content(
                                v_flex()
                                    .min_w_0()
                                    .when(find_open, |p| {
                                        p.child(
                                            div()
                                                .px_2()
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .child("Opened for current search match"),
                                        )
                                    })
                                    .child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "group-reference-scroll-{}-{index}",
                                                row.id
                                            )))
                                            .min_w_0()
                                            .max_h(rems(12.))
                                            .overflow_y_scroll()
                                            .px_2()
                                            .pb_2()
                                            .border_t_1()
                                            .border_color(cx.theme().border)
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "group-reference-body-{}-{index}",
                                                        row.id
                                                    )))
                                                    .w_full()
                                                    .min_w_0()
                                                    .font_family("monospace")
                                                    .whitespace_normal()
                                                    .text_xs()
                                                    .child(body.clone().test_text(body))
                                                    .test_support(),
                                            )
                                            .test_support(),
                                    ),
                            )
                        } else {
                            card
                        }
                    },
                )),
        )
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
impl View {
    pub(super) fn reference_fixture_control(
        &self,
        room: Id,
        row: Id,
        index: usize,
    ) -> Option<ReferenceControl> {
        let room = self.data.rooms.iter().find(|r| r.id == room)?;
        let row = room.messages.iter().find(|r| r.id == row)?;
        let presentation = room.reference_presentation(row)?;
        if index >= presentation.references.len() {
            return None;
        }
        let revision = direct_copy::revision(row)?;
        let pin = self.reference_pin(room, row, revision)?;
        let (manual, nonce) = self.reference_manual_state(room, row, revision);
        Some(ReferenceControl {
            pin,
            index,
            manual_open: manual & (1 << index) != 0,
            nonce,
        })
    }

    pub(super) fn reference_fixture_toggle(
        &mut self,
        control: &ReferenceControl,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_group_reference(control, w, cx);
    }
}
