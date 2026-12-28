//! Local group room overview; the group transcript is the only preview source.
use super::*;
use conclave::room::MemberEpoch;
use conclave::workspace_status::{Status, Target, WorkspaceStatus};
use gpui_kit::component::WindowExt as _;

const PREVIEW_CHARS: usize = 120;

#[derive(Clone, PartialEq, Eq)]
pub(super) struct RoomCardPin {
    room: Id,
    name: String,
    members: Vec<Id>,
    epochs: BTreeMap<Id, MemberEpoch>,
    mode: RoomMode,
    conflict: bool,
    generation: Id,
    settings_generation: Id,
}

fn conflict(data: &Snapshot, room: &conclave::Room) -> bool {
    room.members
        .iter()
        .any(|member| data.require_group_owner(room.id, *member).is_err())
}
fn room_status(room: &conclave::Room, status: Option<&Status>, conflict: bool) -> String {
    if room.members.is_empty() {
        "Archived".into()
    } else if conflict {
        "Ownership conflict".into()
    } else if room.paused.is_some() {
        if room.queue.is_empty() {
            "Paused".into()
        } else {
            format!("Paused · {} queued", room.queue.len())
        }
    } else if room.active.is_some() {
        "Active local turn".into()
    } else if !room.queue.is_empty() {
        format!("{} queued", room.queue.len())
    } else if status.is_some_and(|s| s.local_workers > 0) {
        "Local worker".into()
    } else {
        "Idle".into()
    }
}

/// Bound the visible snippet without copying a full transcript or interpreting
/// Markdown. No retained member conversation is consulted, even for an empty room.
fn room_preview(data: &Snapshot, room: &conclave::Room) -> (String, bool) {
    let Some(message) = room.messages.last() else {
        return ("No group messages".into(), false);
    };
    if conclave::export::is_remote_deleted(
        data,
        conclave::export_html::TranscriptTarget::Group(room.id),
        message,
    ) {
        return (conclave::export::REMOTE_DELETED_NOTICE.into(), false);
    }
    let is_final = message.role == Role::Assistant
        && message.delivery == Delivery::Accepted
        && message.final_deliverable;
    let text = conclave::artifact_gallery::group_reply_text(message);
    let prefix = if message.role == Role::User {
        "You: "
    } else {
        ""
    };
    let mut snippet = String::from(prefix);
    let mut count = prefix.chars().count();
    let mut pending_space = false;
    for ch in text.chars() {
        if ch.is_whitespace() || ch.is_control() {
            pending_space = !snippet.is_empty();
            continue;
        }
        // Same protection as the existing sidebar preview: do not display
        // untrusted directional control sequences in a short title-like row.
        if matches!(ch,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        {
            continue;
        }
        if count + usize::from(pending_space) >= PREVIEW_CHARS {
            snippet.push('…');
            break;
        }
        if pending_space {
            snippet.push(' ');
            count += 1;
            pending_space = false;
        }
        snippet.push(ch);
        count += 1;
    }
    if snippet.trim() == prefix.trim() {
        snippet = "No group text".into();
    }
    (snippet, is_final)
}

impl View {
    pub(super) fn workspace_room_pin(&self, room: &conclave::Room) -> RoomCardPin {
        RoomCardPin {
            room: room.id,
            name: room.name.clone(),
            members: room.members.clone(),
            epochs: room.member_epochs.clone(),
            mode: room.mode,
            conflict: conflict(&self.data, room),
            generation: self.direct_scroll_generation,
            settings_generation: self.app_settings_scope_generation,
        }
    }
    pub(super) fn open_workspace_room(
        &mut self,
        pin: &RoomCardPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.artifact_route_ok()
            || self.workspace_artifacts
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
        {
            return;
        }
        let mut matches = self.data.rooms.iter().filter(|room| room.id == pin.room);
        let current = matches
            .next()
            .is_some_and(|room| self.workspace_room_pin(room) == *pin);
        if !current || matches.next().is_some() {
            self.status = "Group changed; select its current Workspace card.".into();
            cx.notify();
            return;
        }
        // The ordinary navigation owner still checks all unsent drafts and
        // scopes. This card never creates, resumes or dispatches a group turn.
        self.navigate(Selection::Room(pin.room), w, cx);
    }
    pub(super) fn workspace_rooms_card(
        &self,
        summary: &WorkspaceStatus,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let total = self.data.rooms.len();
        let archived = self
            .data
            .rooms
            .iter()
            .filter(|room| room.members.is_empty())
            .count();
        let muted = cx.theme().muted_foreground;
        v_flex()
            .id("workspace-rooms")
            .gap_1()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Group rooms"),
                    )
                    .when(total > 0, |header| {
                        header.child(
                            div()
                                .text_xs()
                                .text_color(muted)
                                .child(format!("{total} local · {archived} archived")),
                        )
                    }),
            )
            .when(total == 0, |section| {
                section.child(
                    div()
                        .text_xs()
                        .text_color(muted)
                        .child("No group rooms yet."),
                )
            })
            .children(self.data.rooms.iter().map(|room| {
                let pin = self.workspace_room_pin(room);
                let id = room.id;
                let status =
                    room_status(room, summary.routes.get(&Target::Group(id)), pin.conflict);
                let (preview, final_row) = room_preview(&self.data, room);
                let count = room.members.len();
                let chips = format!(
                    "{count} member{} · {status}{}",
                    if count == 1 { "" } else { "s" },
                    if final_row {
                        " · Final deliverable"
                    } else {
                        ""
                    }
                );
                Button::new(SharedString::from(format!("workspace-room-{id}")))
                    .outline()
                    .w_full()
                    .min_w_0()
                    .h(rems(4.5))
                    .accessibility_label(self.group_unread_workspace_label(room, &chips))
                    .accessibility_id(format!("conclave.workspace.room.{id}"))
                    .child(
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .items_center()
                            .gap_2()
                            .child(div().flex_shrink_0().child(self.pinned_room_avatar(
                                room,
                                px(34.),
                                px(23.),
                            )))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .items_start()
                                    .gap_0()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::MEDIUM)
                                            .truncate()
                                            .child(room.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .truncate()
                                            .child(preview.clone().test_text(preview)),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .truncate()
                                            .child(chips.clone().test_text(chips)),
                                    ),
                            )
                            .when_some(self.group_unread_summary(id), |row, summary| {
                                row.child(self.group_unread_tag(id, summary, true))
                            }),
                    )
                    .on_click(
                        cx.listener(move |this, _, w, cx| this.open_workspace_room(&pin, w, cx)),
                    )
            }))
            .test_support()
    }
}
