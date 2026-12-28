//! Reviewed local withdrawal of one unclaimed group queue row.
use super::*;
use conclave::group_queue_removal::{GroupQueueRemovalPin, GroupQueueRemovalReview};
use gpui_kit::component::{WindowExt as _, dialog::DialogId};

#[derive(Clone, PartialEq, Eq)]
struct RowPin {
    core: GroupQueueRemovalPin,
    navigation: Id,
    settings: Id,
    context: Id,
}

pub(super) struct GroupQueueRemovalDialog {
    handle: DialogId,
    row: RowPin,
    review: GroupQueueRemovalReview,
}

impl View {
    fn group_queue_removal_route_ok(&self, room: Id) -> bool {
        self.room_caps_route_ok(room)
            && self.inspector
            && self.workbench_page == WorkbenchPage::Chat
            && self.room_dispatch_closed != Some(room)
            && self.room_note_prompt_dialog.is_none()
            && self.room_notes_dialog.is_none()
            && self.room_move_dialog.is_none()
            && self.room_caps_dialog.is_none()
            && self.room_rename_dialog.is_none()
            && self.group_final_dialog.is_none()
            && self.room_remove_empty_dialog.is_none()
            && self.group_queue_resume_dialog.is_none()
            && !self.group_text_reference_active()
    }

    fn group_queue_row_pin(&self, room: Id, turn: Id) -> Option<RowPin> {
        if !self.group_queue_removal_route_ok(room) {
            return None;
        }
        Some(RowPin {
            core: GroupQueueRemovalPin::capture(
                &self.data,
                &self.credentials,
                room,
                turn,
                &self.room_caps_busy_ids(),
            )
            .ok()?,
            navigation: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
            context: self.workspace_context_generation,
        })
    }

    pub(super) fn group_queue_remove_button(
        &self,
        room: Id,
        turn: Id,
        cx: &mut Context<Self>,
    ) -> Button {
        let pin = self.group_queue_row_pin(room, turn);
        let available = pin.is_some() && self.group_queue_removal_dialog.is_none();
        Button::new(SharedString::from(format!("group-queue-remove-{turn}")))
            .small()
            .ghost()
            .label("Remove")
            .accessibility_label("Remove unclaimed queued target")
            .disabled(!available)
            .tooltip(if available {
                "Review removal of this one queued target"
            } else {
                "Stop group observation and wait for all current claims and workers to finish"
            })
            .on_click(cx.listener(move |v, _, w, cx| {
                if let Some(pin) = pin.as_ref() {
                    v.open_group_queue_removal(pin, w, cx);
                }
            }))
    }

    fn open_group_queue_removal(&mut self, row: &RowPin, w: &mut Window, cx: &mut Context<Self>) {
        if self.group_queue_removal_dialog.is_some()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self
                .group_queue_row_pin(row.core.room(), row.core.turn())
                .as_ref()
                != Some(row)
        {
            return;
        }
        let review = match GroupQueueRemovalReview::prepare(
            row.core.clone(),
            &self.data,
            &self.credentials,
            &self.room_caps_busy_ids(),
        ) {
            Ok(review) => review,
            Err(e) => {
                self.status = format!("No queued target removed: {e}.");
                cx.notify();
                return;
            }
        };
        let review_id = review.id();
        let pin = review.pin();
        let title = format!("Remove queued target \"{}\"?", pin.account().name);
        let mut chars = pin.prompt().chars();
        let mut snippet: String = (&mut chars)
            .take(120)
            .map(|c| {
                if c.is_control() || c.is_whitespace() {
                    ' '
                } else {
                    c
                }
            })
            .collect();
        if chars.next().is_some() {
            snippet.push('…');
        }
        let description = format!(
            "Group: {}. Queued position {} of {}.\n{}\nOnly this unclaimed local target will be removed. Other queued targets, the shared prompt, pause state and all history stay unchanged. Nothing is sent or stopped remotely.",
            pin.room_name(),
            pin.position(),
            pin.count(),
            snippet,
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
                    .group_queue_removal_current(handle, review_id)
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
                            Button::new("group-queue-remove-cancel")
                                .label("Cancel")
                                .on_click(move |_, w, app| {
                                    let _ = cancel.update(app, |v, cx| {
                                        v.close_group_queue_removal_handle(handle, review_id, w, cx)
                                    });
                                }),
                        )
                        .child(
                            Button::new("group-queue-remove-confirm")
                                .danger()
                                .label("Remove queued target")
                                .disabled(!available)
                                .on_click(move |_, w, app| {
                                    let _ = confirm.update(app, |v, cx| {
                                        v.confirm_group_queue_removal(handle, review_id, w, cx)
                                    });
                                }),
                        ),
                )
                .on_close(move |_, _, app| {
                    let _ = on_close.update(app, |v, cx| {
                        if v.group_queue_removal_dialog
                            .as_ref()
                            .is_some_and(|d| d.handle == handle && d.review.id() == review_id)
                        {
                            v.group_queue_removal_dialog = None;
                            cx.notify();
                        }
                    });
                })
        });
        opening.set(Some(handle));
        self.group_queue_removal_dialog = Some(GroupQueueRemovalDialog {
            handle,
            row: row.clone(),
            review,
        });
        cx.notify();
    }

    fn group_queue_removal_current(&self, handle: DialogId, review_id: Id) -> bool {
        self.group_queue_removal_dialog.as_ref().is_some_and(|d| {
            d.handle == handle
                && d.review.id() == review_id
                && self
                    .group_queue_row_pin(d.row.core.room(), d.row.core.turn())
                    .as_ref()
                    == Some(&d.row)
        })
    }

    fn close_group_queue_removal_handle(
        &mut self,
        handle: DialogId,
        review_id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .group_queue_removal_dialog
            .as_ref()
            .is_some_and(|d| d.handle == handle && d.review.id() == review_id)
        {
            self.group_queue_removal_dialog = None;
            w.close_dialog_by_id(handle, cx);
            cx.notify();
        }
    }

    pub(super) fn close_group_queue_removal(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some((handle, review_id)) = self
            .group_queue_removal_dialog
            .as_ref()
            .map(|d| (d.handle, d.review.id()))
        {
            self.close_group_queue_removal_handle(handle, review_id, w, cx);
        }
    }

    fn confirm_group_queue_removal(
        &mut self,
        handle: DialogId,
        review_id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.group_queue_removal_current(handle, review_id) {
            return;
        }
        let busy = self.room_caps_busy_ids();
        let Some(dialog) = self.group_queue_removal_dialog.take() else {
            return;
        };
        self.status = match self.store.confirm_group_queue_removal(
            &mut self.data, &self.credentials, &dialog.review, review_id, &busy
        ) {
            Ok(()) => "One unclaimed queued target removed locally. Group history preserved; nothing sent.".into(),
            Err(e) => format!("No queued target removed: {e}."),
        };
        w.close_dialog_by_id(handle, cx);
        cx.notify();
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use conclave::PauseReason;
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, rc::Rc};

    fn reveal(w: &mut Window, id: SharedString, cx: &mut App) {
        for _ in 0..30 {
            let target = w.find(id.clone());
            let b = target.bounds();
            let pane = w.find("workbench-scroll").bounds();
            if target.visible()
                && b.origin.x >= pane.origin.x
                && b.origin.x + b.size.width <= pane.origin.x + pane.size.width
                && b.origin.y >= pane.origin.y
                && b.origin.y + b.size.height <= pane.origin.y + pane.size.height
            {
                return;
            }
            let dy = if b.origin.y < pane.origin.y {
                120.
            } else {
                -120.
            };
            w.scroll(
                "workbench-scroll",
                gpui_kit::ScrollDelta::Pixels(point(px(0.), px(dy))),
                cx,
            );
            w.render_frame(cx);
        }
        panic!("Cannot reveal exact queue control {id}");
    }

    #[::core::prelude::v1::test]
    fn native_group_remove_one_unclaimed_queue_target_review() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            std::thread::Builder::new()
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise(width, height))
                .unwrap()
                .join()
                .unwrap();
        }
    }

    fn exercise(width: f32, height: f32) {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::new(tmp.path().join("workspace.json"))
            .lock()
            .unwrap();
        let path = store.path().to_owned();
        let mut data = Snapshot::default();
        let mut members = Vec::new();
        for name in ["Alpha", "Beta"] {
            let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_room = Some(format!("room-{name}"));
            a.remote_profile = Some(format!("profile-{name}"));
            members.push(a.id);
            data.add_account(a).unwrap();
        }
        data.append(
            members[0],
            Message::new(
                Role::Assistant,
                "Private retained synthetic history".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
        let group = data
            .create_owned_room("Exact synthetic group", members.clone(), RoomMode::Manual)
            .unwrap();
        data.rooms[0]
            .submit("Exact public queue prompt Ω".into(), &members)
            .unwrap();
        data.rooms[0].paused = Some(PauseReason::ProviderError);
        let first = data.rooms[0].queue[0].id;
        let second = data.rooms[0].queue[1].id;
        let mut expected = data.clone();
        assert!(expected.rooms[0].queue.remove(1).is_some());
        store.save(&data).unwrap();
        let original = std::fs::read(&path).unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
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
                        size: size(px(width), px(height)),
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
        let view = slot.borrow_mut().take().unwrap();
        let row = SharedString::from(format!("group-queue-remove-{second}"));
        let sibling = SharedString::from(format!("group-queue-remove-{first}"));
        let (old_handle, old_review) = cx
            .update_window(window, |_, w, cx| {
                view.update(cx, |v, cx| {
                    v.navigate(Selection::Room(group), w, cx);
                    v.inspector = true;
                    assert!(v.group_watch.is_some() && v.credentials.is_empty());
                    cx.notify();
                });
                w.render_frame(cx);
                crate::open_inspector_section(w, "room-dispatch-section", cx);
                w.render_frame(cx);
                reveal(w, row.clone(), cx);
                assert_eq!(w.find(row.clone()).disabled(), Some(true));
                reveal(w, "observe-group".into(), cx);
                w.click("observe-group", cx);
                w.render_frame(cx);
                assert!(view.read(cx).group_watch.is_none());
                reveal(w, row.clone(), cx);
                assert_ne!(w.find(row.clone()).disabled(), Some(true));
                w.click(row.clone(), cx);
                w.render_frame(cx);
                let d = view.read(cx).group_queue_removal_dialog.as_ref().unwrap();
                assert_eq!(d.review.pin().turn(), second);
                assert_eq!(d.review.pin().account().id, members[1]);
                assert_eq!(d.review.pin().position(), 2);
                let old = (d.handle, d.review.id());
                assert_eq!(std::fs::read(&path).unwrap(), original);
                assert!(w.find("group-queue-remove-cancel").visible());
                w.click("group-queue-remove-cancel", cx);
                w.render_frame(cx);
                assert!(view.read(cx).group_queue_removal_dialog.is_none());
                assert_eq!(std::fs::read(&path).unwrap(), original);
                old
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            reveal(w, row.clone(), cx);
            w.click(row.clone(), cx);
            w.render_frame(cx);
            let d = view.read(cx).group_queue_removal_dialog.as_ref().unwrap();
            let current = (d.handle, d.review.id());
            assert_ne!(current.1, old_review);
            view.update(cx, |v, cx| {
                // Explicitly exercise expired painted callbacks without
                // substituting them for the real Cancel/Confirm clicks.
                v.confirm_group_queue_removal(old_handle, old_review, w, cx);
                v.close_group_queue_removal_handle(old_handle, old_review, w, cx);
                assert_eq!(
                    v.group_queue_removal_dialog.as_ref().unwrap().review.id(),
                    current.1
                );
                v.data.rooms[0].paused = Some(PauseReason::TurnLimit);
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(w.find("group-queue-remove-confirm").disabled(), Some(true));
            view.update(cx, |v, cx| {
                v.confirm_group_queue_removal(current.0, current.1, w, cx);
                assert_eq!(v.data.rooms[0].queue.len(), 2);
            });
            assert_eq!(std::fs::read(&path).unwrap(), original);
            w.click("group-queue-remove-cancel", cx);
            w.render_frame(cx);
            assert!(view.read(cx).group_queue_removal_dialog.is_none());
            view.update(cx, |v, cx| {
                v.data.rooms[0].paused = Some(PauseReason::ProviderError);
                cx.notify();
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            reveal(w, row.clone(), cx);
            w.click(row.clone(), cx);
            w.render_frame(cx);
            assert!(w.find("group-queue-remove-confirm").visible());
            assert_ne!(w.find("group-queue-remove-confirm").disabled(), Some(true));
            w.click("group-queue-remove-confirm", cx);
            w.render_frame(cx);
            let v = view.read(cx);
            assert!(v.group_queue_removal_dialog.is_none());
            assert!(
                v.credentials.is_empty()
                    && v.busy.is_empty()
                    && v.group_observation_leases.is_empty()
                    && v.group_watch.is_none()
            );
            assert_eq!(
                serde_json::to_vec(&v.data).unwrap(),
                serde_json::to_vec(&expected).unwrap()
            );
            let persisted: Snapshot =
                serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            assert_eq!(
                serde_json::to_vec(&persisted).unwrap(),
                serde_json::to_vec(&expected).unwrap()
            );
            assert!(w.try_find(row.clone()).is_none());
            reveal(w, sibling.clone(), cx);
            assert!(w.find(sibling.clone()).visible());
        })
        .unwrap();
    }
}
