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

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use conclave::{
        local_drafts::RoutePin,
        room_notes::{RoomNoteReview, RoomNoteScope},
    };
    use gpui_kit::{
        component::{Theme, ThemeMode},
        test::TestWindowExt,
    };
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn native_empty_archive_removal_review_and_blocked_records() {
        std::thread::Builder::new()
            .name("empty-room-removal".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise)
            .unwrap()
            .join()
            .unwrap();
    }
    fn exercise() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut a = Account::new(
            "Former member",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        a.remote_profile = Some("synthetic-profile".into());
        a.remote_room = Some("synthetic-room".into());
        let member = a.id;
        data.add_account(a).unwrap();
        let target = data
            .create_owned_room("Empty archive", vec![member], RoomMode::Manual)
            .unwrap();
        // Capture a purely local former draft before release. It is later
        // quarantined but still prevents deleting its exact group archive.
        let mut private_keys = Credentials::default();
        private_keys
            .set(member, "synthetic-not-a-provider-key".into())
            .unwrap();
        let draft_pin =
            RoutePin::capture(&data, &private_keys, DraftTarget::Group(target)).unwrap();
        drop(private_keys);
        data.append(
            member,
            Message::new(
                Role::Assistant,
                "Retained DM".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
        data.remove_owned_member(target, member).unwrap();
        let used = data
            .create_owned_room("Used archive", vec![member], RoomMode::Manual)
            .unwrap();
        data.rooms
            .iter_mut()
            .find(|r| r.id == used)
            .unwrap()
            .messages
            .push(
                Message::new(
                    Role::User,
                    "Retained group record".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            );
        data.remove_owned_member(used, member).unwrap();
        let notes = data
            .create_owned_room("Notes archive", vec![member], RoomMode::Manual)
            .unwrap();
        data.remove_owned_member(notes, member).unwrap();
        let scope = RoomNoteScope::capture(&data, notes).unwrap();
        let note = RoomNoteReview::prepare(&data, &scope, Some("Local fixture note")).unwrap();
        store.save_room_note(&mut data, &note).unwrap();
        let scope = RoomNoteScope::capture(&data, notes).unwrap();
        let note = RoomNoteReview::prepare(&data, &scope, None).unwrap();
        store.save_room_note(&mut data, &note).unwrap();
        let other = Account::new(
            "Other member",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let other_member = other.id;
        data.add_account(other).unwrap();
        let other = data
            .create_owned_room("Empty archive", vec![other_member], RoomMode::Manual)
            .unwrap();
        data.set_room_pinned(other, false, true).unwrap();
        store.save(&data).unwrap();
        let baseline = std::fs::read(&path).unwrap();
        let mut expected = serde_json::to_value(&data).unwrap();
        expected["rooms"]
            .as_array_mut()
            .unwrap()
            .retain(|r| r["id"] != serde_json::json!(target));
        let cell = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = cell.clone();
        let mut cx = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(gpui_kit::init);
        cx.update(|cx| Theme::change(ThemeMode::Light, None, cx));
        let opening = cx.update(move |cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: size(px(1024.), px(768.)),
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
        cx.run_until_parked();
        let window = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = cell.borrow_mut().take().unwrap();
        // Actual sidebar and stop-observation actions. Empty groups have no
        // live member but still own the selected group's UI polling timer.
        let select = |cx: &mut gpui_kit::HeadlessAppContext, id: Id| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                w.click(SharedString::from(format!("room-{id}")), app);
                if !view.read(app).inspector {
                    w.click("toggle-inspector", app);
                }
                w.render_frame(app);
                if view.read(app).group_watch.is_some() {
                    crate::open_inspector_section(w, "room-dispatch-section", app);
                    crate::reveal_inspector_section(w, "observe-group", app);
                    w.click("observe-group", app);
                }
                assert!(view.read(app).group_watch.is_none());
                crate::reveal_inspector_section(w, "remove-empty-room", app);
                assert!(w.find("remove-empty-room").visible());
            })
            .unwrap();
            cx.run_until_parked();
        };
        for (id, reason) in [
            (
                used,
                "group must be archived with no retained local records",
            ),
            (notes, "group has a local note record"),
        ] {
            select(&mut cx, id);
            cx.update_window(window, |_, w, app| {
                assert_eq!(w.find("remove-empty-room").disabled(), Some(true));
                assert!(
                    view.read(app)
                        .empty_room_removal_reason(id, app)
                        .unwrap()
                        .contains(reason)
                );
                view.update(app, |v, cx| v.open_empty_room_removal(id, w, cx));
                assert!(view.read(app).room_remove_empty_dialog.is_none());
                assert_eq!(std::fs::read(&path).unwrap(), baseline);
            })
            .unwrap();
        }
        select(&mut cx, target);
        cx.update_window(window, |_, w, app| {
            let draft = view.update(app, |v, cx| {
                let id = v
                    .kept_drafts
                    .keep(draft_pin, "Quarantined former group draft".into())
                    .unwrap();
                v.kept_drafts.reconcile(&v.data, &v.credentials);
                assert!(v.kept_drafts.entries()[0].quarantined());
                cx.notify();
                id
            });
            w.render_frame(app);
            assert_eq!(w.find("remove-empty-room").disabled(), Some(true));
            assert!(
                view.read(app)
                    .empty_room_removal_reason(target, app)
                    .unwrap()
                    .contains("draft")
            );
            view.update(app, |v, cx| {
                v.kept_drafts.discard(draft).unwrap();
                v.busy.insert(target, Arc::new(AtomicBool::new(true)));
                cx.notify();
            });
            w.render_frame(app);
            assert_eq!(w.find("remove-empty-room").disabled(), Some(true));
            assert!(
                view.read(app)
                    .empty_room_removal_reason(target, app)
                    .unwrap()
                    .contains("leases")
            );
            view.update(app, |v, cx| {
                v.busy.remove(&target);
                cx.notify();
            });
            w.render_frame(app);
            assert_ne!(w.find("remove-empty-room").disabled(), Some(true));
            crate::reveal_inspector_section(w, "remove-empty-room", app);
            w.click("remove-empty-room", app);
        })
        .unwrap();
        cx.run_until_parked();
        let stale = cx
            .update_window(window, |_, w, app| {
                w.render_frame(app);
                assert!(w.find("remove-empty-room-confirm").visible());
                let d = view.read(app).room_remove_empty_dialog.as_ref().unwrap();
                assert_eq!(d.review.summary().room, target);
                assert_eq!(d.review.summary().messages, 0);
                let old = (d.handle, d.review.id());
                w.click("remove-empty-room-cancel", app);
                assert!(view.read(app).room_remove_empty_dialog.is_none());
                assert_eq!(std::fs::read(&path).unwrap(), baseline);
                old
            })
            .unwrap();
        cx.advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            crate::reveal_inspector_section(w, "remove-empty-room", app);
            w.click("remove-empty-room", app);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                let d = v.room_remove_empty_dialog.as_ref().unwrap();
                assert_ne!(d.review.id(), stale.1);
                v.confirm_empty_room_removal(stale.0, stale.1, w, cx);
                assert!(v.room_remove_empty_dialog.is_some());
            });
            assert_eq!(std::fs::read(&path).unwrap(), baseline);
            w.render_frame(app);
            assert_ne!(w.find("remove-empty-room-confirm").disabled(), Some(true));
            w.click("remove-empty-room-confirm", app);
            let v = view.read(app);
            assert!(v.room_remove_empty_dialog.is_none());
            assert!(v.selection == Selection::Workspace);
            assert_eq!(serde_json::to_value(&v.data).unwrap(), expected);
            assert_eq!(
                serde_json::to_value(v.store.load().unwrap()).unwrap(),
                expected
            );
            assert_eq!(v.data.messages(member)[0].text, "Retained DM");
            assert!(v.data.require_direct_owner(member).is_ok());
            assert!(v.data.is_room_pinned(other));
            assert!(v.credentials.is_empty() && v.busy.is_empty());
        })
        .unwrap();
        cx.run_until_parked();
    }
}
