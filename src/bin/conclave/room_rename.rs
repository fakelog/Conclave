//! Native group hero rename command; exact local title review only.
use super::*;
use conclave::{
    local_drafts::DraftTarget,
    room_caps_edit::RoomCapsScope,
    room_rename::{RoomRenameReview, normalize_room_name},
};
use gpui_kit::component::{ActiveTheme, WindowExt as _, dialog::DialogId, form::Field};

#[derive(Clone, PartialEq, Eq)]
struct ReviewedRename {
    change: RoomRenameReview,
    affected_drafts: Vec<Id>,
}

pub(super) struct RoomRenameDialog {
    handle: DialogId,
    scope: RoomCapsScope,
    input: Entity<InputState>,
    review: Option<ReviewedRename>,
    error: Option<String>,
}

impl View {
    fn room_rename_route_ok(&self, id: Id, cx: &App) -> bool {
        self.room_caps_route_ok(id)
            && self.room_caps_dialog.is_none()
            && self.group_final_dialog.is_none()
            && self.saved_document.is_none()
            && !self.app_settings_has_draft(cx)
            && self.restored_draft.is_none()
            && self
                .group_recipients
                .as_ref()
                .is_none_or(|r| r.selected.is_empty())
    }
    fn room_rename_scope(&self, id: Id, cx: &App) -> conclave::Result<RoomCapsScope> {
        if !self.room_rename_route_ok(id, cx) {
            return Err(Error::Conflict);
        }
        RoomCapsScope::capture(&self.data, id, &self.room_caps_busy_ids())
    }
    fn room_rename_draft_ids(&self, room: Id) -> Vec<Id> {
        let mut ids = self
            .kept_drafts
            .entries()
            .iter()
            .filter(|d| !d.quarantined() && d.pin().target() == DraftTarget::Group(room))
            .map(|d| d.id())
            .collect::<Vec<_>>();
        ids.sort_unstable();
        ids
    }
    pub(super) fn room_rename_button(&self, id: Id, cx: &mut Context<Self>) -> Button {
        let available = self.room_rename_scope(id, cx).is_ok();
        Button::new("room-rename")
            // GPUI Kit's default Assets subset does not embed Pencil.
            // A compact text command at the upstream hero position stays visible
            // in production and existing native fixtures without new asset roots.
            .label("Rename")
            .small()
            .ghost()
            .compact()
            .accessibility_label("Rename group")
            .tooltip(if available {
                "Rename this group locally"
            } else {
                "Stop group observation; finish active work and copy or clear current drafts first"
            })
            .disabled(!available)
            .on_click(cx.listener(move |v, _, w, cx| v.open_room_rename(id, w, cx)))
    }
    fn room_rename_matches(&self, handle: DialogId) -> bool {
        self.room_rename_dialog
            .as_ref()
            .is_some_and(|d| d.handle == handle)
    }
    pub(super) fn close_room_rename(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = self.room_rename_dialog.take() {
            w.close_dialog_by_id(d.handle, cx);
            cx.notify();
        }
    }
    fn room_rename_current_review(&self, cx: &App) -> conclave::Result<ReviewedRename> {
        let d = self.room_rename_dialog.as_ref().ok_or(Error::Conflict)?;
        let group = d.scope.room();
        if !self.room_rename_route_ok(group, cx) {
            return Err(Error::Conflict);
        }
        let change = RoomRenameReview::prepare(
            &self.data,
            &d.scope,
            &d.input.read(cx).value(),
            &self.room_caps_busy_ids(),
        )?;
        Ok(ReviewedRename {
            change,
            affected_drafts: self.room_rename_draft_ids(group),
        })
    }
    fn open_room_rename(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if self.room_rename_dialog.is_some() || w.has_active_dialog(cx) || w.has_active_sheet(cx) {
            return;
        }
        let scope = match self.room_rename_scope(id, cx) {
            Ok(scope) => scope,
            Err(e) => {
                self.status = format!(
                    "Group rename unavailable: {e}. Stop observations and finish current work or drafts."
                );
                cx.notify();
                return;
            }
        };
        let input = cx.new(|cx| InputState::new(w, cx).default_value(scope.name().to_owned()));
        cx.observe(&input, |v, observed, cx| {
            if let Some(d) = v
                .room_rename_dialog
                .as_mut()
                .filter(|d| d.input.entity_id() == observed.entity_id())
                && d.review.as_ref().is_some_and(|r| {
                    normalize_room_name(&d.input.read(cx).value()).ok() != Some(r.change.name())
                })
            {
                d.review = None;
                d.error = None;
            }
            cx.notify();
        })
        .detach();
        let weak = cx.weak_entity();
        let handle_cell = std::rc::Rc::new(std::cell::Cell::new(None));
        let close_id = handle_cell.clone();
        let focus_once = std::rc::Rc::new(std::cell::Cell::new(true));
        let handle = w.open_dialog(cx, move |dialog, window, app| {
            let Some(handle) = close_id.get() else {
                return dialog;
            };
            let body = weak.upgrade().map(|entity| {
                entity.update(app, |v, cx| {
                    if !v.room_rename_matches(handle) {
                        return div().into_any_element();
                    }
                    if focus_once.replace(false)
                        && let Some(input) = v.room_rename_dialog.as_ref().map(|d| d.input.clone())
                    {
                        let weak_focus = weak.clone();
                        window.defer(cx, move |w, cx| {
                            if weak_focus
                                .upgrade()
                                .is_some_and(|e| e.read(cx).room_rename_matches(handle))
                            {
                                input.read(cx).focus_handle(cx).focus(w, cx);
                            }
                        });
                    }
                    v.room_rename_body(cx).into_any_element()
                })
            });
            let footer =
                weak.upgrade().map(|entity| {
                    entity.update(app, |v, cx| {
                        if !v.room_rename_matches(handle) {
                            return div().into_any_element();
                        }
                        let d = v.room_rename_dialog.as_ref().unwrap();
                        let current = v.room_rename_current_review(cx).ok();
                        let reviewed = current
                            .as_ref()
                            .is_some_and(|r| d.review.as_ref() == Some(r));
                        h_flex()
                            .gap_2()
                            .flex_wrap()
                            .child(Button::new("room-rename-cancel").label("Cancel").on_click(
                                cx.listener(move |v, _, w, cx| {
                                    if v.room_rename_matches(handle) {
                                        v.close_room_rename(w, cx);
                                    }
                                }),
                            ))
                            .child(
                                Button::new("room-rename-review")
                                    .label("Review name")
                                    .disabled(current.is_none() || reviewed)
                                    .on_click(cx.listener(move |v, _, _, cx| {
                                        v.review_room_rename(handle, cx)
                                    })),
                            )
                            .child(
                                Button::new("room-rename-confirm")
                                    .primary()
                                    .label("Rename locally")
                                    .disabled(!reviewed)
                                    .on_click(cx.listener(move |v, _, w, cx| {
                                        v.confirm_room_rename(handle, w, cx)
                                    })),
                            )
                            .into_any_element()
                    })
                });
            let on_close = weak.clone();
            dialog
                .title("Rename group")
                .width(window.rem_size() * 30.)
                .overlay_closable(false)
                .child(body.unwrap_or_else(|| div().into_any_element()))
                .footer(footer.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, _, app| {
                    let _ = on_close.update(app, |v, cx| {
                        if v.room_rename_matches(handle) {
                            v.room_rename_dialog = None;
                            cx.notify();
                        }
                    });
                })
        });
        handle_cell.set(Some(handle));
        self.room_rename_dialog = Some(RoomRenameDialog {
            handle,
            scope,
            input,
            review: None,
            error: None,
        });
        cx.notify();
    }
    fn room_rename_body(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut panel = v_flex().id("room-rename-dialog").gap_3().test_support();
        let Some(d) = self.room_rename_dialog.as_ref() else {
            return panel;
        };
        let available = self.room_rename_route_ok(d.scope.room(), cx)
            && d.scope.matches(&self.data, &self.room_caps_busy_ids());
        panel = panel
            .child(div().text_sm().child(format!("Current group: {}", d.scope.name())))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Changes only this local group name. Membership, Dot profiles, history, schedules, relay limits and pause state remain unchanged. Nothing is sent."))
            .child(Field::new().label("Group chat name").required(true).child(Input::new(&d.input).disabled(!available)));
        if !available {
            panel = panel.child(div().text_sm().text_color(cx.theme().danger).child("Group ownership or work changed. Close this dialog and finish work before reviewing again."));
        } else if let Err(e) = normalize_room_name(&d.input.read(cx).value()) {
            panel = panel.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(e.to_string()),
            );
        }
        if let Some(review) = &d.review {
            panel = panel.child(v_flex().id("room-rename-reviewed").gap_1().border_1().border_color(cx.theme().border).rounded_md().p_2().test_support()
                .child(div().font_weight(FontWeight::SEMIBOLD).child("Review exact change"))
                .child(div().text_sm().child(format!("{} → {}", review.change.previous_name(), review.change.name())))
                .child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!(
                    "{} retained group draft(s) will become copy/discard only; their text is preserved, never automatically reattached.", review.affected_drafts.len()
                ))));
        }
        if let Some(e) = &d.error {
            panel = panel.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(e.clone()),
            );
        }
        panel
    }
    fn review_room_rename(&mut self, handle: DialogId, cx: &mut Context<Self>) {
        if !self.room_rename_matches(handle) {
            return;
        }
        let result = self.room_rename_current_review(cx);
        let d = self.room_rename_dialog.as_mut().unwrap();
        match result {
            Ok(review) => {
                d.review = Some(review);
                d.error = None;
            }
            Err(e) => {
                d.review = None;
                d.error = Some(format!("Name not reviewed: {e}"));
            }
        }
        cx.notify();
    }
    fn confirm_room_rename(&mut self, handle: DialogId, w: &mut Window, cx: &mut Context<Self>) {
        if !self.room_rename_matches(handle) {
            return;
        }
        let result = (|| -> conclave::Result<usize> {
            let current = self.room_rename_current_review(cx)?;
            if self
                .room_rename_dialog
                .as_ref()
                .and_then(|d| d.review.as_ref())
                != Some(&current)
            {
                return Err(Error::Conflict);
            }
            let busy = self.room_caps_busy_ids();
            self.store
                .save_room_rename(&mut self.data, &current.change, &busy)?;
            let count = self
                .kept_drafts
                .quarantine_target(DraftTarget::Group(current.change.room()));
            self.reconcile_local_drafts();
            Ok(count)
        })();
        match result {
            Ok(count) => {
                self.status = format!(
                    "Group renamed locally. {count} retained draft(s) quarantined; membership and history unchanged. Nothing sent."
                );
                self.close_room_rename(w, cx);
            }
            Err(e) => {
                if let Some(d) = self.room_rename_dialog.as_mut() {
                    d.review = None;
                    d.error = Some(format!("Name not saved: {e}. Review again."));
                }
                cx.notify();
            }
        }
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use conclave::{local_drafts::RoutePin, room::PauseReason};
    use gpui_kit::{
        component::{Theme, ThemeMode},
        test::TestWindowExt,
    };
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn native_group_rename_review_preserves_owner_history_and_kept_text() {
        std::thread::Builder::new()
            .name("group-rename-smoke".into())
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
        let mut state = Snapshot::default();
        let mut account = Account::new(
            "Fixture Member",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.remote_profile = Some("fixture-profile-rename".into());
        account.remote_room = Some("fixture-room-rename".into());
        let member = account.id;
        state.add_account(account).unwrap();
        let group = state
            .create_owned_room("Before", vec![member], RoomMode::Manual)
            .unwrap();
        let room = &mut state.rooms[0];
        room.messages.push(
            Message::new(
                Role::Assistant,
                "retained group contribution".into(),
                Some(member),
                Delivery::Accepted,
            )
            .unwrap(),
        );
        room.paused = Some(PauseReason::Stopped);
        room.turns = 2;
        store.save(&state).unwrap();
        let before = std::fs::read(&path).unwrap();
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
                        size: size(px(1024.), px(900.)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |w, cx| {
                    let v = cx.new(move |cx| View::new(store, state, w, cx));
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        cx.run_until_parked();
        let handle = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = cell.borrow_mut().take().unwrap();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click(SharedString::from(format!("room-{group}")), cx);
            w.render_frame(cx);
            assert!(w.find("room-rename").visible());
            assert_eq!(
                w.find("room-rename").disabled(),
                Some(true),
                "stop observer first"
            );
            crate::open_inspector_section(w, "room-dispatch-section", cx);
            crate::reveal_inspector_section(w, "observe-group", cx);
            w.click("observe-group", cx);
            assert!(view.read(cx).group_watch.is_none());
            // Pure in-memory pin for a retained text; no actual Dot
            // credential/account, observer is stopped before this fixture.
            view.update(cx, |v, cx| {
                v.credentials
                    .set(member, "synthetic-room-rename-token".into())
                    .unwrap();
                let pin =
                    RoutePin::capture(&v.data, &v.credentials, DraftTarget::Group(group)).unwrap();
                v.kept_drafts
                    .keep(pin, "private retained text".into())
                    .unwrap();
                cx.notify();
            });
            w.render_frame(cx);
            assert_ne!(w.find("room-rename").disabled(), Some(true));
            w.click("room-rename", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let d = view.read(cx).room_rename_dialog.as_ref().unwrap();
            assert!(d.input.read(cx).focus_handle(cx).is_focused(w));
            assert_eq!(w.find("room-rename-confirm").disabled(), Some(true));
            let input = d.input.clone();
            input.update(cx, |i, cx| i.set_value("Cancelled", w, cx));
            w.press("escape", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(view.read(cx).room_rename_dialog.is_none());
            assert_eq!(std::fs::read(&path).unwrap(), before);
            assert!(!view.read(cx).kept_drafts.entries()[0].quarantined());
            w.click("room-rename", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let input = view
                .read(cx)
                .room_rename_dialog
                .as_ref()
                .unwrap()
                .input
                .clone();
            input.update(cx, |i, cx| i.set_value("Reviewed Group", w, cx));
            w.render_frame(cx);
            w.click("room-rename-review", cx);
            assert!(w.find("room-rename-reviewed").visible());
            assert_eq!(
                view.read(cx)
                    .room_rename_dialog
                    .as_ref()
                    .unwrap()
                    .review
                    .as_ref()
                    .unwrap()
                    .affected_drafts
                    .len(),
                1
            );
            assert_ne!(w.find("room-rename-confirm").disabled(), Some(true));
            assert_eq!(std::fs::read(&path).unwrap(), before);
            // Cancelled-but-not-completed lease is still a worker.
            view.update(cx, |v, cx| {
                v.group_observation_leases.insert(
                    member,
                    GroupObservationLease {
                        room: group,
                        generation: Id::new_v4(),
                        flag: Arc::new(AtomicBool::new(true)),
                    },
                );
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(w.find("room-rename-confirm").disabled(), Some(true));
            let dialog = view.read(cx).room_rename_dialog.as_ref().unwrap().handle;
            view.update(cx, |v, cx| v.confirm_room_rename(dialog, w, cx));
            assert_eq!(std::fs::read(&path).unwrap(), before);
            view.update(cx, |v, cx| {
                v.group_observation_leases.remove(&member);
                cx.notify();
            });
            w.render_frame(cx);
            w.click("room-rename-review", cx);
            w.click("room-rename-confirm", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let v = view.read(cx);
            assert!(v.room_rename_dialog.is_none());
            assert!(v.selection == Selection::Room(group));
            assert_eq!(v.data.rooms[0].name, "Reviewed Group");
            assert!(v.data.require_group_owner(group, member).is_ok());
            assert!(v.data.require_direct_owner(member).is_err());
            assert!(v.busy.is_empty() && v.group_watch.is_none() && v.dot_live.is_none());
            let kept = v.kept_drafts.entries();
            assert_eq!(kept.len(), 1);
            assert!(kept[0].quarantined());
            assert_eq!(kept[0].text(), "private retained text");
            let mut expected: serde_json::Value = serde_json::from_slice(&before).unwrap();
            expected["rooms"][0]["name"] = serde_json::json!("Reviewed Group");
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap())
                    .unwrap(),
                expected
            );
            assert_eq!(serde_json::to_value(&v.data).unwrap(), expected);
        })
        .unwrap();
        cx.run_until_parked();
        let output = cx.capture_screenshot(handle).unwrap();
        assert!(output.pixels().any(|p| p.0 != output.get_pixel(0, 0).0));
    }
}
