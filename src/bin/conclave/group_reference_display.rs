//! Only the exact stored Room presentation is eligible for disclosure.
//! Expanded sections are view state; the canonical transcript is untouched.
use super::*;
use conclave::group_text_reference::{ReferencePresentation, ReferencePresentationView};
use gpui_kit::component::{Icon, IconName, collapsible::Collapsible};
use gpui_kit::{ListState, canvas};
use std::{cell::Cell, rc::Rc};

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

/// A single explicit Find intent owns one exact nested scroll handle. Once
/// measured, keep its handle attached while Find remains on that reference,
/// but never issue another outer scroll for this intent.
#[derive(Clone)]
pub(super) struct ReferenceFindReveal {
    pin: ReferencePin,
    session: Id,
    intent: Id,
    query: String,
    index: usize,
    body_scroll: ScrollHandle,
    painted: Rc<Cell<bool>>,
    pending: bool,
}

#[derive(Clone)]
enum ReferenceOuter {
    Eager(ScrollHandle),
    Virtual(ListState),
}
#[derive(Clone, Copy, PartialEq)]
enum ReferenceOuterOffset {
    Eager(Point<Pixels>),
    Virtual(gpui_kit::ListOffset),
}
#[derive(Clone, Copy, PartialEq)]
struct ReferenceMeasurement {
    viewport: Bounds<Pixels>,
    body: Bounds<Pixels>,
    offset: ReferenceOuterOffset,
}
impl ReferenceOuter {
    fn measure(&self, body_scroll: &ScrollHandle) -> ReferenceMeasurement {
        let (viewport, offset) = match self {
            Self::Eager(scroll) => (
                scroll.bounds(),
                ReferenceOuterOffset::Eager(scroll.offset()),
            ),
            Self::Virtual(state) => (
                state.viewport_bounds(),
                ReferenceOuterOffset::Virtual(state.logical_scroll_top()),
            ),
        };
        ReferenceMeasurement {
            viewport,
            body: body_scroll.bounds(),
            offset,
        }
    }

    fn scroll_by(&self, distance: Pixels) {
        match self {
            Self::Eager(scroll) => {
                let offset = scroll.offset();
                scroll.set_offset(point(
                    offset.x,
                    (offset.y - distance).clamp(-scroll.max_offset().y, px(0.)),
                ));
            }
            Self::Virtual(state) => state.scroll_by(distance),
        }
    }
}

impl ReferenceMeasurement {
    fn valid(self) -> bool {
        self.viewport.size.width > px(0.)
            && self.viewport.size.height > px(0.)
            && self.body.size.width > px(0.)
            && self.body.size.height > px(0.)
    }

    /// Expose the beginning of the selected reference's body, not just the
    /// human caption. Never pretend an arbitrary deeper match is highlighted.
    fn reveal_delta(self, two_lines: Pixels) -> Pixels {
        let extent = two_lines
            .min(self.body.size.height)
            .min(self.viewport.size.height);
        if self.body.top() < self.viewport.top() {
            self.body.top() - self.viewport.top()
        } else {
            (self.body.top() + extent - self.viewport.bottom()).max(px(0.))
        }
    }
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

    pub(super) fn begin_reference_find_reveal(
        &mut self,
        room: Id,
        selected: Option<Id>,
        session: Id,
        query: &str,
    ) {
        self.group_reference_reveal = None;
        let Some(row_id) = selected else {
            return;
        };
        let wanted = query.trim().to_lowercase();
        if wanted.is_empty() || !self.reference_route_ok(room) {
            return;
        }
        let mut rooms = self.data.rooms.iter().filter(|r| r.id == room);
        let Some(room) = rooms.next().filter(|_| rooms.next().is_none()) else {
            return;
        };
        let mut rows = room.messages.iter().filter(|r| r.id == row_id);
        let Some(row) = rows.next().filter(|_| rows.next().is_none()) else {
            return;
        };
        let Some(presentation) = room.reference_presentation(row) else {
            return;
        };
        // A marker-boundary/caption/label hit need not be in any reference
        // body. Only a real body hit gets this more specific scroll target.
        let Some(index) = presentation
            .references
            .iter()
            .position(|(_, text)| text.to_lowercase().contains(&wanted))
        else {
            return;
        };
        let Some(pin) = direct_copy::revision(row).and_then(|r| self.reference_pin(room, row, r))
        else {
            return;
        };
        self.group_reference_reveal = Some(ReferenceFindReveal {
            pin,
            session,
            intent: self.group_scroll_intent,
            query: query.to_owned(),
            index,
            body_scroll: ScrollHandle::new(),
            painted: Rc::new(Cell::new(false)),
            pending: true,
        });
    }

    pub(super) fn cancel_reference_reveal_pending(&mut self) -> bool {
        self.group_reference_reveal
            .as_mut()
            .is_some_and(|reveal| std::mem::replace(&mut reveal.pending, false))
    }

    fn reference_reveal_current(&self, reveal: &ReferenceFindReveal, cx: &App) -> bool {
        if !self.reference_route_ok(reveal.pin.room)
            || self.group_scroll_intent != reveal.intent
            || self.group_find_query.read(cx).value().as_str() != reveal.query
            || !self.group_find_current_session(reveal.pin.room, reveal.session)
            || self.group_find_reference_query(reveal.pin.room, reveal.pin.row)
                != Some(reveal.query.as_str())
            || !self.group_reference_reveal.as_ref().is_some_and(|current| {
                current.intent == reveal.intent
                    && current.pin == reveal.pin
                    && current.session == reveal.session
                    && current.index == reveal.index
            })
        {
            return false;
        }
        let mut rooms = self.data.rooms.iter().filter(|r| r.id == reveal.pin.room);
        let Some(room) = rooms.next().filter(|_| rooms.next().is_none()) else {
            return false;
        };
        let mut rows = room.messages.iter().filter(|r| r.id == reveal.pin.row);
        let Some(row) = rows.next().filter(|_| rows.next().is_none()) else {
            return false;
        };
        direct_copy::revision(row)
            .and_then(|revision| self.reference_pin(room, row, revision))
            .as_ref()
            == Some(&reveal.pin)
            && room
                .reference_presentation(row)
                .is_some_and(|p| reveal.index < p.references.len())
    }

    /// The selected UUID can stay the same across a canonical row edit.
    /// Discard a pending invalid pin even if no row/viewport paint occurs
    /// (for example, because an overlay covers the current chat).
    pub(super) fn prune_stale_reference_reveal(&mut self, cx: &App) {
        if self
            .group_reference_reveal
            .as_ref()
            .is_some_and(|r| r.pending && !self.reference_reveal_current(r, cx))
        {
            self.group_reference_reveal = None;
        }
    }

    fn reference_outer(&self, room: Id) -> ReferenceOuter {
        self.virtual_group
            .as_ref()
            .filter(|t| t.group() == room)
            .map_or_else(
                || ReferenceOuter::Eager(self.group_find_scroll.clone()),
                |timeline| ReferenceOuter::Virtual(timeline.state().clone()),
            )
    }

    fn finish_reference_reveal(
        &mut self,
        reveal: &ReferenceFindReveal,
        measured: ReferenceMeasurement,
        viewport_owner: Id,
        painted: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self
            .group_reference_reveal
            .as_ref()
            .is_some_and(|pending| pending.intent == reveal.intent && pending.pending)
        {
            return;
        }
        // Every measured intent is consumed once, including a covered or
        // stale frame. Never snap after subsequent user scrolling.
        self.cancel_reference_reveal_pending();
        if painted
            && self.group_viewport_owner_generation == viewport_owner
            && self.reference_reveal_current(reveal, cx)
            && self.group_forward_action_visible(reveal.pin.room, w, cx)
            && !w.has_active_prompt()
        {
            let outer = self.reference_outer(reveal.pin.room);
            if measured.valid() && outer.measure(&reveal.body_scroll) == measured {
                let distance = measured.reveal_delta(w.rem_size() * 2.);
                if distance.abs() > px(1.) {
                    outer.scroll_by(distance);
                }
            }
        }
        // Remove this one-shot measurement probe from the next frame.
        cx.notify();
    }

    /// Existing group_follow_view owns the real viewport. The inert canvas
    /// follows its list prepaint, reads the stock scroll handles, and defers
    /// a guarded update; no application state mutation during prepaint.
    pub(super) fn reference_reveal_measure(
        &self,
        room: Id,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let reveal = self
            .group_reference_reveal
            .as_ref()
            .filter(|r| r.pin.room == room && r.pending)?
            .clone();
        let outer = self.reference_outer(room);
        let viewport_owner = self.group_viewport_owner_generation;
        let weak = cx.weak_entity();
        Some(
            canvas(
                move |_, w, app| {
                    let measured = outer.measure(&reveal.body_scroll);
                    // Consume the exact body's paint witness every probe.
                    // An unpainted/invalid body is a terminal no-op, not a
                    // delayed scroll on a future, possibly user-moved frame.
                    let painted = reveal.painted.replace(false);
                    let weak = weak.clone();
                    let reveal = reveal.clone();
                    w.defer(app, move |w, app| {
                        let _ = weak.update(app, |v, cx| {
                            v.finish_reference_reveal(
                                &reveal,
                                measured,
                                viewport_owner,
                                painted,
                                w,
                                cx,
                            )
                        });
                    });
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size(px(1.))
            .into_any_element(),
        )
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
        self.cancel_reference_reveal_pending();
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
                        let find_reveal = self.group_reference_reveal.as_ref().filter(|r| {
                            find_open
                                && r.index == index
                                && r.pin == pin
                                && self.reference_reveal_current(r, cx)
                        });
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
                                            .when_some(find_reveal, |p, reveal| {
                                                let painted = reveal.painted.clone();
                                                p.track_scroll(&reveal.body_scroll).relative().when(
                                                    reveal.pending,
                                                    |p| {
                                                        p.child(
                                                            canvas(
                                                                move |_, _, _| painted.set(true),
                                                                |_, _, _, _| {},
                                                            )
                                                            .absolute()
                                                            .top_0()
                                                            .left_0()
                                                            .size(px(1.)),
                                                        )
                                                    },
                                                )
                                            })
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
    pub(super) fn reference_fixture_reveal_pending(&self) -> bool {
        self.group_reference_reveal
            .as_ref()
            .is_some_and(|r| r.pending)
    }

    pub(super) fn reference_fixture_reveal_present(&self) -> bool {
        self.group_reference_reveal.is_some()
    }

    pub(super) fn reference_fixture_rearm(&mut self) -> bool {
        let Some(old) = self.group_reference_reveal.clone() else {
            return false;
        };
        self.begin_reference_find_reveal(old.pin.room, Some(old.pin.row), old.session, &old.query);
        self.reference_fixture_reveal_pending()
    }

    pub(super) fn reference_fixture_invalid_probe(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.reference_fixture_rearm() {
            return false;
        }
        let Some(reveal) = self.group_reference_reveal.clone() else {
            return false;
        };
        let outer = self.reference_outer(reveal.pin.room);
        let measured = outer.measure(&reveal.body_scroll);
        let owner = self.group_viewport_owner_generation;
        self.finish_reference_reveal(&reveal, measured, owner, false, w, cx);
        !self.reference_fixture_reveal_pending()
            && outer.measure(&reveal.body_scroll).offset == measured.offset
    }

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

#[cfg(test)]
mod reference_measure_tests {
    use super::{ReferenceMeasurement, ReferenceOuterOffset};
    use gpui_kit::{Bounds, point, px, size};

    #[test]
    fn exact_reference_start_reveal_never_moves_an_already_visible_body() {
        let measure = |top: f32, body_height: f32| ReferenceMeasurement {
            viewport: Bounds::new(point(px(0.), px(100.)), size(px(500.), px(300.))),
            body: Bounds::new(point(px(100.), px(top)), size(px(300.), px(body_height))),
            offset: ReferenceOuterOffset::Eager(point(px(0.), px(-500.))),
        };
        assert!(!measure(200., 0.).valid());
        assert!(measure(200., 600.).valid());
        assert_eq!(measure(200., 600.).reveal_delta(px(32.)), px(0.));
        assert_eq!(measure(385., 600.).reveal_delta(px(32.)), px(17.));
        assert_eq!(measure(500., 600.).reveal_delta(px(32.)), px(132.));
        assert_eq!(measure(60., 600.).reveal_delta(px(32.)), px(-40.));
        assert_eq!(measure(395., 5.).reveal_delta(px(32.)), px(0.));
    }
}
