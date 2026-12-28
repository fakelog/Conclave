//! Explicit local removal of a group archive with no retained records.
//! No transcript clearing, membership changes, files or remote operations.
use super::*;
use conclave::{local_drafts::DraftTarget, room_remove_empty::ArchivedEmptyRoomRemovalReview};
use gpui_kit::component::{WindowExt as _, dialog::DialogId};

pub(super) struct RemoveEmptyRoomDialog {
    handle: DialogId,
    review: ArchivedEmptyRoomRemovalReview,
}
impl View {
    fn empty_room_removal_route(&self, id: Id) -> bool {
        self.room_caps_route_ok(id)
            && self.inspector
            && self.workbench_page == WorkbenchPage::Chat
            && self.saved_document.is_none()
            && self.room_notes_dialog.is_none()
            && self.room_move_dialog.is_none()
            && self.room_caps_dialog.is_none()
            && self.room_rename_dialog.is_none()
            && self.group_final_dialog.is_none()
            && self.dot_watch.is_none()
            && self.dot_live.is_none()
    }
    fn empty_room_draft_rooms(&self, id: Id, cx: &App) -> BTreeSet<Id> {
        let mut rooms: BTreeSet<_> = self
            .kept_drafts
            .entries()
            .iter()
            .filter_map(|d| match d.pin().target() {
                DraftTarget::Group(room) => Some(room),
                _ => None,
            })
            .collect();
        if let Some((pin, _)) = &self.restored_draft
            && let DraftTarget::Group(room) = pin.target()
        {
            rooms.insert(room);
        }
        if self.selection == Selection::Room(id)
            && (self.app_settings_has_draft(cx)
                || self.attachment_draft_pending(cx)
                || self
                    .group_recipients
                    .as_ref()
                    .is_some_and(|r| r.room == id && !r.selected.is_empty()))
        {
            rooms.insert(id);
        }
        rooms
    }
    fn empty_room_removal_reason(&self, id: Id, cx: &App) -> Option<String> {
        if !self.empty_room_removal_route(id) {
            return Some(
                "Return to this group's Overview and finish other reviews or observations first."
                    .into(),
            );
        }
        let drafts = self.empty_room_draft_rooms(id, cx);
        if drafts.contains(&id) {
            return Some(
                "Copy or explicitly discard this group's current or kept draft first.".into(),
            );
        }
        let busy = self.room_caps_busy_ids();
        if busy.contains(&id) {
            return Some("Wait for all group work and observation leases to finish.".into());
        }
        ArchivedEmptyRoomRemovalReview::availability(&self.data, id, &busy, &drafts)
            .err()
            .map(|e| format!("Removal unavailable: {e}."))
    }
    pub(super) fn empty_room_removal_panel(
        &self,
        id: Id,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        use gpui_kit::component::ActiveTheme as _;
        let reason = self.empty_room_removal_reason(id, cx);
        self.inspector_card("empty-room-removal-card", cx)
            .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).child("Actions"))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Remove only an archived empty group with no retained local records. This never deletes another conversation or contacts a provider."))
            .when_some(reason.clone(), |p, reason| p.child(div().text_xs().text_color(cx.theme().muted_foreground).child(reason.clone().test_text(reason))))
            .child(Button::new("remove-empty-room").small().danger().label("Remove archived empty group")
                .disabled(reason.is_some()).tooltip(reason.unwrap_or_else(|| "Review removal of this one local group".into()))
                .on_click(cx.listener(move |v, _, w, cx| v.open_empty_room_removal(id, w, cx))))
    }
    fn open_empty_room_removal(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if self.room_remove_empty_dialog.is_some()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
        {
            return;
        }
        if let Some(reason) = self.empty_room_removal_reason(id, cx) {
            self.status = reason;
            cx.notify();
            return;
        }
        let review = match ArchivedEmptyRoomRemovalReview::prepare(
            &self.data,
            id,
            &self.room_caps_busy_ids(),
            &self.empty_room_draft_rooms(id, cx),
        ) {
            Ok(review) => review,
            Err(e) => {
                self.status = format!("Group removal unavailable: {e}.");
                cx.notify();
                return;
            }
        };
        let review_id = review.id();
        let summary = review.summary();
        let title = format!("Remove archived group \"{}\"?", summary.name);
        let description = format!(
            "Local group {}. {} members, {} messages, {} forward and {} projection records, {} pending turns, {} note records; not pinned. Only this empty local group record is removed. Direct conversations and other groups, credentials, local files and provider data are unchanged. This action cannot be undone.",
            summary.room,
            summary.members,
            summary.messages,
            summary.forward_records,
            summary.projection_records,
            summary.pending_turns,
            summary.note_records
        );
        let weak = cx.weak_entity();
        let opening = std::rc::Rc::new(std::cell::Cell::new(None));
        let close_id = opening.clone();
        let handle = w.open_alert_dialog(cx, move |dialog, _, app| {
            let Some(handle) = close_id.get() else {
                return dialog;
            };
            let available = weak.upgrade().is_some_and(|entity| {
                entity
                    .read(app)
                    .empty_room_review_display_current(handle, review_id, app)
            });
            let cancel = weak.clone();
            let confirm = weak.clone();
            let on_close = weak.clone();
            dialog
                .title(title.clone())
                .description(description.clone())
                .footer(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("remove-empty-room-cancel")
                                .label("Cancel")
                                .on_click(move |_, w, app| {
                                    let _ = cancel.update(app, |v, cx| {
                                        v.close_empty_room_removal_handle(handle, w, cx)
                                    });
                                }),
                        )
                        .child(
                            Button::new("remove-empty-room-confirm")
                                .danger()
                                .label("Remove local group")
                                .disabled(!available)
                                .on_click(move |_, w, app| {
                                    let _ = confirm.update(app, |v, cx| {
                                        v.confirm_empty_room_removal(handle, review_id, w, cx)
                                    });
                                }),
                        ),
                )
                .on_close(move |_, _, app| {
                    let _ = on_close.update(app, |v, cx| {
                        if v.room_remove_empty_dialog
                            .as_ref()
                            .is_some_and(|d| d.handle == handle)
                        {
                            v.room_remove_empty_dialog = None;
                            cx.notify();
                        }
                    });
                })
        });
        opening.set(Some(handle));
        self.room_remove_empty_dialog = Some(RemoveEmptyRoomDialog { handle, review });
        cx.notify();
    }
    fn empty_room_review_display_current(&self, handle: DialogId, review_id: Id, cx: &App) -> bool {
        self.room_remove_empty_dialog.as_ref().is_some_and(|d| {
            let id = d.review.summary().room;
            d.handle == handle
                && d.review.id() == review_id
                && self.empty_room_removal_route(id)
                && d.review.display_current(
                    &self.data,
                    &self.room_caps_busy_ids(),
                    &self.empty_room_draft_rooms(id, cx),
                )
        })
    }
    fn close_empty_room_removal_handle(
        &mut self,
        handle: DialogId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .room_remove_empty_dialog
            .as_ref()
            .is_some_and(|d| d.handle == handle)
        {
            self.room_remove_empty_dialog = None;
            w.close_dialog_by_id(handle, cx);
            cx.notify();
        }
    }
    pub(super) fn close_empty_room_removal(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(handle) = self.room_remove_empty_dialog.as_ref().map(|d| d.handle) {
            self.close_empty_room_removal_handle(handle, w, cx);
        }
    }
    fn confirm_empty_room_removal(
        &mut self,
        handle: DialogId,
        review_id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.empty_room_review_display_current(handle, review_id, cx) {
            return;
        }
        let id = self
            .room_remove_empty_dialog
            .as_ref()
            .unwrap()
            .review
            .summary()
            .room;
        let busy = self.room_caps_busy_ids();
        let drafts = self.empty_room_draft_rooms(id, cx);
        let review = &self.room_remove_empty_dialog.as_ref().unwrap().review;
        let result =
            self.store
                .confirm_empty_room_removal(&mut self.data, review, &busy, &drafts, true);
        self.close_empty_room_removal_handle(handle, w, cx);
        match result {
            Ok(()) => {
                // Existing idle navigation clears only current view state;
                // no retained drafts, account history or credentials removed.
                self.navigate(Selection::Workspace, w, cx);
                self.status =
                    "Archived empty local group removed. Other conversations unchanged.".into();
            }
            Err(e) => {
                self.status = format!(
                    "Group removal not confirmed: {e}. Verify your workspace before retrying."
                )
            }
        }
        cx.notify();
    }
}
