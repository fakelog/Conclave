//! Native group title review from its hero or a nonselected sidebar row.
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

#[derive(Clone, PartialEq, Eq)]
struct SidebarRenameOrigin {
    selection: Selection,
    navigation: Id,
    settings: Id,
    opening: Id,
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct SidebarRoomRenamePin {
    origin: SidebarRenameOrigin,
    scope: RoomCapsScope,
}
enum RenameOrigin {
    Selected,
    Sidebar(SidebarRenameOrigin),
}

pub(super) struct RoomRenameDialog {
    handle: DialogId,
    scope: RoomCapsScope,
    origin: RenameOrigin,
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
    // This entry changes a different group's title only. It must neither
    // navigate the current conversation nor stop its unrelated observer.
    fn sidebar_room_rename_ready(&self, id: Id, cx: &App) -> bool {
        let normal_chat = match self.selection {
            Selection::Account(current) => {
                self.data
                    .active_account(current, conclave::active_route::RouteUse::Direct)
                    .is_ok()
                    && self.dot_pane == DotPane::Chat
            }
            Selection::Room(current) if current != id => {
                let mut rooms = self.data.rooms.iter().filter(|room| room.id == current);
                rooms.next().is_some_and(|room| {
                    !room.members.is_empty()
                        && room.members.iter().all(|member| {
                            self.data
                                .active_account(
                                    *member,
                                    conclave::active_route::RouteUse::Group(current),
                                )
                                .is_ok()
                        })
                }) && rooms.next().is_none()
            }
            _ => false,
        };
        normal_chat
            && self.workbench_page == WorkbenchPage::Chat
            && !self.group_management
            && !self.app_settings_open
            && !self.adding
            && !self.room_creating
            && !self.sidebar_collapsed
            && !self.vault_busy
            && !self.other_profile_runtime_in_flight
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
            && self.saved_document.is_none()
            && self.direct_reader.is_none()
            && self.room_caps_dialog.is_none()
            && self.group_final_dialog.is_none()
            && self.rename_dialog.is_none()
            && self.room_move_dialog.is_none()
            && self.metadata_dialog.is_none()
            && self.artifact_open.is_none()
            && self.artifact_final_target.is_none()
            && self.group_forward.is_none()
            && !self.group_text_reference_active()
            && !self.reply_intent_pending()
            && self.dot_picker_request.is_none()
            && !self.attachment_draft_pending(cx)
            && self.prompt_fill.is_none()
            && !self.native.has_draft(cx)
            && self.workspace_context_chooser.is_none()
            && !self.memory_snapshot_choice_pending()
            && !self.local_memory_editor.pending()
            && !self.sealed_memory.lifecycle_work_pending(cx)
            && self.verified_memory_pending.is_none()
            && self.verified_memory_review.is_none()
            && !self.quick_brief.lifecycle_draft_pending(cx)
            && !self.composer.read(cx).is_composing()
            && !self.direct_search_query.read(cx).is_composing()
            && !self.group_find_query.read(cx).is_composing()
            && !self
                .group_watch
                .as_ref()
                .is_some_and(|(room, _, _, _)| *room == id)
            && self.room_rename_draft_ids(id).is_empty()
            && !self
                .restored_draft
                .as_ref()
                .is_some_and(|(pin, _)| pin.target() == DraftTarget::Group(id))
    }
    fn sidebar_rename_origin_current(
        &self,
        origin: &SidebarRenameOrigin,
        id: Id,
        cx: &App,
    ) -> bool {
        origin.selection == self.selection
            && origin.navigation == self.profile_switch_route_generation
            && origin.settings == self.app_settings_scope_generation
            && self.sidebar_room_rename_ready(id, cx)
    }
    pub(super) fn sidebar_room_rename_pin(
        &self,
        id: Id,
        opening: Id,
        cx: &App,
    ) -> Option<SidebarRoomRenamePin> {
        if self.sidebar_pin_menu_open != Some(opening)
            || self.room_rename_dialog.is_some()
            || !self.sidebar_room_rename_ready(id, cx)
        {
            return None;
        }
        Some(SidebarRoomRenamePin {
            origin: SidebarRenameOrigin {
                selection: self.selection,
                navigation: self.profile_switch_route_generation,
                settings: self.app_settings_scope_generation,
                opening,
            },
            scope: RoomCapsScope::capture(&self.data, id, &self.room_caps_busy_ids()).ok()?,
        })
    }
    pub(super) fn open_sidebar_room_rename(
        &mut self,
        pin: &SidebarRoomRenamePin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.keyboard_find_available(w, cx)
            || self
                .sidebar_room_rename_pin(pin.scope.room(), pin.origin.opening, cx)
                .as_ref()
                != Some(pin)
        {
            return false;
        }
        // Consume only this exact menu opening. Its eventual popup dismissal
        // cannot close or authorize another menu or the reviewed dialog.
        self.sidebar_pin_menu_open = None;
        self.open_room_rename_dialog(
            pin.scope.clone(),
            RenameOrigin::Sidebar(pin.origin.clone()),
            w,
            cx,
        );
        true
    }
    fn room_rename_origin_ok(&self, d: &RoomRenameDialog, cx: &App) -> bool {
        match &d.origin {
            RenameOrigin::Selected => self.room_rename_route_ok(d.scope.room(), cx),
            RenameOrigin::Sidebar(origin) => {
                self.sidebar_rename_origin_current(origin, d.scope.room(), cx)
            }
        }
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
        if !self.room_rename_origin_ok(d, cx) {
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
        self.open_room_rename_dialog(scope, RenameOrigin::Selected, w, cx);
    }
    fn open_room_rename_dialog(
        &mut self,
        scope: RoomCapsScope,
        origin: RenameOrigin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
            origin,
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
        let available = self.room_rename_origin_ok(d, cx)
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
        let result = (|| -> conclave::Result<(usize, bool)> {
            let current = self.room_rename_current_review(cx)?;
            let sidebar = self
                .room_rename_dialog
                .as_ref()
                .is_some_and(|d| matches!(&d.origin, RenameOrigin::Sidebar(_)));
            if sidebar && !current.affected_drafts.is_empty() {
                return Err(Error::Conflict);
            }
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
            if sidebar {
                // Title only, no target drafts and no account route change.
                // Do not rotate unrelated route/display pins or touch another
                // conversation's draft, quota, observer, or queue.
                return Ok((0, true));
            }
            let count = self
                .kept_drafts
                .quarantine_target(DraftTarget::Group(current.change.room()));
            self.reconcile_local_drafts();
            Ok((count, false))
        })();
        match result {
            Ok((count, sidebar)) => {
                self.status = if sidebar {
                    "Group renamed locally. Current chat and history unchanged. Nothing sent."
                        .into()
                } else {
                    format!(
                        "Group renamed locally. {count} retained draft(s) quarantined; membership and history unchanged. Nothing sent."
                    )
                };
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
    #[::core::prelude::v1::test]
    fn native_sidebar_rename_nonselected_group_preserves_active_chat() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            std::thread::Builder::new()
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise_sidebar_rename(width, height))
                .unwrap()
                .join()
                .unwrap();
        }
    }
    fn exercise_sidebar_rename(width: f32, height: f32) {
        use gpui_kit::test::TestQueryExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut state = Snapshot::default();
        let mut ids = Vec::new();
        for name in ["Current", "Target member", "Other member"] {
            let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("fixture-profile-{}", ids.len()));
            a.remote_room = Some(format!("fixture-room-{}", ids.len()));
            ids.push(a.id);
            state.add_account(a).unwrap();
        }
        let (current, member, other) = (ids[0], ids[1], ids[2]);
        let current_account = state.account(current).unwrap().clone();
        state
            .append(
                member,
                Message::new(
                    Role::Assistant,
                    "Retained private target history".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        state
            .append(
                current,
                Message::new(
                    Role::Assistant,
                    "Unrelated direct history".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        let group = state
            .create_owned_room("Before sidebar name", vec![member, other], RoomMode::Manual)
            .unwrap();
        state.rooms[0].messages.push(
            Message::new(
                Role::Assistant,
                "Existing public group history".into(),
                Some(member),
                Delivery::Accepted,
            )
            .unwrap(),
        );
        state.rooms[0].paused = Some(PauseReason::Stopped);
        store.save(&state).unwrap();
        let before = std::fs::read(&path).unwrap();
        let mut expected = state.clone();
        expected.rooms[0].name = "New sidebar title".into();
        let expected = serde_json::to_vec_pretty(&expected).unwrap();
        let cell = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = cell.clone();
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
                        size: size(px(width), px(height)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |w, cx| {
                    let view = cx.new(move |cx| View::new(store, state, w, cx));
                    *capture.borrow_mut() = Some(view.clone());
                    view
                },
            )
        });
        app.run_until_parked();
        let handle = app.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = cell.borrow_mut().take().unwrap();
        let flag = Arc::new(AtomicBool::new(false));
        let target = SharedString::from(format!("room-{group}"));
        let origin = app
            .update_window(handle, |_, w, cx| {
                w.render_frame(cx);
                w.click(SharedString::from(format!("account-{current}")), cx);
                // Select without a credential (no auto observation), then
                // register an inert local lease for the unrelated selected chat.
                view.update(cx, |v, cx| {
                    v.credentials
                        .set(current, "synthetic-current-token".into())
                        .unwrap();
                    v.dot_pane = DotPane::Chat;
                    v.workbench_page = WorkbenchPage::Chat;
                    v.dot_live = Some((current_account.clone(), flag.clone()));
                    v.composer.update(cx, |input, cx| {
                        input.set_value("Keep exact active text", w, cx)
                    });
                    let pin =
                        RoutePin::capture(&v.data, &v.credentials, DraftTarget::Direct(current))
                            .unwrap();
                    v.kept_drafts
                        .keep(pin, "Unrelated retained text".into())
                        .unwrap();
                    let first = Id::new_v4();
                    v.sidebar_pin_menu_open = Some(first);
                    let stale = v.sidebar_room_rename_pin(group, first, cx).unwrap();
                    let second = Id::new_v4();
                    v.sidebar_pin_menu_open = Some(second);
                    assert!(!v.open_sidebar_room_rename(&stale, w, cx));
                    assert_eq!(v.sidebar_pin_menu_open, Some(second));
                    v.sidebar_pin_menu_open = None;
                    cx.notify();
                });
                w.render_frame(cx);
                let v = view.read(cx);
                assert!(v.selection == Selection::Account(current));
                assert!(v.dot_watch.is_none());
                let origin = (
                    v.profile_switch_route_generation,
                    v.app_settings_scope_generation,
                    v.account_fact_scope_generation,
                    v.schedule_row_action_generation,
                    v.credentials.generation(current),
                );
                assert!(w.find(target.clone()).visible());
                w.right_click(target.clone(), cx);
                w.render_frame(cx);
                origin
            })
            .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let item = w
                .find_all_by_label("Rename")
                .into_iter()
                .find(|item| item.role() == Some(gpui_kit::Role::MenuItem))
                .expect("stock group Rename item");
            assert!(item.visible());
            assert_ne!(item.disabled(), Some(true));
            w.within("popup-menu")
                .click(item.path().last().unwrap().clone(), cx);
            w.render_frame(cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let d = view.read(cx).room_rename_dialog.as_ref().unwrap();
            assert!(matches!(&d.origin, RenameOrigin::Sidebar(_)));
            assert_eq!(d.scope.room(), group);
            assert!(d.input.read(cx).focus_handle(cx).is_focused(w));
            let input = d.input.clone();
            input.update(cx, |i, cx| i.set_value("New sidebar title", w, cx));
            w.render_frame(cx);
            w.click("room-rename-review", cx);
            assert!(w.find("room-rename-reviewed").visible());
            let dialog = view.read(cx).room_rename_dialog.as_ref().unwrap().handle;
            assert!(
                view.read(cx)
                    .room_rename_dialog
                    .as_ref()
                    .unwrap()
                    .review
                    .as_ref()
                    .unwrap()
                    .affected_drafts
                    .is_empty()
            );
            // An exact reviewed scope cannot save after a target label,
            // membership epoch or cancellation lease changes.
            for variant in 0..3 {
                view.update(cx, |v, cx| {
                    let old = v.data.clone();
                    match variant {
                        0 => v.data.rooms[0].name = "Different title".into(),
                        1 => {
                            v.data.rooms[0].member_epochs.get_mut(&member).unwrap().id =
                                Id::new_v4()
                        }
                        2 => {
                            v.group_observation_leases.insert(
                                member,
                                GroupObservationLease {
                                    room: group,
                                    generation: Id::new_v4(),
                                    flag: Arc::new(AtomicBool::new(true)),
                                },
                            );
                        }
                        _ => unreachable!(),
                    }
                    v.confirm_room_rename(dialog, w, cx);
                    assert_eq!(std::fs::read(&path).unwrap(), before);
                    assert!(v.room_rename_dialog.as_ref().unwrap().review.is_none());
                    v.data = old;
                    v.group_observation_leases.remove(&member);
                    cx.notify();
                });
                w.render_frame(cx);
                w.click("room-rename-review", cx);
                assert!(w.find("room-rename-reviewed").visible());
            }
            w.render_frame(cx);
            assert_ne!(w.find("room-rename-confirm").disabled(), Some(true));
            w.click("room-rename-confirm", cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let v = view.read(cx);
            assert!(v.room_rename_dialog.is_none() && v.sidebar_pin_menu_open.is_none());
            assert!(v.selection == Selection::Account(current));
            assert_eq!(
                v.composer.read(cx).value().as_ref(),
                "Keep exact active text"
            );
            assert_eq!(
                (
                    v.profile_switch_route_generation,
                    v.app_settings_scope_generation,
                    v.account_fact_scope_generation,
                    v.schedule_row_action_generation,
                    v.credentials.generation(current)
                ),
                origin
            );
            let (account, live) = v.dot_live.as_ref().unwrap();
            assert_eq!(account, &current_account);
            assert!(Arc::ptr_eq(live, &flag) && !flag.load(Ordering::Acquire));
            assert!(v.dot_watch.is_none() && v.group_watch.is_none() && v.busy.is_empty());
            let kept = &v.kept_drafts.entries()[0];
            assert!(!kept.quarantined() && kept.text() == "Unrelated retained text");
            assert_eq!(serde_json::to_vec_pretty(&v.data).unwrap(), expected);
            assert_eq!(std::fs::read(&path).unwrap(), expected);
        })
        .unwrap();
    }
}
