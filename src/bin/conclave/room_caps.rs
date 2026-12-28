//! Native, reviewed local Coordination cap editor. Does not change the room
//! mode, restart a paused room or dispatch anything.
use super::*;
use conclave::{
    local_drafts::DraftTarget,
    room::RelayCaps,
    room_caps_edit::{RoomCapsReview, RoomCapsScope},
};
use gpui_kit::component::{
    ActiveTheme, WindowExt as _, dialog::DialogId, input::NumberInput, switch::Switch,
};

#[derive(Clone, PartialEq, Eq)]
struct ReviewedCaps {
    change: RoomCapsReview,
    affected_drafts: Vec<Id>,
}
pub(super) struct RoomCapsDialog {
    handle: DialogId,
    scope: RoomCapsScope,
    hops: Entity<InputState>,
    revisits: Entity<InputState>,
    turns: Entity<InputState>,
    allow_return: bool,
    review: Option<ReviewedCaps>,
    error: Option<String>,
}
fn parse_cap(raw: &str) -> conclave::Result<u16> {
    let raw = raw.trim();
    if raw.is_empty() || raw.len() > 3 || !raw.bytes().all(|c| c.is_ascii_digit()) {
        return Err(Error::Invalid("whole-number relay limits"));
    }
    raw.parse().map_err(|_| Error::Invalid("relay limits"))
}
impl RoomCapsDialog {
    fn candidate(&self, cx: &App) -> conclave::Result<RelayCaps> {
        let candidate = RelayCaps {
            max_hops: u8::try_from(parse_cap(&self.hops.read(cx).value())?)
                .map_err(|_| Error::Invalid("relay hops"))?,
            max_revisits: u8::try_from(parse_cap(&self.revisits.read(cx).value())?)
                .map_err(|_| Error::Invalid("relay revisits"))?,
            max_turns: parse_cap(&self.turns.read(cx).value())?,
            allow_return: self.allow_return,
        };
        candidate.validate()?;
        Ok(candidate)
    }
    fn reviewed(&self, cx: &App) -> bool {
        self.review
            .as_ref()
            .is_some_and(|r| self.candidate(cx).ok() == Some(r.change.candidate()))
    }
}
impl View {
    pub(super) fn room_caps_route_ok(&self, id: Id) -> bool {
        self.selection == Selection::Room(id)
            && !self.group_management
            && !self.app_settings_open
            && !self.adding
            && !self.room_creating
            && !self.vault_busy
            && !self.other_profile_runtime_in_flight
            // Observe is deliberately stopped by the user, not behind the
            // dialog; an auto poll must not start during local review.
            && self.group_watch.is_none()
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
            && self.group_forward.is_none()
    }
    pub(super) fn room_caps_busy_ids(&self) -> BTreeSet<Id> {
        let mut busy = self.ownership_busy_ids();
        // A cancellation flag is not completion. Keep exact auto/direct and
        // group leases, and their room, fenced even during unwinding.
        busy.extend(self.dot_watch_leases.keys().copied());
        for (member, lease) in &self.group_observation_leases {
            busy.insert(*member);
            busy.insert(lease.room);
        }
        busy.extend(self.unsent_dispatches.keys().copied());
        busy
    }
    fn room_caps_draft_edit_ok(&self, cx: &App) -> bool {
        // Limits are part of the draft RoutePin. Do not alter the route of
        // a composer still being edited, or remap a kept/restored text.
        !self.app_settings_has_draft(cx)
            && self.restored_draft.is_none()
            && self
                .group_recipients
                .as_ref()
                .is_none_or(|r| r.selected.is_empty())
    }
    fn room_caps_draft_ids(&self, room: Id) -> Vec<Id> {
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
    fn room_caps_reviewed(&self, d: &RoomCapsDialog, cx: &App) -> bool {
        d.reviewed(cx)
            && d.review.as_ref().is_some_and(|review| {
                review.affected_drafts == self.room_caps_draft_ids(d.scope.room())
            })
    }
    fn room_caps_scope(&self, id: Id, cx: &App) -> conclave::Result<RoomCapsScope> {
        if !self.room_caps_route_ok(id) || !self.room_caps_draft_edit_ok(cx) {
            return Err(Error::Conflict);
        }
        RoomCapsScope::capture(&self.data, id, &self.room_caps_busy_ids())
    }
    pub(super) fn room_caps_edit_button(&self, id: Id, cx: &mut Context<Self>) -> Button {
        let available = self.room_caps_scope(id, cx).is_ok();
        Button::new("edit-room-caps")
            .small()
            .label("Edit relay limits")
            .disabled(!available)
            .tooltip(if available {
                "Review local limits for future explicit submissions"
            } else {
                "Stop observation, finish active or queued work, clear/copy the current draft, and pause enabled schedules before editing"
            })
            .on_click(cx.listener(move |v, _, w, cx| v.open_room_caps(id, w, cx)))
    }
    fn room_caps_matches(&self, handle: DialogId) -> bool {
        self.room_caps_dialog
            .as_ref()
            .is_some_and(|d| d.handle == handle)
    }
    fn room_caps_scope_ok(&self, d: &RoomCapsDialog, cx: &App) -> bool {
        self.room_caps_route_ok(d.scope.room())
            && self.room_caps_draft_edit_ok(cx)
            && d.scope.matches(&self.data, &self.room_caps_busy_ids())
    }
    pub(super) fn close_room_caps(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = self.room_caps_dialog.take() {
            w.close_dialog_by_id(d.handle, cx);
            cx.notify();
        }
    }
    fn open_room_caps(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if self.room_caps_dialog.is_some() || w.has_active_dialog(cx) || w.has_active_sheet(cx) {
            return;
        }
        let scope = match self.room_caps_scope(id, cx) {
            Ok(scope) => scope,
            Err(e) => {
                self.status = format!("Coordination limits unavailable: {e}");
                cx.notify();
                return;
            }
        };
        let caps = scope.caps();
        let hops = cx.new(|cx| {
            InputState::new(w, cx)
                .default_value(caps.max_hops.to_string())
                .min(1.)
                .max(15.)
        });
        let revisits = cx.new(|cx| {
            InputState::new(w, cx)
                .default_value(caps.max_revisits.to_string())
                .min(1.)
                .max(10.)
        });
        let turns = cx.new(|cx| {
            InputState::new(w, cx)
                .default_value(caps.max_turns.to_string())
                .min(1.)
                .max(100.)
        });
        for field in [&hops, &revisits, &turns] {
            cx.observe(field, |v, observed, cx| {
                if let Some(d) = v.room_caps_dialog.as_mut().filter(|d| {
                    [&d.hops, &d.revisits, &d.turns]
                        .iter()
                        .any(|f| f.entity_id() == observed.entity_id())
                }) && d.review.is_some()
                    && !d.reviewed(cx)
                {
                    d.review = None;
                    d.error = None;
                }
                cx.notify();
            })
            .detach();
        }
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
                    if !v.room_caps_matches(handle) {
                        return div().into_any_element();
                    }
                    if focus_once.replace(false) {
                        let focus = v.room_caps_dialog.as_ref().map(|d| d.turns.clone());
                        if let Some(input) = focus {
                            let weak_focus = weak.clone();
                            window.defer(cx, move |w, cx| {
                                if weak_focus
                                    .upgrade()
                                    .is_some_and(|entity| entity.read(cx).room_caps_matches(handle))
                                {
                                    input.read(cx).focus_handle(cx).focus(w, cx);
                                }
                            });
                        }
                    }
                    v.room_caps_body(cx).into_any_element()
                })
            });
            let footer = weak.upgrade().map(|entity| {
                entity.update(app, |v, cx| {
                    if !v.room_caps_matches(handle) {
                        return div().into_any_element();
                    }
                    let d = v.room_caps_dialog.as_ref().unwrap();
                    let available = v.room_caps_scope_ok(d, cx);
                    let valid = d.candidate(cx).is_ok_and(|c| c != d.scope.caps());
                    let reviewed = available && v.room_caps_reviewed(d, cx);
                    h_flex()
                        .gap_2()
                        .flex_wrap()
                        .child(Button::new("room-caps-cancel").label("Cancel").on_click(
                            cx.listener(move |v, _, w, cx| {
                                if v.room_caps_matches(handle) {
                                    v.close_room_caps(w, cx);
                                }
                            }),
                        ))
                        .child(
                            Button::new("room-caps-review")
                                .label("Review limits")
                                .disabled(!available || !valid || reviewed)
                                .on_click(
                                    cx.listener(move |v, _, _, cx| v.review_room_caps(handle, cx)),
                                ),
                        )
                        .child(
                            Button::new("room-caps-confirm")
                                .primary()
                                .label("Save limits locally")
                                .disabled(!reviewed)
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    v.confirm_room_caps(handle, w, cx)
                                })),
                        )
                        .into_any_element()
                })
            });
            let on_close = weak.clone();
            dialog
                .title("Edit group coordination limits")
                .width(window.rem_size() * 32.)
                .overlay_closable(false)
                .child(body.unwrap_or_else(|| div().into_any_element()))
                .footer(footer.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, _, app| {
                    let _ = on_close.update(app, |v, cx| {
                        if v.room_caps_matches(handle) {
                            v.room_caps_dialog = None;
                            cx.notify();
                        }
                    });
                })
        });
        handle_cell.set(Some(handle));
        self.room_caps_dialog = Some(RoomCapsDialog {
            handle,
            scope,
            hops,
            revisits,
            turns,
            allow_return: caps.allow_return,
            review: None,
            error: None,
        });
        cx.notify();
    }
    fn room_caps_body(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut p = v_flex().id("room-caps-dialog").gap_3().test_support();
        let Some(d) = self.room_caps_dialog.as_ref() else {
            return p;
        };
        let available = self.room_caps_scope_ok(d, cx);
        let has_dot = self
            .data
            .rooms
            .iter()
            .find(|room| room.id == d.scope.room())
            .is_some_and(|room| group_has_dot(&self.data, room.members.iter().copied()));
        p=p.child(div().font_weight(FontWeight::SEMIBOLD).child(format!("{} • {} mode (unchanged)",d.scope.name(),group_mode_label(d.scope.mode(),has_dot))))
            .when(has_dot, |p| p.child(div().id("room-caps-dot-hint").text_xs().text_color(cx.theme().muted_foreground)
                .child(DOT_GROUP_MODE_HINT.test_text(DOT_GROUP_MODE_HINT)).test_support()))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Applies to future explicit submissions. Does not change coordination mode, resume a pause, or send any messages."))
            .child(div().text_xs().child(format!("Current pause preserved: {:?}",d.scope.paused())));
        for (id, label, range, state) in [
            (
                "room-caps-turns",
                "Per-submission turn limit",
                "1–100",
                &d.turns,
            ),
            ("room-caps-hops", "Max relay hops", "1–15", &d.hops),
            (
                "room-caps-revisits",
                "Max revisits per member",
                "1–10",
                &d.revisits,
            ),
        ] {
            p = p.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_sm().child(label))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(range),
                            ),
                    )
                    .child(
                        div().id(id).w(rems(9.)).test_support().child(
                            NumberInput::new(state)
                                .small()
                                .disabled(!available)
                                .accessibility_label(label),
                        ),
                    ),
            );
        }
        let handle = d.handle;
        p = p.child(
            Switch::new("room-caps-return")
                .label("Allow relay return")
                .checked(d.allow_return)
                .disabled(!available)
                .on_change(cx.listener(move |v, checked, _, cx| {
                    if v.room_caps_matches(handle)
                        && let Some(d) = v.room_caps_dialog.as_mut()
                    {
                        d.allow_return = *checked;
                        d.review = None;
                        d.error = None;
                        cx.notify();
                    }
                })),
        );
        if !available {
            return p.child(div().text_sm().text_color(cx.theme().danger).child("Group ownership, limits, work, or active draft changed. Close this dialog and finish work before reviewing again."));
        }
        if let Err(e) = d.candidate(cx) {
            p = p.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(format!("Enter whole numbers within the shown limits: {e}")),
            );
        }
        if let Some(review) = &d.review {
            let old = review.change.previous();
            let new = review.change.candidate();
            p = p.child(
                v_flex()
                    .id("room-caps-reviewed")
                    .gap_1()
                    .border_1()
                    .border_color(cx.theme().border)
                    .rounded_md()
                    .p_2()
                    .test_support()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Review exact changes"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .child(format!("Turns: {} → {}", old.max_turns, new.max_turns)),
                    )
                    .child(
                        div()
                            .text_sm()
                            .child(format!("Hops: {} → {}", old.max_hops, new.max_hops)),
                    )
                    .child(div().text_sm().child(format!(
                        "Revisits: {} → {}",
                        old.max_revisits, new.max_revisits
                    )))
                    .child(div().text_sm().child(format!(
                        "Allow return: {} → {}",
                        old.allow_return, new.allow_return
                    )))
                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!(
                        "{} retained group draft(s) will become copy/discard only; their text remains private and is never automatically reattached.",
                        review.affected_drafts.len()
                    ))),
            );
        }
        if d.review.as_ref().is_some_and(|review| {
            review.affected_drafts != self.room_caps_draft_ids(d.scope.room())
        }) {
            p = p.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child("The retained draft set changed. Review the current impact again."),
            );
        }
        if let Some(error) = &d.error {
            p = p.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(error.clone()),
            );
        }
        p
    }
    fn review_room_caps(&mut self, handle: DialogId, cx: &mut Context<Self>) {
        if !self.room_caps_matches(handle) {
            return;
        }
        let d = self.room_caps_dialog.as_ref().unwrap();
        let result = if self.room_caps_scope_ok(d, cx) {
            d.candidate(cx).and_then(|c| {
                let change =
                    RoomCapsReview::prepare(&self.data, &d.scope, c, &self.room_caps_busy_ids())?;
                Ok(ReviewedCaps {
                    change,
                    affected_drafts: self.room_caps_draft_ids(d.scope.room()),
                })
            })
        } else {
            Err(Error::Conflict)
        };
        let d = self.room_caps_dialog.as_mut().unwrap();
        match result {
            Ok(r) => {
                d.review = Some(r);
                d.error = None;
            }
            Err(e) => {
                d.review = None;
                d.error = Some(format!("Limits not reviewed: {e}"));
            }
        }
        cx.notify();
    }
    fn confirm_room_caps(&mut self, handle: DialogId, w: &mut Window, cx: &mut Context<Self>) {
        if !self.room_caps_matches(handle) {
            return;
        }
        let result = (|| -> conclave::Result<usize> {
            let d = self.room_caps_dialog.as_ref().ok_or(Error::Conflict)?;
            if !self.room_caps_scope_ok(d, cx) || !self.room_caps_reviewed(d, cx) {
                return Err(Error::Conflict);
            }
            let group = d.scope.room();
            let review = d.review.as_ref().ok_or(Error::Conflict)?.clone();
            let busy = self.room_caps_busy_ids();
            self.store
                .save_room_caps(&mut self.data, &review.change, &busy)?;
            // Only after durable exact change. Explicitly quarantine all
            // reviewed target drafts, including an old stale pin that happens
            // to match the newly restored caps (preexisting legacy bug).
            let count = self
                .kept_drafts
                .quarantine_target(DraftTarget::Group(group));
            self.reconcile_local_drafts();
            Ok(count)
        })();
        match result {
            Ok(count) => {
                self.status = format!(
                    "Coordination limits saved locally • {count} retained draft(s) quarantined; mode and pause unchanged; nothing sent"
                );
                self.close_room_caps(w, cx);
            }
            Err(e) => {
                if let Some(d) = self.room_caps_dialog.as_mut() {
                    d.review = None;
                    d.error = Some(format!("Limits not saved: {e}. Review again."));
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
    fn native_room_coordination_limits_review_stepper_and_idle_fence() {
        std::thread::Builder::new()
            .name("caps-smoke".into())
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
            "Fixture Member",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        a.remote_profile = Some("fixture-cap-profile".into());
        a.remote_room = Some("fixture-cap-room".into());
        let member = a.id;
        data.add_account(a).unwrap();
        let room = data
            .create_owned_room("Fixture Coordination", vec![member], RoomMode::Manual)
            .unwrap();
        let r = &mut data.rooms[0];
        r.messages.push(
            Message::new(
                Role::Assistant,
                "Prior group history".into(),
                Some(member),
                Delivery::Accepted,
            )
            .unwrap(),
        );
        r.paused = Some(PauseReason::TurnLimit);
        r.turns = 9;
        r.visits.insert(member, 4);
        r.max_depth = 3;
        store.save(&data).unwrap();
        let original = std::fs::read(&path).unwrap();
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
                    let v = cx.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        cx.run_until_parked();
        let handle = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let v = cell.borrow_mut().take().unwrap();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click(SharedString::from(format!("room-{room}")), cx);
            v.update(cx, |v, cx| {
                // Opening the group starts its existing read-only watch.
                // Pause via the actual control; no credential or GET is installed.
                assert!(v.group_watch.is_some());
                v.toggle_group_watch(room, cx);
                let stopped = Arc::new(AtomicBool::new(true));
                v.group_observation_leases.insert(
                    member,
                    GroupObservationLease {
                        room,
                        generation: Id::new_v4(),
                        flag: stopped,
                    },
                );
                cx.notify();
            });
            w.render_frame(cx);
            crate::open_inspector_section(w, "room-dispatch-section", cx);
            assert!(w.find("edit-room-caps").visible());
            assert_eq!(w.find("edit-room-caps").disabled(), Some(true));
            v.update(cx, |v, cx| {
                // Only the actual-worker completion retires a cancelled lease;
                // simulate local retirement after proving it blocks the dialog.
                v.group_observation_leases.remove(&member);
                // A synthetic local text pin only; watcher is already stopped.
                v.credentials
                    .set(member, "synthetic-cap-draft-token".into())
                    .unwrap();
                let pin =
                    RoutePin::capture(&v.data, &v.credentials, DraftTarget::Group(room)).unwrap();
                v.kept_drafts.keep(pin, "kept group text".into()).unwrap();
                // Simulate a stale, not-yet-quarantined legacy pin that
                // would match the upcoming cap values after change-back.
                let mut future = v.data.clone();
                future.rooms[0].caps = RelayCaps {
                    max_hops: 7,
                    max_revisits: 2,
                    max_turns: 13,
                    allow_return: false,
                };
                let future_pin =
                    RoutePin::capture(&future, &v.credentials, DraftTarget::Group(room)).unwrap();
                assert!(!future_pin.matches(&v.data, &v.credentials));
                v.kept_drafts
                    .keep(future_pin, "legacy future-matching text".into())
                    .unwrap();
                v.composer
                    .update(cx, |input, cx| input.set_value("active group draft", w, cx));
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(
                w.find("edit-room-caps").disabled(),
                Some(true),
                "active composer pin must not change"
            );
            v.update(cx, |v, cx| {
                v.composer
                    .update(cx, |input, cx| input.set_value("", w, cx))
            });
            w.render_frame(cx);
            assert_ne!(w.find("edit-room-caps").disabled(), Some(true));
            w.click("edit-room-caps", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.find("room-caps-dialog").visible());
            assert!(w.find("room-caps-dot-hint").visible());
            assert!(
                gpui_kit::base::test_support::texts(w)
                    .iter()
                    .any(|t| t.text() == DOT_GROUP_MODE_HINT)
            );
            assert_eq!(w.find("room-caps-confirm").disabled(), Some(true));
            assert_eq!(w.find("room-caps-review").disabled(), Some(true));
            // Actual native stepper interaction. Cancel must not write.
            w.within("room-caps-hops").click("increment", cx);
            assert_eq!(
                v.read(cx)
                    .room_caps_dialog
                    .as_ref()
                    .unwrap()
                    .candidate(cx)
                    .unwrap()
                    .max_hops,
                7
            );
            w.press("escape", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(v.read(cx).room_caps_dialog.is_none());
            assert_eq!(std::fs::read(&path).unwrap(), original);
            assert!(!v.read(cx).kept_drafts.entries()[0].quarantined());
            w.click("edit-room-caps", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            // Actual deferred first-focus plus keyboard step for turn limit.
            let current = v.read(cx).room_caps_dialog.as_ref().unwrap();
            assert!(current.turns.read(cx).focus_handle(cx).is_focused(w));
            w.press("up", cx);
            w.within("room-caps-hops").click("increment", cx);
            w.within("room-caps-revisits").click("decrement", cx);
            w.click("room-caps-return", cx);
            let expected = RelayCaps {
                max_hops: 7,
                max_revisits: 2,
                max_turns: 13,
                allow_return: false,
            };
            assert_eq!(
                v.read(cx)
                    .room_caps_dialog
                    .as_ref()
                    .unwrap()
                    .candidate(cx)
                    .unwrap(),
                expected
            );
            assert_eq!(w.find("room-caps-confirm").disabled(), Some(true));
            w.click("room-caps-review", cx);
            assert!(w.find("room-caps-reviewed").visible());
            assert_eq!(
                v.read(cx)
                    .room_caps_dialog
                    .as_ref()
                    .unwrap()
                    .review
                    .as_ref()
                    .unwrap()
                    .affected_drafts
                    .len(),
                2
            );
            assert_eq!(std::fs::read(&path).unwrap(), original);
            // Exact affected draft IDs must still match. Replacing a kept
            // text in this synthetic fixture invalidates the old review,
            // despite the same count and limits.
            v.update(cx, |v, cx| {
                let old = &v.kept_drafts.entries()[0];
                let id = old.id();
                let pin = old.pin().clone();
                v.kept_drafts.discard(id).unwrap();
                v.kept_drafts
                    .keep(pin, "replacement kept text".into())
                    .unwrap();
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(w.find("room-caps-confirm").disabled(), Some(true));
            w.click("room-caps-review", cx);
            assert_ne!(w.find("room-caps-confirm").disabled(), Some(true));
            // A worker starts between review and confirm: UI and manual stale
            // callback both require the new idle proof, and cannot mutate.
            v.update(cx, |v, cx| {
                v.dot_watch_leases
                    .insert(member, Arc::new(AtomicBool::new(true)));
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(w.find("room-caps-confirm").disabled(), Some(true));
            let dialog = v.read(cx).room_caps_dialog.as_ref().unwrap().handle;
            v.update(cx, |v, cx| v.confirm_room_caps(dialog, w, cx));
            assert_eq!(std::fs::read(&path).unwrap(), original);
            v.update(cx, |v, cx| {
                v.dot_watch_leases.remove(&member);
                cx.notify();
            });
            w.render_frame(cx);
            w.click("room-caps-review", cx);
            assert_ne!(w.find("room-caps-confirm").disabled(), Some(true));
            w.click("room-caps-confirm", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let expected = RelayCaps {
                max_hops: 7,
                max_revisits: 2,
                max_turns: 13,
                allow_return: false,
            };
            let v = v.read(cx);
            assert!(v.room_caps_dialog.is_none());
            assert!(v.selection == Selection::Room(room));
            assert!(v.busy.is_empty() && v.credentials.contains(member));
            assert!(v.group_watch.is_none() && v.dot_watch.is_none() && v.dot_live.is_none());
            assert_eq!(v.data.rooms[0].caps, expected);
            let mut before: serde_json::Value = serde_json::from_slice(&original).unwrap();
            before["rooms"][0]["caps"] = serde_json::to_value(expected).unwrap();
            let after: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            assert_eq!(before, after, "exact caps-only persisted change");
            assert_eq!(serde_json::to_value(&v.data).unwrap(), after);
            assert_eq!(v.kept_drafts.entries().len(), 2);
            assert!(v.kept_drafts.entries().iter().all(|d| d.quarantined()));
            let legacy = v
                .kept_drafts
                .entries()
                .iter()
                .find(|d| d.text() == "legacy future-matching text")
                .unwrap();
            assert!(
                legacy.pin().matches(&v.data, &v.credentials),
                "legacy stale pin now matches new caps but must be quarantined"
            );
            assert!(
                v.kept_drafts
                    .entries()
                    .iter()
                    .any(|d| d.text() == "replacement kept text")
            );
        })
        .unwrap();
        // Change caps back through the actual reviewed UI before a restore
        // attempt. The originally exact route returns, but its text must
        // stay quarantined forever instead of silently becoming sendable.
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click("edit-room-caps", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.press("down", cx);
            w.within("room-caps-hops").click("decrement", cx);
            w.within("room-caps-revisits").click("increment", cx);
            w.click("room-caps-return", cx);
            assert_eq!(
                v.read(cx)
                    .room_caps_dialog
                    .as_ref()
                    .unwrap()
                    .candidate(cx)
                    .unwrap(),
                RelayCaps::default()
            );
            w.click("room-caps-review", cx);
            assert_eq!(
                v.read(cx)
                    .room_caps_dialog
                    .as_ref()
                    .unwrap()
                    .review
                    .as_ref()
                    .unwrap()
                    .affected_drafts
                    .len(),
                0
            );
            w.click("room-caps-confirm", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(v.read(cx).room_caps_dialog.is_none());
            assert_eq!(std::fs::read(&path).unwrap(), original);
            v.update(cx, |v, _| {
                let d = v
                    .kept_drafts
                    .entries()
                    .iter()
                    .find(|d| d.text() == "replacement kept text")
                    .unwrap();
                let pin = d.pin().clone();
                let id = d.id();
                assert!(pin.matches(&v.data, &v.credentials));
                assert!(d.quarantined());
                assert!(
                    v.kept_drafts
                        .restore(id, &pin, &v.data, &v.credentials)
                        .is_err()
                );
                assert!(
                    v.kept_drafts
                        .entries()
                        .iter()
                        .any(|d| d.text() == "replacement kept text")
                );
                assert!(v.kept_drafts.entries().iter().all(|d| d.quarantined()));
            });
        })
        .unwrap();
        cx.run_until_parked();
        let screen = cx.capture_screenshot(handle).unwrap();
        assert!(screen.pixels().any(|p| p.0 != screen.get_pixel(0, 0).0));
    }
}
