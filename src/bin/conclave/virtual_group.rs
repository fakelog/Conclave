//! Long group transcript viewport. Owns only typed item identities, digest
//! revisions, coordinates, and GPUI ListState; no retained/private message
//! clone or model snapshot is retained by a layout callback.
use super::*;
use conclave::{
    artifact_gallery::{GroupAttachmentFrameIndex, GroupReplyScope},
    group_timeline::{GroupItemKey, GroupItemMap, VIRTUAL_GROUP_THRESHOLD},
};
use gpui_kit::component::WindowExt as _;
use gpui_kit::{FollowMode, ListAlignment, ListState, list};
use group_transcript_rows::{GroupAttachmentIndex, GroupPublicPaint, GroupRowActions};
use std::rc::Rc;

#[derive(Clone)]
pub(super) enum GroupReveal {
    Find(Id),
    Goal,
    Search(conclave::search::JumpKey),
}
pub(super) struct GroupScrollRequest {
    room: Id,
    message: Id,
    navigation: Id,
    settings: Id,
    cause: GroupReveal,
}
impl GroupScrollRequest {
    fn current(&self, view: &View) -> bool {
        view.selection == Selection::Room(self.room)
            && !view.group_management
            && !view.app_settings_open
            && !view.room_creating
            && view.workbench_tool.is_none()
            && view.command_palette.is_none()
            && view.saved_document.is_none()
            && view.profile_switch_route_generation == self.navigation
            && view.app_settings_scope_generation == self.settings
            && match &self.cause {
                GroupReveal::Find(session) => view.group_find_current_session(self.room, *session),
                GroupReveal::Goal => view.workbench_page == WorkbenchPage::Chat,
                GroupReveal::Search(key) => {
                    view.workbench_page == WorkbenchPage::Chat
                        && key.source() == &conclave::search::Source::Room(self.room)
                        && key.message() == self.message
                        && key.current(&view.data)
                }
            }
    }
}

#[derive(PartialEq, Eq)]
enum ItemShape {
    Retained([u8; 32]),
    Public {
        revision: [u8; 32],
        provenance: Option<[u8; 32]>,
        previous: Option<(Role, Option<Id>)>,
        deleted: bool,
        rich: bool,
        passive_markdown_source: bool,
        highlighted: bool,
        attachment_source: bool,
        reference_presentation: Option<conclave::group_text_reference::ReferencePresentation>,
        reference_mask: (u16, u16),
    },
}

struct GroupFrame {
    id: Id,
    map: GroupItemMap,
    public_start: usize,
    shapes: Vec<ItemShape>,
    avatar_visuals: Vec<Option<Id>>,
    environment: [u8; 32],
    link_actions: Id,
    scope: GroupReplyScope,
    navigation: Id,
    settings: Id,
    current: Option<Id>,
    rich_start: usize,
    attachments: Option<GroupAttachmentFrameIndex>,
}
fn digest(value: &impl serde::Serialize) -> Option<[u8; 32]> {
    let bytes = serde_json::to_vec(value).ok()?;
    ring::digest::digest(&ring::digest::SHA256, &bytes)
        .as_ref()
        .try_into()
        .ok()
}
fn group_rich_start(messages: &[Message], deleted: &BTreeSet<Id>) -> usize {
    let mut budget = conclave_markdown::RichBudget::default();
    for (i, row) in messages.iter().enumerate().rev() {
        let bytes = if deleted.contains(&row.id) {
            conclave::export::REMOTE_DELETED_NOTICE.len()
        } else {
            row.text.len()
        };
        if row.role == Role::Assistant && !budget.admit(bytes) {
            return i + 1;
        }
    }
    0
}
impl GroupFrame {
    fn capture(view: &View, room: &conclave::Room) -> Option<Self> {
        let group = room.id;
        let id = Id::new_v4();
        let scope = GroupReplyScope::capture(&view.data, group)?;
        let mut sections = BTreeSet::new();
        let mut shapes = Vec::new();
        let mut avatar_visuals = Vec::new();
        for &member in &room.members {
            let account = view.data.account(member).ok()?;
            let limit = view.room_history_limits.get(&member).copied().unwrap_or(0);
            let (total, rows) = view.retained_member_rows(room, member, limit);
            if total == 0 {
                continue;
            }
            sections.insert(member);
            let deletion = view.data.dot_direct_deletion_index(member);
            let revisions = rows
                .into_iter()
                .map(|row| {
                    let row = conclave::export::current_direct_transcript_row(&deletion, row);
                    direct_copy::revision(&row)
                })
                .collect::<Option<Vec<_>>>()?;
            avatar_visuals.push(None);
            shapes.push(ItemShape::Retained(digest(&(
                &account.name,
                total,
                limit,
                revisions,
            ))?));
        }
        let map = GroupItemMap::capture(&view.data, group, &sections).ok()?;
        let public_start = shapes.len();
        let deleted = view.data.dot_group_deleted_rows(group);
        let current = view.group_find_selected(group);
        let rich_start = group_rich_start(&room.messages, &deleted);
        let attachments = view.group_attachment_frame_index(group, id);
        let attachment_shapes = attachments
            .as_ref()
            .map(|index| index.matching_source_shapes(&view.data, id, group));
        // Names and exact local routes can change row labels and available
        // actions. Only metadata is hashed; no credential bytes are read.
        let accounts: Vec<_> = view
            .data
            .accounts
            .iter()
            .map(|a| {
                (
                    a.id,
                    &a.name,
                    a.provider,
                    &a.remote_profile,
                    &a.remote_room,
                    &a.dot_account_id,
                    view.credentials.generation(a.id),
                )
            })
            .collect();
        let environment = digest(&(
            accounts,
            &room.members,
            &room.member_epochs,
            view.group_watch.is_some_and(|(r, _, _, _)| r == group),
            view.group_final_dialog.is_none(),
            view.workbench_tool.is_none(),
            view.command_palette.is_none(),
            view.saved_document.is_none(),
            attachments.is_some(),
        ))?;
        for (index, row) in room.messages.iter().enumerate() {
            let deleted = deleted.contains(&row.id);
            let revision = direct_copy::revision(row)?;
            avatar_visuals.push(
                (row.role == Role::Assistant && !row.final_deliverable)
                    .then(|| row.member.and_then(|id| view.avatar_cache.visual(id)))
                    .flatten(),
            );
            shapes.push(ItemShape::Public {
                revision,
                reference_presentation: room.reference_presentation_revision(row.id).cloned(),
                reference_mask: if deleted {
                    (0, 0)
                } else {
                    view.reference_shape_mask(room, row, revision, current == Some(row.id))
                },
                provenance: match room.projection_provenance.get(&row.id) {
                    Some(stamp) => Some(digest(stamp)?),
                    None => None,
                },
                previous: index
                    .checked_sub(1)
                    .and_then(|i| room.messages.get(i))
                    .map(|m| (m.role, m.member)),
                deleted,
                rich: index >= rich_start,
                // A canonical source edit can invalidate passive rendering
                // without changing the public row bytes or stamp. Re-measure
                // that row even if it remains in the same rich-budget tail.
                passive_markdown_source: !deleted
                    && index >= rich_start
                    && row.role == Role::Assistant
                    && row.delivery == Delivery::Accepted
                    && !row.text.contains("```")
                    && scope
                        .pin(row)
                        .is_some_and(|pin| pin.current_dot_author(&view.data).is_some()),
                highlighted: current == Some(row.id),
                attachment_source: !deleted
                    && !row.dot_attachments.is_empty()
                    && attachment_shapes
                        .as_ref()
                        .is_some_and(|ids| ids.contains(&row.id)),
            });
        }
        Some(Self {
            id,
            map,
            public_start,
            shapes,
            avatar_visuals,
            environment,
            link_actions: view.group_links_open_generation,
            scope,
            navigation: view.profile_switch_route_generation,
            settings: view.app_settings_scope_generation,
            current,
            rich_start,
            attachments,
        })
    }
    fn current(&self, view: &View) -> bool {
        let group = self.map.group();
        view.selection == Selection::Room(group)
            && !view.group_management
            && !view.app_settings_open
            && !view.room_creating
            && self.navigation == view.profile_switch_route_generation
            && self.settings == view.app_settings_scope_generation
            && view
                .virtual_group
                .as_ref()
                .is_some_and(|t| t.frame.id == self.id)
            && GroupReplyScope::capture(&view.data, group).as_ref() == Some(&self.scope)
    }
}

pub(super) struct GroupTimeline {
    state: ListState,
    frame: Rc<GroupFrame>,
    #[cfg(test)]
    painted: Rc<std::cell::RefCell<BTreeSet<GroupItemKey>>>,
}
impl GroupTimeline {
    fn new(frame: GroupFrame, anchor: Option<ListOffset>, following: bool) -> Self {
        let state = ListState::new(frame.map.keys().len(), ListAlignment::Top, px(400.));
        if following {
            state.set_follow_mode(FollowMode::Tail);
        } else if let Some(anchor) = anchor {
            state.scroll_to(anchor);
        }
        Self {
            state,
            frame: Rc::new(frame),
            #[cfg(test)]
            painted: Default::default(),
        }
    }
    pub(super) fn group(&self) -> Id {
        self.frame.map.group()
    }
    fn reveal(&self, message: Id) {
        if let Some(index) = self.frame.map.public_position(message) {
            // Explicit Find/Goal wins even if its row happens to be last.
            // Resume only on an actual scroll near the tail or Jump latest.
            self.state.set_follow_mode(FollowMode::Normal);
            self.state.scroll_to_reveal_item(index);
        }
    }
    fn sync(&mut self, next: GroupFrame) {
        let old = &self.frame;
        let following = self.state.is_following_tail();
        let offset = self.state.logical_scroll_top();
        let old_key = old.map.keys().get(offset.item_ix).copied();
        let old_len = old.map.keys().len();
        let next_len = next.map.keys().len();
        let same_environment = old.environment == next.environment;
        let same_geometry = |old_i: usize, new_i: usize| {
            same_environment && old.shapes.get(old_i) == next.shapes.get(new_i)
        };
        let same_shape = |old_i: usize, new_i: usize| {
            same_geometry(old_i, new_i)
                && old.link_actions == next.link_actions
                && old.avatar_visuals.get(old_i) == next.avatar_visuals.get(new_i)
        };
        if old.map.keys() != next.map.keys() {
            let prefix = old
                .map
                .keys()
                .iter()
                .zip(next.map.keys())
                .take_while(|(a, b)| a == b)
                .count();
            let suffix = old.map.keys()[prefix..]
                .iter()
                .rev()
                .zip(next.map.keys()[prefix..].iter().rev())
                .take_while(|(a, b)| a == b)
                .count();
            self.state
                .splice(prefix..old_len - suffix, next_len - prefix - suffix);
            // Splice preserves measurements of survivors; changed survivor
            // heights (neighbor run, highlight, rich budget) still remeasure.
            if !same_environment {
                self.state.remeasure();
            } else {
                for (base, len, previous_base) in [
                    (0, prefix, 0),
                    (next_len - suffix, suffix, old_len - suffix),
                ] {
                    let mut start = None;
                    for i in 0..=len {
                        if i < len && !same_shape(previous_base + i, base + i) {
                            start.get_or_insert(base + i);
                        } else if let Some(start) = start.take() {
                            self.state.remeasure_items(start..base + i);
                        }
                    }
                }
            }
            if following {
                self.state.scroll_to_end();
            } else if let Some(index) = next.map.anchor_after_change(&old.map, offset.item_ix) {
                let keep_offset = old_key == next.map.keys().get(index).copied()
                    && same_geometry(offset.item_ix, index);
                self.state.scroll_to(ListOffset {
                    item_ix: index,
                    offset_in_item: if keep_offset {
                        offset.offset_in_item
                    } else {
                        px(0.)
                    },
                });
            }
        } else {
            // Batch contiguous shape changes without rebuilding an unchanged
            // list or causing one state invalidation per unchanged item.
            let mut start = None;
            for i in 0..=next_len {
                if i < next_len && !same_shape(i, i) {
                    start.get_or_insert(i);
                } else if let Some(start) = start.take() {
                    self.state.remeasure_items(start..i);
                }
            }
        }
        self.frame = Rc::new(next);
    }
    pub(super) fn render(&self, owner: WeakEntity<View>) -> AnyElement {
        let frame = self.frame.clone();
        #[cfg(test)]
        let painted = self.painted.clone();
        v_flex()
            .id("messages")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .test_support()
            .child(
                list(self.state.clone(), move |index, _, app| {
                    let Some(entity) = owner.upgrade() else {
                        return div().into_any_element();
                    };
                    let view = entity.read(app);
                    if !frame.current(view) {
                        return div().into_any_element();
                    }
                    let group = frame.map.group();
                    let Some(room) = view.data.rooms.iter().find(|r| r.id == group) else {
                        return div().into_any_element();
                    };
                    let Some(key) = frame.map.keys().get(index).copied() else {
                        return div().into_any_element();
                    };
                    let actions = GroupRowActions::new(owner.clone());
                    let row = match key {
                        GroupItemKey::Retained {
                            member,
                            epoch,
                            joined_at_ms,
                        } => {
                            if !room
                                .member_epoch(member)
                                .is_ok_and(|e| e.id == epoch && e.joined_at_ms == joined_at_ms)
                                || view.data.require_group_owner(group, member).is_err()
                            {
                                return div().into_any_element();
                            }
                            let Some(section) =
                                view.render_retained_group_section(room, member, &actions, app)
                            else {
                                return div().into_any_element();
                            };
                            section.into_any_element()
                        }
                        GroupItemKey::Public(id) => {
                            let Some(public_index) = index.checked_sub(frame.public_start) else {
                                return div().into_any_element();
                            };
                            let Some(raw) = room.messages.get(public_index).filter(|m| m.id == id)
                            else {
                                return div().into_any_element();
                            };
                            // Fresh canonical redaction before rendering even if
                            // a prior frame held this UUID. No private copy.
                            let row = conclave::export::current_transcript_row(
                                &view.data,
                                conclave::export_html::TranscriptTarget::Group(group),
                                raw,
                            );
                            let paint = GroupPublicPaint {
                                group,
                                room: Some(room),
                                current: frame.current,
                                rich_start: frame.rich_start,
                                busy: view.busy.contains_key(&group),
                                reply_scope: Some(&frame.scope),
                                attachment_index: frame.attachments.as_ref().map(|index| {
                                    GroupAttachmentIndex::Frame {
                                        index,
                                        frame: frame.id,
                                    }
                                }),
                            };
                            view.render_group_public_row(
                                public_index,
                                &row,
                                room.messages.get(public_index.saturating_sub(1)),
                                &paint,
                                &actions,
                                app,
                            )
                        }
                    };
                    #[cfg(test)]
                    painted.borrow_mut().insert(key);
                    v_flex()
                        .w_full()
                        .items_center()
                        .child(row)
                        .into_any_element()
                })
                .size_full()
                .min_h_0()
                .px(px(32.))
                .py(px(20.)),
            )
            .into_any_element()
    }
    #[cfg(test)]
    pub(super) fn painted_keys(&self) -> BTreeSet<GroupItemKey> {
        self.painted.borrow().clone()
    }
    #[cfg(test)]
    pub(super) fn clear_painted(&self) {
        self.painted.borrow_mut().clear();
    }
    pub(super) fn state(&self) -> &ListState {
        &self.state
    }
    #[cfg(test)]
    pub(super) fn top_key(&self) -> Option<GroupItemKey> {
        self.frame
            .map
            .keys()
            .get(self.state.logical_scroll_top().item_ix)
            .copied()
    }
}

#[derive(Clone)]
struct GroupLatestPin {
    room: Id,
    navigation: Id,
    settings: Id,
    scroll_intent: Id,
    scope: GroupReplyScope,
}
impl GroupLatestPin {
    fn capture(view: &View, room: Id) -> Option<Self> {
        let pin = Self {
            room,
            navigation: view.profile_switch_route_generation,
            settings: view.app_settings_scope_generation,
            scroll_intent: view.group_scroll_intent,
            scope: GroupReplyScope::capture(&view.data, room)?,
        };
        pin.current(view).then_some(pin)
    }
    fn current(&self, view: &View) -> bool {
        view.selection == Selection::Room(self.room)
            && !view.group_management
            && !view.app_settings_open
            && !view.room_creating
            && !view.adding
            && view.workbench_tool.is_none()
            && view.command_palette.is_none()
            && view.saved_document.is_none()
            && view.profile_switch_route_generation == self.navigation
            && view.app_settings_scope_generation == self.settings
            && view.group_scroll_intent == self.scroll_intent
            && GroupReplyScope::capture(&view.data, self.room).as_ref() == Some(&self.scope)
    }
}
const NEAR_TAIL: Pixels = px(120.);
fn eager_near_tail(scroll: &ScrollHandle) -> bool {
    scroll.max_offset().y + scroll.offset().y < NEAR_TAIL
}
// One layout sample, not a message/history snapshot. The eager scroll
// handle's max offset changes for same-ID body growth, wrapping and resize
// even when the typed item map is identical.
#[derive(Clone, Copy, PartialEq)]
struct EagerLayout {
    extent: Pixels,
    viewport: Size<Pixels>,
}
impl EagerLayout {
    fn capture(scroll: &ScrollHandle) -> Self {
        Self {
            extent: scroll.max_offset().y,
            viewport: scroll.bounds().size,
        }
    }
}
fn virtual_near_tail(state: &ListState) -> bool {
    state
        .item_count()
        .checked_sub(1)
        .and_then(|last| state.bounds_for_item(last))
        .is_some_and(|bounds| bounds.bottom() - state.viewport_bounds().bottom() < NEAR_TAIL)
}

impl View {
    /// Exactly one currently mapped public row must intersect the existing
    /// viewport before its local Links affordance can open. Retained sections
    /// have a different typed key and cannot be addressed by this lookup.
    pub(super) fn group_public_row_in_viewport(&self, group: Id, row: Id) -> bool {
        let visible = |bounds: Bounds<Pixels>, viewport: Bounds<Pixels>| {
            bounds.size.height > px(0.)
                && bounds.size.width > px(0.)
                && viewport.size.height > px(0.)
                && viewport.size.width > px(0.)
                && bounds.bottom() > viewport.top()
                && bounds.top() < viewport.bottom()
                && bounds.right() > viewport.left()
                && bounds.left() < viewport.right()
        };
        if let Some(timeline) = self.virtual_group.as_ref() {
            if timeline.group() != group {
                return false;
            }
            // ListState bounds already include the current scroll offset.
            return timeline
                .frame
                .map
                .public_position(row)
                .and_then(|index| timeline.state.bounds_for_item(index))
                .is_some_and(|bounds| visible(bounds, timeline.state.viewport_bounds()));
        }
        let Some(map) = self
            .group_eager_map
            .as_ref()
            .filter(|map| map.group() == group)
        else {
            return false;
        };
        let scroll = &self.group_find_scroll;
        // ScrollHandle child bounds are prior to the live scroll translation.
        map.public_position(row)
            .and_then(|index| scroll.bounds_for_item(index))
            .is_some_and(|mut bounds| {
                bounds.origin += scroll.offset();
                visible(bounds, scroll.bounds())
            })
    }
    /// An explicit retained-history expansion is a local reading intent,
    /// even when the short viewport was within the near-tail threshold.
    /// Do not let the increased height snap back to the public tail.
    pub(super) fn pause_group_follow_for_retained(&mut self, room: Id) {
        if self.selection != Selection::Room(room) {
            return;
        }
        #[cfg(all(target_os = "linux", feature = "portal-open"))]
        self.cancel_group_link_worker();
        self.group_scroll_intent = Id::new_v4();
        self.group_scroll_request = None;
        self.group_eager_follow = false;
        if let Some(timeline) = self.virtual_group.as_ref().filter(|t| t.group() == room) {
            timeline.state.set_follow_mode(FollowMode::Normal);
        }
    }
    fn group_is_following(&self, room: Id) -> bool {
        self.virtual_group
            .as_ref()
            .filter(|t| t.group() == room)
            .map_or(self.group_eager_follow, |t| t.state.is_following_tail())
    }
    fn jump_group_latest(
        &mut self,
        pin: &GroupLatestPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !pin.current(self)
            || self.group_is_following(pin.room)
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
        {
            return false;
        }
        self.group_scroll_request = None;
        self.group_reference_reveal = None;
        #[cfg(all(target_os = "linux", feature = "portal-open"))]
        self.cancel_group_link_worker();
        self.group_scroll_intent = Id::new_v4();
        if let Some(timeline) = self
            .virtual_group
            .as_ref()
            .filter(|t| t.group() == pin.room)
        {
            timeline.state.set_follow_mode(FollowMode::Tail);
        } else {
            self.group_eager_follow = true;
            self.group_find_scroll.scroll_to_bottom();
        }
        cx.notify();
        true
    }
    // Actual wheel/touch movement only. Deferral runs after GPUI applies
    // scrolling; layout changes and explicit search reveals cannot resume.
    fn group_user_scrolled(
        &mut self,
        pin: &GroupLatestPin,
        virtual_list: bool,
        cx: &mut Context<Self>,
    ) {
        if !pin.current(self) {
            return;
        }
        #[cfg(all(target_os = "linux", feature = "portal-open"))]
        self.cancel_group_link_worker();
        let canceled_reference_reveal = self.cancel_reference_reveal_pending();
        if virtual_list {
            let Some(timeline) = self
                .virtual_group
                .as_ref()
                .filter(|t| t.group() == pin.room)
            else {
                return;
            };
            if !timeline.state.is_following_tail() && virtual_near_tail(&timeline.state) {
                timeline.state.set_follow_mode(FollowMode::Tail);
            }
            cx.notify();
        } else if self.virtual_group.is_none() {
            let follow = eager_near_tail(&self.group_find_scroll);
            if follow != self.group_eager_follow || canceled_reference_reveal {
                self.group_eager_follow = follow;
                cx.notify();
            }
        }
    }
    fn reconcile_eager_tail_layout(
        &mut self,
        pin: &GroupLatestPin,
        measured: EagerLayout,
        offset: Pixels,
        cx: &mut Context<Self>,
    ) {
        if !pin.current(self)
            || self.virtual_group.is_some()
            || !self.group_eager_follow
            || self.group_scroll_request.is_some()
            || EagerLayout::capture(&self.group_find_scroll) != measured
            || self.group_find_scroll.offset().y != offset
            || measured.extent + offset <= px(1.)
        {
            return;
        }
        // A genuine extent/viewport change is the only reason this callback
        // exists. Ordinary movement near the tail never schedules this snap.
        self.group_find_scroll.scroll_to_bottom();
        cx.notify();
    }
    pub(super) fn group_follow_view(
        &self,
        room: Id,
        list: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(pin) = GroupLatestPin::capture(self, room) else {
            return list;
        };
        // A local public timeline can be empty; retained private sections do
        // not create a Jump affordance or count as new group messages.
        if self
            .data
            .rooms
            .iter()
            .find(|r| r.id == room)
            .is_none_or(|r| r.messages.is_empty())
        {
            return list;
        }
        let following = self.group_is_following(room);
        let pin = Rc::new(pin);
        let owner = cx.weak_entity();
        let observed = pin.clone();
        let virtual_list = self.virtual_group.as_ref().filter(|t| t.group() == room);
        if let Some(timeline) = virtual_list {
            // Stock ListState handles wheel scrolling and pauses tail mode;
            // never reborrow its state from inside the scroll callback.
            let weak = owner.clone();
            let pin = observed.clone();
            timeline.state.set_scroll_handler(move |_, w, app| {
                let weak = weak.clone();
                let pin = pin.clone();
                w.defer(app, move |_, app| {
                    let _ = weak.update(app, |v, cx| v.group_user_scrolled(&pin, true, cx));
                });
            });
        }
        v_flex()
            .relative()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(list)
            .when_some(
                self.reference_reveal_measure(room, cx),
                |viewport, probe| viewport.child(probe),
            )
            .when(following && virtual_list.is_none(), |viewport| {
                let scroll = self.group_find_scroll.clone();
                // As with the direct short-list affordance, the measurement
                // canvas follows the list's prepaint. Track geometry changes
                // even when the enclosing View isn't rendered anew. No
                // draw/hitbox and no mutation of View during layout.
                let previous = std::cell::Cell::new(EagerLayout::capture(&scroll));
                let weak = owner.clone();
                let paint_pin = pin.clone();
                viewport.child(
                    canvas(
                        move |_, w, app| {
                            let measured = EagerLayout::capture(&scroll);
                            let changed = previous.replace(measured) != measured;
                            let offset = scroll.offset().y;
                            if changed && measured.extent + offset > px(1.) {
                                let weak = weak.clone();
                                let pin = paint_pin.clone();
                                w.defer(app, move |_, app| {
                                    let _ = weak.update(app, |v, cx| {
                                        v.reconcile_eager_tail_layout(&pin, measured, offset, cx)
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
            })
            .when(!following, |viewport| {
                viewport.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom(rems(1.))
                        .flex()
                        .justify_center()
                        .child(
                            Button::new("group-jump-latest")
                                .secondary()
                                .small()
                                .rounded_full()
                                .icon(gpui_kit::assets::IconName::ArrowDown)
                                .tooltip("Jump to latest group messages")
                                .accessibility_label("Jump to latest group messages")
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    v.jump_group_latest(&pin, w, cx);
                                })),
                        ),
                )
            })
            .into_any_element()
    }
    pub(super) fn group_eager_scroll_listener(
        &self,
        room: Id,
        cx: &Context<Self>,
    ) -> impl Fn(&ScrollEvent, &mut Window, &mut App) + 'static {
        let pin = GroupLatestPin::capture(self, room).map(Rc::new);
        let owner = cx.weak_entity();
        move |_, w, app| {
            let Some(pin) = pin.clone() else {
                return;
            };
            let owner = owner.clone();
            w.defer(app, move |_, app| {
                let _ = owner.update(app, |v, cx| v.group_user_scrolled(&pin, false, cx));
            });
        }
    }
    pub(super) fn request_group_reveal(&mut self, room: Id, message: Id, cause: GroupReveal) {
        self.group_reference_reveal = None;
        #[cfg(all(target_os = "linux", feature = "portal-open"))]
        self.cancel_group_link_worker();
        self.group_scroll_intent = Id::new_v4();
        self.group_scroll_request = Some(GroupScrollRequest {
            room,
            message,
            cause,
            navigation: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
        });
    }
    fn eager_group_map(&self, room: &conclave::Room) -> Option<GroupItemMap> {
        let retained = room
            .members
            .iter()
            .copied()
            .filter(|id| self.retained_member_rows(room, *id, 0).0 > 0)
            .collect();
        GroupItemMap::capture(&self.data, room.id, &retained).ok()
    }
    pub(super) fn sync_virtual_group(&mut self) {
        let request = self.group_scroll_request.take().filter(|r| r.current(self));
        let group = match self.selection {
            Selection::Room(id) => {
                // Settings/tool overlays do not change the selected room.
                // Keep its existing local scroll owner until real navigation.
                if self.app_settings_open || self.room_creating || self.group_management {
                    return;
                }
                id
            }
            _ => {
                if self.virtual_group.take().is_some() {
                    self.group_viewport_owner_generation = Id::new_v4();
                }
                self.group_eager_map = None;
                return;
            }
        };
        let Some(room) = self.data.rooms.iter().find(|r| r.id == group) else {
            if self.virtual_group.take().is_some() {
                self.group_viewport_owner_generation = Id::new_v4();
            }
            self.group_eager_map = None;
            return;
        };
        let latched = self
            .virtual_group
            .as_ref()
            .is_some_and(|t| t.group() == group);
        if (latched || room.messages.len() > VIRTUAL_GROUP_THRESHOLD)
            && let Some(frame) = GroupFrame::capture(self, room)
        {
            if let Some(timeline) = self.virtual_group.as_mut().filter(|t| t.group() == group) {
                timeline.sync(frame);
            } else {
                let (old_index, old_offset) = self.group_find_scroll.logical_scroll_top();
                let anchor = self
                    .group_eager_map
                    .as_ref()
                    .and_then(|map| frame.map.anchor_after_change(map, old_index))
                    .map(|item_ix| ListOffset {
                        item_ix,
                        // Eager reports child position relative to the viewport;
                        // virtual expects positive pixels into the item.
                        offset_in_item: (-old_offset).max(px(0.)),
                    });
                self.group_viewport_owner_generation = Id::new_v4();
                self.virtual_group = Some(GroupTimeline::new(
                    frame,
                    anchor,
                    self.group_eager_follow && request.is_none(),
                ));
            }
            self.group_eager_map = None;
            if let (Some(timeline), Some(request)) = (self.virtual_group.as_ref(), request) {
                self.group_eager_follow = false;
                timeline.reveal(request.message);
            }
        } else {
            // Small or invalid/ambiguous groups keep the exact eager layout.
            // Do not hide existing history when a conflicting owner needs repair.
            if let Some(old) = self.virtual_group.take() {
                self.group_viewport_owner_generation = Id::new_v4();
                self.group_eager_follow = old.state.is_following_tail();
            }
            let next_map = self.eager_group_map(room);
            let changed = self.group_eager_map != next_map;
            self.group_eager_map = next_map;
            if let Some(request) = request {
                let public_position = self
                    .group_eager_map
                    .as_ref()
                    .and_then(|map| map.public_position(request.message));
                if let Some(index) = public_position {
                    self.group_eager_follow = false;
                    self.group_find_scroll.scroll_to_item(index);
                }
            } else if changed
                && self.group_eager_follow
                && self.group_eager_map.is_some()
                && !room.messages.is_empty()
            {
                self.group_find_scroll.scroll_to_bottom();
            }
        }
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod follow_tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use std::cell::RefCell;
    #[::core::prelude::v1::test]
    fn native_group_latest_follow_short_virtual_and_threshold() {
        for (count, cross_away) in [
            (40, false),
            (600, false),
            (VIRTUAL_GROUP_THRESHOLD, true),
            (VIRTUAL_GROUP_THRESHOLD, false),
        ] {
            std::thread::Builder::new()
                .name(format!("group-follow-{count}-{cross_away}"))
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise(count, cross_away))
                .unwrap()
                .join()
                .unwrap();
        }
    }
    fn fixture_row(n: usize) -> Message {
        Message::new(
            Role::System,
            format!("Synthetic public group row {n}"),
            None,
            Delivery::Accepted,
        )
        .unwrap()
    }
    fn exercise(count: usize, cross_away: bool) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let path = store.path().to_owned();
        let mut data = Snapshot::default();
        let account = Account::new(
            "Synthetic group member",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let member = account.id;
        data.add_account(account).unwrap();
        let group = data
            .create_owned_room("Synthetic latest group", vec![member], RoomMode::Manual)
            .unwrap();
        for n in 0..count {
            data.rooms[0].messages.push(fixture_row(n));
        }
        let first = data.rooms[0].messages[0].id;
        let last = data.rooms[0].messages[count - 1].id;
        store.save(&data).unwrap();
        let baseline = std::fs::read(&path).unwrap();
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
                        size: size(px(1440.), px(900.)),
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
        let window = app.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        let row = |id: Id| SharedString::from(format!("chat-message-{id}"));
        let top = |v: &View| {
            v.virtual_group
                .as_ref()
                .and_then(GroupTimeline::top_key)
                .or_else(|| {
                    v.group_eager_map
                        .as_ref()?
                        .keys()
                        .get(v.group_find_scroll.logical_scroll_top().0)
                        .copied()
                })
        };
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.navigate(Selection::Room(group), w, cx);
                v.set_group_watch(None);
                cx.notify();
            });
            w.render_frame(cx);
            assert!(view.read(cx).group_is_following(group));
            assert!(w.find(row(last)).visible());
            assert!(w.try_find("group-jump-latest").is_none());
        })
        .unwrap();
        app.run_until_parked();
        if count == 40 {
            let before = app.update(|cx| EagerLayout::capture(&view.read(cx).group_find_scroll));
            app.update_window(window, |_, w, cx| {
                view.update(cx, |v, cx| {
                    let row = v.data.rooms[0].messages.last_mut().unwrap();
                    assert_eq!(row.id, last);
                    row.text
                        .push_str(&"\nSame identity, growing visible content".repeat(20));
                    cx.notify();
                });
                w.render_frame(cx);
            })
            .unwrap();
            app.run_until_parked();
            let grown = app
                .update_window(window, |_, w, cx| {
                    w.render_frame(cx);
                    let v = view.read(cx);
                    assert!(v.virtual_group.is_none() && v.group_is_following(group));
                    let measured = EagerLayout::capture(&v.group_find_scroll);
                    assert!(measured.extent > before.extent + NEAR_TAIL);
                    assert!(measured.extent + v.group_find_scroll.offset().y <= px(1.));
                    assert!(w.find(row(last)).visible());
                    assert!(w.try_find("group-jump-latest").is_none());
                    measured
                })
                .unwrap();
            app.update_window(window, |_, w, cx| {
                // Headless platform resize records bounds; invoke the public
                // bounds-changed test seam just as a compositor callback would.
                w.resize(size(px(1024.), px(768.)));
                w.bounds_changed(cx);
                w.render_frame(cx);
            })
            .unwrap();
            app.run_until_parked();
            app.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                assert_eq!(w.viewport_size(), size(px(1024.), px(768.)));
                let v = view.read(cx);
                let measured = EagerLayout::capture(&v.group_find_scroll);
                assert_ne!(measured.viewport, grown.viewport);
                assert!(v.group_is_following(group));
                assert!(measured.extent + v.group_find_scroll.offset().y <= px(1.));
                assert!(w.find(row(last)).visible());
            })
            .unwrap();
        }
        // Crossing the eager threshold while still following should keep the
        // appended latest row visible in the new virtual viewport.
        if count == VIRTUAL_GROUP_THRESHOLD && !cross_away {
            let new = app
                .update_window(window, |_, w, cx| {
                    let id = view.update(cx, |v, cx| {
                        let message = fixture_row(count);
                        let id = message.id;
                        v.data.rooms[0].messages.push(message);
                        cx.notify();
                        id
                    });
                    w.render_frame(cx);
                    id
                })
                .unwrap();
            app.run_until_parked();
            app.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                assert!(view.read(cx).virtual_group.is_some());
                assert!(view.read(cx).group_is_following(group));
                assert!(w.find(row(new)).visible());
            })
            .unwrap();
        }
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.scroll("messages", ScrollDelta::Pixels(point(px(0.), px(560.))), cx);
        })
        .unwrap();
        app.run_until_parked();
        // Cross the threshold while partway through an actual eager row.
        // ScrollHandle reports a negative child-to-viewport distance, unlike
        // ListState's positive pixels-into-item offset.
        let transition_offset = if count == VIRTUAL_GROUP_THRESHOLD && cross_away {
            app.update_window(window, |_, w, cx| {
                view.update(cx, |v, cx| {
                    assert!(v.virtual_group.is_none());
                    assert!(!v.group_is_following(group));
                    v.group_find_scroll.scroll_to_top_of_item(120);
                    cx.notify();
                });
                w.render_frame(cx);
                view.update(cx, |v, cx| {
                    let p = v.group_find_scroll.offset();
                    v.group_find_scroll.set_offset(point(p.x, p.y - px(7.)));
                    cx.notify();
                });
                w.render_frame(cx);
            })
            .unwrap();
            app.run_until_parked();
            Some(
                app.update_window(window, |_, w, cx| {
                    w.render_frame(cx);
                    let (index, distance) = view.read(cx).group_find_scroll.logical_scroll_top();
                    assert_eq!(index, 120);
                    assert!(distance < px(0.));
                    -distance
                })
                .unwrap(),
            )
        } else {
            None
        };
        let anchor = app
            .update_window(window, |_, w, cx| {
                w.render_frame(cx);
                assert!(!view.read(cx).group_is_following(group));
                assert!(w.find("group-jump-latest").visible());
                top(view.read(cx)).unwrap()
            })
            .unwrap();
        if count == 40 {
            let before = app.update(|cx| view.read(cx).group_find_scroll.offset().y);
            app.update_window(window, |_, w, cx| {
                view.update(cx, |v, cx| {
                    v.data.rooms[0]
                        .messages
                        .last_mut()
                        .unwrap()
                        .text
                        .push_str(&"\nMore local content".repeat(12));
                    cx.notify();
                });
                w.render_frame(cx);
            })
            .unwrap();
            app.run_until_parked();
            app.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                assert!(!view.read(cx).group_is_following(group));
                assert_eq!(view.read(cx).group_find_scroll.offset().y, before);
                assert!(w.find("group-jump-latest").visible());
                assert_eq!(top(view.read(cx)), Some(anchor));
            })
            .unwrap();
        }
        let new = app
            .update_window(window, |_, w, cx| {
                let id = view.update(cx, |v, cx| {
                    let message = fixture_row(count + 1);
                    let id = message.id;
                    v.data.rooms[0].messages.push(message);
                    cx.notify();
                    id
                });
                w.render_frame(cx);
                id
            })
            .unwrap();
        app.run_until_parked();
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert!(!view.read(cx).group_is_following(group));
            assert_eq!(top(view.read(cx)), Some(anchor));
            if count >= VIRTUAL_GROUP_THRESHOLD {
                assert!(view.read(cx).virtual_group.is_some());
            }
            if let Some(expected) = transition_offset {
                let actual = view
                    .read(cx)
                    .virtual_group
                    .as_ref()
                    .unwrap()
                    .state
                    .logical_scroll_top()
                    .offset_in_item;
                assert_eq!(actual, expected, "eager-to-virtual group intra-row offset");
            }
            assert!(w.find("group-jump-latest").visible());
            w.click("group-jump-latest", cx);
            w.render_frame(cx);
            assert!(view.read(cx).group_is_following(group));
            assert!(w.find(row(new)).visible());
        })
        .unwrap();
        app.run_until_parked();
        let next = app
            .update_window(window, |_, w, cx| {
                let id = view.update(cx, |v, cx| {
                    let message = fixture_row(count + 2);
                    let id = message.id;
                    v.data.rooms[0].messages.push(message);
                    cx.notify();
                    id
                });
                w.render_frame(cx);
                id
            })
            .unwrap();
        app.run_until_parked();
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.find(row(next)).visible());
            let old = GroupLatestPin::capture(view.read(cx), group).unwrap();
            view.update(cx, |v, cx| {
                v.request_group_reveal(group, first, GroupReveal::Goal);
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.find(row(first)).visible());
            assert!(!view.read(cx).group_is_following(group));
            view.update(cx, |v, cx| assert!(!v.jump_group_latest(&old, w, cx)));
            assert!(w.find("group-jump-latest").visible());
            // Find and Goal reveal public rows only; neither changes account,
            // credentials, history, unread marker or group dispatch state.
            let v = view.read(cx);
            assert!(v.selection == Selection::Room(group));
            assert!(v.credentials.is_empty() && v.busy.is_empty() && v.group_watch.is_none());
            assert!(v.data.require_group_owner(group, member).is_ok());
        })
        .unwrap();
        assert_eq!(std::fs::read(path).unwrap(), baseline);
    }
}
