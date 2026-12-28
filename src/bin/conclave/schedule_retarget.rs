//! Explicit target-only schedule editor. No dispatch, recurrence change or
//! implicit resume. Source: BotArk schedule editor target field.
use super::*;
use conclave::{
    schedule::Schedule,
    schedule_retarget::{
        ScheduleRetargetForm, ScheduleRetargetReview, schedule_retarget_destination,
        schedule_retarget_eligible,
    },
};
use gpui_kit::component::{
    ActiveTheme as _, WindowExt as _,
    dialog::DialogId,
    form::Field,
    searchable_list::SearchableListItem,
    select::{Select, SelectState},
};

#[derive(Clone, PartialEq, Eq)]
struct OpenPin {
    original: Arc<Schedule>,
    schedule_view: Id,
    route_generation: Id,
    credential_generation: Option<Id>,
}

#[derive(Clone)]
struct Destination {
    account: Account,
    credential_generation: Option<Id>,
}

impl SearchableListItem for Destination {
    type Value = Id;
    fn title(&self) -> SharedString {
        format!("{} · {}", self.account.name, self.account.id).into()
    }
    fn value(&self) -> &Id {
        &self.account.id
    }
}

pub(super) struct ScheduleRetargetDialog {
    handle: DialogId,
    pin: OpenPin,
    destinations: Vec<Destination>,
    selected: Entity<SelectState<Vec<Destination>>>,
    review: Option<ScheduleRetargetReview>,
    error: Option<String>,
}

fn route_label(a: &Account) -> String {
    format!(
        "{} ({}) · Profile {} · Room {} · Workspace {}{}",
        a.name,
        a.id,
        a.remote_profile.as_deref().unwrap_or("unselected"),
        a.remote_room.as_deref().unwrap_or("unselected"),
        a.dot_account_id.as_deref().unwrap_or("default"),
        if a.model.is_empty() {
            String::new()
        } else {
            format!(" · Model {}", a.model)
        }
    )
}

impl View {
    fn schedule_retarget_scope_idle(&self) -> bool {
        self.selection == Selection::Schedules
            && !self.app_settings_open
            && !self.group_management
            && !self.adding
            && !self.room_creating
            && !self.vault_busy
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
            && self.install_account_dialog.is_none()
            && self.clear_account_dialog.is_none()
            && self.rename_dialog.is_none()
            && self.metadata_dialog.is_none()
            && self.schedule_edit.is_none()
            && self.schedule_timing_edit.is_none()
            && self.schedule_calendar.is_none()
            && self.schedule_create_review.is_none()
            && self.schedule_timing_review.is_none()
            && self.schedule_delete_dialog.is_none()
            && self.paused_schedule_run_dialog.is_none()
    }
    fn schedule_retarget_pin(&self, row: &Schedule) -> Option<OpenPin> {
        if !self.schedule_retarget_scope_idle()
            || !schedule_retarget_eligible(&self.data, row, conclave::now_ms())
        {
            return None;
        }
        Some(OpenPin {
            original: Arc::new(row.clone()),
            schedule_view: self.schedule_name_edit_route_generation,
            route_generation: self.schedule_row_action_generation,
            credential_generation: self.credentials.generation(row.target.id),
        })
    }
    fn schedule_retarget_pin_current(&self, pin: &OpenPin) -> bool {
        self.schedule_retarget_pin(&pin.original).as_ref() == Some(pin)
    }
    pub(super) fn schedule_retarget_button(
        &self,
        row: &Schedule,
        cx: &mut Context<Self>,
    ) -> Button {
        let pin = self.schedule_retarget_pin(row);
        Button::new(SharedString::from(format!("schedule-retarget-{}", row.id)))
            .label("Change target")
            .disabled(pin.is_none() || self.schedule_retarget_dialog.is_some())
            .on_click(cx.listener(move |v, _, w, cx| {
                if let Some(pin) = pin.as_ref() {
                    v.open_schedule_retarget(pin, w, cx)
                }
            }))
    }
    fn schedule_retarget_dialog_matches(&self, handle: DialogId) -> bool {
        self.schedule_retarget_dialog
            .as_ref()
            .is_some_and(|d| d.handle == handle)
    }
    fn selected_schedule_retarget(
        &self,
        d: &ScheduleRetargetDialog,
        cx: &App,
    ) -> Option<ScheduleRetargetForm> {
        if !self.schedule_retarget_pin_current(&d.pin) {
            return None;
        }
        let target = d.selected.read(cx).selected_value().copied()?;
        let dest = d.destinations.iter().find(|p| p.account.id == target)?;
        if self.data.account(target).ok() != Some(&dest.account)
            || self.credentials.generation(target) != dest.credential_generation
            || !schedule_retarget_destination(
                &self.data,
                &d.pin.original,
                target,
                conclave::now_ms(),
            )
        {
            return None;
        }
        Some(ScheduleRetargetForm {
            schedule: d.pin.original.id,
            target,
        })
    }
    fn schedule_retarget_review_current(&self, d: &ScheduleRetargetDialog, cx: &App) -> bool {
        self.selected_schedule_retarget(d, cx).is_some_and(|form| {
            d.review
                .as_ref()
                .is_some_and(|r| r.current(&self.data, &self.credentials, form, conclave::now_ms()))
        })
    }
    fn open_schedule_retarget(&mut self, pin: &OpenPin, w: &mut Window, cx: &mut Context<Self>) {
        if self.schedule_retarget_dialog.is_some()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || !self.schedule_retarget_pin_current(pin)
        {
            return;
        }
        let now = conclave::now_ms();
        let destinations: Vec<_> = self
            .data
            .accounts
            .iter()
            .filter(|a| schedule_retarget_destination(&self.data, &pin.original, a.id, now))
            .map(|a| Destination {
                account: a.clone(),
                credential_generation: self.credentials.generation(a.id),
            })
            .collect();
        if destinations.is_empty() {
            self.status = "No distinct eligible direct Dot destination. Schedule unchanged.".into();
            cx.notify();
            return;
        }
        let selected = cx.new(|cx| SelectState::new(destinations.clone(), None, w, cx));
        cx.observe(&selected, |v, changed, cx| {
            if let Some(d) = v
                .schedule_retarget_dialog
                .as_mut()
                .filter(|d| d.selected.entity_id() == changed.entity_id())
            {
                let selected = changed.read(cx).selected_value().copied();
                if d.review
                    .as_ref()
                    .is_some_and(|r| Some(r.candidate().target.id) != selected)
                {
                    d.review = None;
                }
                d.error = None;
            }
            cx.notify();
        })
        .detach();
        let weak = cx.weak_entity();
        let cell = std::rc::Rc::new(std::cell::Cell::new(None));
        let close_id = cell.clone();
        let handle = w.open_dialog(cx, move |dialog, window, app| {
            let Some(handle) = close_id.get() else {
                return dialog;
            };
            let body = weak.upgrade().map(|e| {
                e.update(app, |v, cx| {
                    if !v.schedule_retarget_dialog_matches(handle) {
                        return div().into_any_element();
                    }
                    v.schedule_retarget_body(cx).into_any_element()
                })
            });
            let footer = weak.upgrade().map(|e| {
                e.update(app, |v, cx| {
                    if !v.schedule_retarget_dialog_matches(handle) {
                        return div().into_any_element();
                    }
                    let d = v.schedule_retarget_dialog.as_ref().unwrap();
                    let selected = v.selected_schedule_retarget(d, cx);
                    let approval = d
                        .review
                        .as_ref()
                        .filter(|_| v.schedule_retarget_review_current(d, cx))
                        .map(|r| r.id());
                    h_flex()
                        .gap_2()
                        .flex_wrap()
                        .child(
                            Button::new("schedule-retarget-cancel")
                                .label("Cancel")
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    v.close_schedule_retarget(handle, w, cx)
                                })),
                        )
                        .child(
                            Button::new("schedule-retarget-review")
                                .label("Review target")
                                .disabled(selected.is_none() || approval.is_some())
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    if let Some(form) = selected {
                                        v.review_schedule_retarget(handle, form, cx)
                                    }
                                })),
                        )
                        .child(
                            Button::new("schedule-retarget-confirm")
                                .label("Save new target (paused)")
                                .primary()
                                .disabled(approval.is_none())
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    if let (Some(form), Some(approved)) = (selected, approval) {
                                        v.confirm_schedule_retarget_dialog(
                                            handle, form, approved, w, cx,
                                        )
                                    }
                                })),
                        )
                        .into_any_element()
                })
            });
            let on_close = weak.clone();
            dialog
                .title("Change paused schedule target")
                .width((window.viewport_size().width - px(48.)).clamp(px(300.), px(560.)))
                .overlay_closable(false)
                .child(body.unwrap_or_else(|| div().into_any_element()))
                .footer(footer.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, _, app| {
                    let _ = on_close.update(app, |v, cx| {
                        if v.schedule_retarget_dialog_matches(handle) {
                            v.schedule_retarget_dialog = None;
                            cx.notify();
                        }
                    });
                })
        });
        cell.set(Some(handle));
        self.schedule_retarget_dialog = Some(ScheduleRetargetDialog {
            handle,
            pin: pin.clone(),
            destinations,
            selected,
            review: None,
            error: None,
        });
        cx.notify();
    }
    fn schedule_retarget_body(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = v_flex()
            .id("schedule-retarget-dialog")
            .gap_2()
            .test_support();
        let Some(d) = self.schedule_retarget_dialog.as_ref() else {
            return panel;
        };
        let original = &d.pin.original;
        panel
            .child(div().font_weight(FontWeight::SEMIBOLD).child(original.name.clone()))
            .child(div().text_xs().child(original.recurrence_label()))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Only the target of this unused schedule changes. It remains paused; Resume or Rearm is a separate action."))
            .child(div().text_xs().child({let label=format!("Current target: {}",route_label(&original.target));label.clone().test_text(label)}))
            .child(Field::new().label("New target").required(true)
                .child(Select::new(&d.selected).id("schedule-retarget-target").placeholder("Choose direct Dot account")
                    .disabled(!self.schedule_retarget_pin_current(&d.pin))))
            .when_some(d.review.as_ref(),|p,r|{
                p.child(v_flex().id("schedule-retarget-reviewed").gap_1().p_2().rounded_md().border_1().border_color(cx.theme().border)
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Review exact new target"))
                    .child(div().text_xs().child({let label=format!("New target: {}",route_label(&r.candidate().target));label.clone().test_text(label)}))
                    .child(div().text_xs().child(if r.destination_credential_available(){"Current destination credential generation pinned."}else{"Destination has no session credential loaded."}))
                    .child(div().id("schedule-retarget-prompt").max_h(px(120.)).overflow_y_scroll().child(div().text_sm().child(r.original().prompt.clone().test_text(r.original().prompt.clone()))).test_support())
                    .child(div().text_xs().child("No upcoming run (remains paused)."))
                    .when(!self.schedule_retarget_review_current(d,cx),|p|p.child(div().text_xs().text_color(cx.theme().danger).child("Review expired; cancel and reopen.")))
                    .test_support())
            })
            .when_some(d.error.as_ref(),|p,e|p.child(div().text_xs().text_color(cx.theme().danger).child(e.clone())))
    }
    fn review_schedule_retarget(
        &mut self,
        handle: DialogId,
        form: ScheduleRetargetForm,
        cx: &mut Context<Self>,
    ) {
        if !self.schedule_retarget_dialog_matches(handle) {
            return;
        }
        let Some(d) = self.schedule_retarget_dialog.as_ref() else {
            return;
        };
        if self.selected_schedule_retarget(d, cx) != Some(form)
            || self.schedule_retarget_review_current(d, cx)
        {
            // A callback painted for another selection may not erase or
            // replace the newer exact review.
            return;
        }
        let result = ScheduleRetargetReview::prepare(
            &self.data,
            &self.credentials,
            form,
            conclave::now_ms(),
        );
        let d = self.schedule_retarget_dialog.as_mut().unwrap();
        match result {
            Ok(r) => {
                d.review = Some(r);
                d.error = None;
            }
            Err(e) => {
                d.review = None;
                d.error = Some(format!("Target not reviewed: {e}"));
            }
        }
        cx.notify();
    }
    fn close_schedule_retarget(
        &mut self,
        handle: DialogId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.schedule_retarget_dialog_matches(handle) {
            self.schedule_retarget_dialog = None;
            w.close_dialog_by_id(handle, cx);
            cx.notify();
        }
    }
    pub(super) fn close_current_schedule_retarget(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(handle) = self.schedule_retarget_dialog.as_ref().map(|d| d.handle) {
            self.close_schedule_retarget(handle, w, cx);
        }
    }
    fn confirm_schedule_retarget_dialog(
        &mut self,
        handle: DialogId,
        form: ScheduleRetargetForm,
        approved: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.schedule_retarget_dialog_matches(handle)
            || !w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
        {
            return;
        }
        let Some(d) = self.schedule_retarget_dialog.as_ref() else {
            return;
        };
        if d.review.as_ref().is_none_or(|r| r.id() != approved)
            || self.selected_schedule_retarget(d, cx) != Some(form)
            || !self.schedule_retarget_review_current(d, cx)
        {
            return;
        }
        let review = self
            .schedule_retarget_dialog
            .as_mut()
            .unwrap()
            .review
            .take()
            .unwrap();
        match self.store.confirm_schedule_retarget(
            &mut self.data,
            &self.credentials,
            review,
            form,
            conclave::now_ms(),
            approved,
        ) {
            Ok(_) => {
                self.status = "Target changed. Schedule remains paused; nothing sent.".into();
                self.close_schedule_retarget(handle, w, cx);
                self.reconcile_local_drafts();
            }
            Err(e) => {
                if let Some(d) = self.schedule_retarget_dialog.as_mut() {
                    d.error = Some(format!("Target not changed: {e}. Review again."));
                }
                cx.notify();
            }
        }
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::{component::IndexPath, test::TestWindowExt};
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn native_schedule_retarget_exact_review_remains_paused() {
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
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let path = store.path().to_owned();
        let mut state = Snapshot::default();
        let mut ids = Vec::new();
        for (i, name) in ["Source Dot", "Destination B", "Destination C"]
            .iter()
            .enumerate()
        {
            let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("fixture-profile-{i}"));
            a.remote_room = Some(format!("fixture-room-{i}"));
            ids.push(a.id);
            state.add_account(a).unwrap();
        }
        let (a, b, c) = (ids[0], ids[1], ids[2]);
        let mut original = Schedule::new(
            state.account(a).unwrap().clone(),
            "Unused local schedule",
            "Exact scheduled private prompt",
            conclave::now_ms(),
            1440,
            Some(60),
        )
        .unwrap();
        original.pause();
        let sid = original.id;
        state.add_schedule(original.clone()).unwrap();
        store.save(&state).unwrap();
        let baseline = std::fs::read(&path).unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
        let mut cx = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(gpui_kit::init);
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
                    let v = cx.new(move |cx| View::new(store, state, w, cx));
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        cx.run_until_parked();
        let window = cx.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.navigate(Selection::Schedules, w, cx);
            })
        })
        .unwrap();
        cx.run_until_parked();
        let settle = |cx: &mut gpui_kit::HeadlessAppContext| {
            cx.advance_clock(std::time::Duration::from_secs(1));
            cx.run_until_parked();
        };
        let row = SharedString::from(format!("schedule-retarget-{sid}"));
        let open = |cx: &mut gpui_kit::HeadlessAppContext| {
            cx.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                for _ in 0..18 {
                    let target = w.find(row.clone());
                    let pane = w.find("schedule-list").bounds();
                    let bounds = target.bounds();
                    let center = bounds.center();
                    assert!(
                        bounds.origin.x >= pane.origin.x
                            && bounds.origin.x + bounds.size.width
                                <= pane.origin.x + pane.size.width
                    );
                    if target.visible()
                        && center.y >= pane.origin.y + px(2.)
                        && center.y <= pane.origin.y + pane.size.height - px(2.)
                    {
                        assert_ne!(target.disabled(), Some(true));
                        w.click(row.clone(), cx);
                        return;
                    }
                    w.scroll(
                        "schedule-list",
                        gpui_kit::ScrollDelta::Pixels(point(px(0.), pane.center().y - center.y)),
                        cx,
                    );
                    w.render_frame(cx);
                }
                panic!("retarget row unavailable");
            })
            .unwrap();
            settle(cx);
            cx.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                assert!(w.find("schedule-retarget-dialog").visible());
                assert_eq!(w.find("schedule-retarget-confirm").disabled(), Some(true));
                let v = view.read(cx);
                let d = v.schedule_retarget_dialog.as_ref().unwrap();
                assert_eq!(
                    d.destinations
                        .iter()
                        .map(|x| x.account.id)
                        .collect::<Vec<_>>(),
                    vec![b, c]
                );
                assert!(d.selected.read(cx).selected_value().is_none());
            })
            .unwrap();
        };
        let choose = |cx: &mut gpui_kit::HeadlessAppContext, index: usize, target: Id| {
            cx.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                w.click("schedule-retarget-target", cx);
                w.render_frame(cx);
                w.click(
                    SharedString::from(format!("list-item-{}", IndexPath::new(index))),
                    cx,
                );
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                let v = view.read(cx);
                let d = v.schedule_retarget_dialog.as_ref().unwrap();
                assert_eq!(d.selected.read(cx).selected_value().copied(), Some(target));
                assert_eq!(w.find("schedule-retarget-confirm").disabled(), Some(true));
            })
            .unwrap();
        };
        let review = |cx: &mut gpui_kit::HeadlessAppContext, target: Id| {
            cx.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                w.click("schedule-retarget-review", cx);
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                assert!(w.find("schedule-retarget-reviewed").visible());
                assert_ne!(w.find("schedule-retarget-confirm").disabled(), Some(true));
                let v = view.read(cx);
                let d = v.schedule_retarget_dialog.as_ref().unwrap();
                let r = d.review.as_ref().unwrap();
                assert_eq!(r.candidate().target.id, target);
                assert_eq!(r.candidate().next_at_ms, None);
                assert!(
                    gpui_kit::base::test_support::texts(w)
                        .iter()
                        .any(|t| t.visible()
                            && t.text()
                                == format!("New target: {}", route_label(&r.candidate().target)))
                );
                (
                    d.handle,
                    ScheduleRetargetForm {
                        schedule: sid,
                        target,
                    },
                    r.id(),
                )
            })
            .unwrap()
        };
        open(&mut cx);
        choose(&mut cx, 0, b);
        let old = review(&mut cx, b);
        choose(&mut cx, 1, c);
        let fresh = review(&mut cx, c);
        assert_ne!(old.2, fresh.2);
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.review_schedule_retarget(old.0, old.1, cx);
                v.confirm_schedule_retarget_dialog(old.0, old.1, old.2, w, cx);
                assert_eq!(
                    v.schedule_retarget_dialog
                        .as_ref()
                        .unwrap()
                        .review
                        .as_ref()
                        .unwrap()
                        .id(),
                    fresh.2
                );
                assert_eq!(v.data.schedules[0], original);
            });
            assert_eq!(std::fs::read(&path).unwrap(), baseline);
            w.click("schedule-retarget-cancel", cx);
        })
        .unwrap();
        settle(&mut cx);

        open(&mut cx);
        choose(&mut cx, 0, b);
        let stale = review(&mut cx, b);
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                // No real credential or provider operation. This session
                // scope ABA must still invalidate the earlier authorization.
                v.credentials
                    .set(b, "synthetic-retarget-test-only".into())
                    .unwrap();
                v.reconcile_local_drafts();
                v.credentials.remove(b);
                v.reconcile_local_drafts();
                v.confirm_schedule_retarget_dialog(stale.0, stale.1, stale.2, w, cx);
                assert_eq!(v.data.schedules[0], original);
            });
            assert_eq!(std::fs::read(&path).unwrap(), baseline);
            w.render_frame(cx);
            assert_eq!(w.find("schedule-retarget-confirm").disabled(), Some(true));
            view.update(cx, |v, cx| v.navigate(Selection::Workspace, w, cx));
            assert!(view.read(cx).schedule_retarget_dialog.is_none());
            view.update(cx, |v, cx| v.navigate(Selection::Schedules, w, cx));
        })
        .unwrap();
        settle(&mut cx);

        open(&mut cx);
        choose(&mut cx, 0, b);
        let exact = review(&mut cx, b);
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.confirm_schedule_retarget_dialog(stale.0, stale.1, stale.2, w, cx);
                v.close_schedule_retarget(stale.0, w, cx);
                assert_eq!(
                    v.schedule_retarget_dialog
                        .as_ref()
                        .unwrap()
                        .review
                        .as_ref()
                        .unwrap()
                        .id(),
                    exact.2
                );
                assert_eq!(v.data.schedules[0], original);
            });
            assert_eq!(std::fs::read(&path).unwrap(), baseline);
            w.render_frame(cx);
            w.click("schedule-retarget-confirm", cx);
            let v = view.read(cx);
            assert!(v.schedule_retarget_dialog.is_none());
            let mut expected = original.clone();
            expected.target = v.data.account(b).unwrap().clone();
            assert_eq!(v.data.schedules[0], expected);
            assert_eq!(v.store.load().unwrap().schedules[0], expected);
            assert!(!expected.due(u64::MAX));
            assert!(
                v.data.messages(a).is_empty()
                    && v.data.messages(b).is_empty()
                    && v.data.messages(c).is_empty()
            );
            assert!(
                v.busy.is_empty() && v.credentials.is_empty() && v.schedule_test_worker.is_none()
            );
        })
        .unwrap();
    }
}
