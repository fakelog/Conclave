//! Long group transcript viewport. Owns only typed item identities, digest
//! revisions, coordinates, and GPUI ListState; no retained/private message
//! clone or model snapshot is retained by a layout callback.
use super::*;
use conclave::{
    artifact_gallery::{GroupAttachmentFrameIndex, GroupReplyScope},
    group_timeline::{GroupItemKey, GroupItemMap, VIRTUAL_GROUP_THRESHOLD},
};
use gpui_kit::{FollowMode, ListAlignment, ListState, list};
use group_transcript_rows::{GroupAttachmentIndex, GroupPublicPaint, GroupRowActions};
use std::rc::Rc;

#[derive(Clone, Copy)]
pub(super) enum GroupReveal {
    Find(Id),
    Goal,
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
            && match self.cause {
                GroupReveal::Find(session) => view.group_find_current_session(self.room, session),
                GroupReveal::Goal => view.workbench_page == WorkbenchPage::Chat,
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
    },
}

struct GroupFrame {
    id: Id,
    map: GroupItemMap,
    public_start: usize,
    shapes: Vec<ItemShape>,
    environment: [u8; 32],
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
            shapes.push(ItemShape::Public {
                revision: direct_copy::revision(row)?,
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
            environment,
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
    fn new(frame: GroupFrame, anchor: Option<ListOffset>) -> Self {
        let state = ListState::new(frame.map.keys().len(), ListAlignment::Top, px(400.));
        // Match the old group ScrollHandle: no automatically followed tail.
        state.set_follow_mode(FollowMode::Normal);
        if let Some(anchor) = anchor {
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
            self.state.scroll_to_reveal_item(index);
        }
    }
    fn sync(&mut self, next: GroupFrame) {
        let old = &self.frame;
        let offset = self.state.logical_scroll_top();
        let old_key = old.map.keys().get(offset.item_ix).copied();
        let old_len = old.map.keys().len();
        let next_len = next.map.keys().len();
        let same_environment = old.environment == next.environment;
        let same_shape = |old_i: usize, new_i: usize| {
            same_environment && old.shapes.get(old_i) == next.shapes.get(new_i)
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
            if let Some(index) = next.map.anchor_after_change(&old.map, offset.item_ix) {
                let keep_offset = old_key == next.map.keys().get(index).copied()
                    && same_shape(offset.item_ix, index);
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
    #[cfg(test)]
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

impl View {
    pub(super) fn request_group_reveal(&mut self, room: Id, message: Id, cause: GroupReveal) {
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
            Selection::Room(id)
                if !self.app_settings_open && !self.room_creating && !self.group_management =>
            {
                id
            }
            _ => {
                self.virtual_group = None;
                self.group_eager_map = None;
                return;
            }
        };
        let Some(room) = self.data.rooms.iter().find(|r| r.id == group) else {
            self.virtual_group = None;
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
                        offset_in_item: old_offset,
                    });
                self.virtual_group = Some(GroupTimeline::new(frame, anchor));
            }
            self.group_eager_map = None;
            if let (Some(timeline), Some(request)) = (self.virtual_group.as_ref(), request) {
                timeline.reveal(request.message);
            }
        } else {
            // Small or invalid/ambiguous groups keep the exact eager layout.
            // Do not hide existing history when a conflicting owner needs repair.
            self.virtual_group = None;
            self.group_eager_map = self.eager_group_map(room);
            if let Some(request) = request {
                let public_position = self
                    .group_eager_map
                    .as_ref()
                    .and_then(|map| map.public_position(request.message));
                if let Some(index) = public_position {
                    self.group_find_scroll.scroll_to_item(index);
                }
            }
        }
    }
}
