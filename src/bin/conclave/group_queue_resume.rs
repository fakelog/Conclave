//! Explicit local resume of remaining never-claimed Dot group targets.
//! Unknown delivery remains in its exact journal; Next is a separate action.
use super::*;
use conclave::group_queue_resume::{GroupQueueResumePin, GroupQueueResumeReview};
use gpui_kit::component::{ActiveTheme as _, WindowExt as _, dialog::DialogId};

#[derive(Clone, PartialEq, Eq)]
struct ResumePin {
    core: GroupQueueResumePin,
    navigation: Id,
    settings: Id,
    context: Id,
}
pub(super) struct GroupQueueResumeDialog {
    handle: DialogId,
    pin: ResumePin,
    review: GroupQueueResumeReview,
}
impl View {
    fn group_queue_resume_route_ok(&self, room: Id) -> bool {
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
            && self.group_queue_removal_dialog.is_none()
            && self.group_preview_dialog.is_none()
            && self.saved_document.is_none()
            && !self.group_text_reference_active()
    }
    fn group_queue_resume_pin(&self, room: Id) -> Option<ResumePin> {
        if !self.group_queue_resume_route_ok(room) {
            return None;
        }
        Some(ResumePin {
            core: GroupQueueResumePin::capture(
                &self.data,
                &self.credentials,
                room,
                &self.room_caps_busy_ids(),
            )
            .ok()?,
            navigation: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
            context: self.workspace_context_generation,
        })
    }
    pub(super) fn group_queue_resume_button(&self, room: Id, cx: &mut Context<Self>) -> Button {
        let pin = self.group_queue_resume_pin(room);
        let available = pin.is_some() && self.group_queue_resume_dialog.is_none();
        Button::new("group-queue-resume")
            .small()
            .outline()
            .label("Resume remaining queue")
            .accessibility_label("Resume remaining queue without retrying unknown delivery")
            .disabled(!available)
            .tooltip(if available {
                "Review the untouched remaining targets. Nothing is sent; Send next stays separate."
            } else {
                "Requires a verified never-claimed Dot queue after unknown delivery, stopped group observation, and no active workers."
            })
            .on_click(cx.listener(move|v,_,w,cx|{
                if let Some(pin)=pin.as_ref(){v.open_group_queue_resume(pin,w,cx)}
            }))
    }
    fn open_group_queue_resume(&mut self, pin: &ResumePin, w: &mut Window, cx: &mut Context<Self>) {
        if self.group_queue_resume_dialog.is_some()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.group_queue_resume_pin(pin.core.room()).as_ref() != Some(pin)
        {
            return;
        }
        let review = match GroupQueueResumeReview::prepare(
            pin.core.clone(),
            &self.data,
            &self.credentials,
            &self.room_caps_busy_ids(),
        ) {
            Ok(review) => review,
            Err(error) => {
                self.status = format!("Queue not resumed: {error}.");
                cx.notify();
                return;
            }
        };
        let review_id = review.id();
        let room_name = review.pin().room_name().to_owned();
        let count = review.pin().count();
        let targets = review.pin().targets().to_vec();
        let next = review.pin().head_account().name.clone();
        let weak = cx.weak_entity();
        let opening = std::rc::Rc::new(std::cell::Cell::new(None));
        let close_id = opening.clone();
        let handle=w.open_dialog(cx,move|dialog,window,app|{
            let Some(handle)=close_id.get() else {return dialog;};
            let available=weak.upgrade().is_some_and(|entity|entity.read(app).group_queue_resume_current(handle,review_id));
            let cancel=weak.clone();
            let confirm=weak.clone();
            let on_close=weak.clone();
            let heading=format!("{room_name}: {count} never-claimed remaining target(s)");
            let next_label=format!("Next target after resume: {next}");
            dialog.title("Resume remaining queue?")
                .width(window.rem_size()*34.)
                .overlay_closable(false)
                .child(v_flex().id("group-queue-resume-review").gap_2().min_h_0()
                    .max_h(window.rem_size()*18.).overflow_y_scroll()
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(heading.clone().test_text(heading)))
                    .child(div().text_sm().child("The previous delivery stays Unknown in its journal. It will not be retried.".test_text("The previous delivery stays Unknown in its journal. It will not be retried.")))
                    .child(div().text_xs().text_color(app.theme().muted_foreground).child("Only the local pause is cleared. Remaining targets, order, prompts and all history stay unchanged. Nothing is sent; Send next is a separate action. Observation remains stopped.".test_text("Only the local pause is cleared. Remaining targets, order, prompts and all history stay unchanged. Nothing is sent; Send next is a separate action. Observation remains stopped.")))
                    .child(div().text_sm().child(next_label.clone().test_text(next_label)))
                    .children(targets.iter().enumerate().map(|(i,name)|{
                        let label=format!("{}. {name}",i+1);
                        div().id(SharedString::from(format!("group-queue-resume-target-{i}"))).text_sm().child(label.clone().test_text(label)).test_support()
                    }))
                    .test_support())
                .footer(h_flex().gap_2().flex_wrap()
                    .child(Button::new("group-queue-resume-cancel").label("Cancel").on_click(move|_,w,app|{
                        let _=cancel.update(app,|v,cx|v.close_group_queue_resume_handle(handle,review_id,w,cx));
                    }))
                    .child(Button::new("group-queue-resume-confirm").primary().label("Resume locally").disabled(!available).on_click(move|_,w,app|{
                        let _=confirm.update(app,|v,cx|v.confirm_group_queue_resume(handle,review_id,w,cx));
                    })))
                .on_close(move|_,_,app|{
                    let _=on_close.update(app,|v,cx|{
                        if v.group_queue_resume_dialog.as_ref().is_some_and(|d|d.handle==handle && d.review.id()==review_id){
                            v.group_queue_resume_dialog=None;
                            cx.notify();
                        }
                    });
                })
        });
        opening.set(Some(handle));
        self.group_queue_resume_dialog = Some(GroupQueueResumeDialog {
            handle,
            pin: pin.clone(),
            review,
        });
        cx.notify();
    }
    fn group_queue_resume_current(&self, handle: DialogId, review_id: Id) -> bool {
        self.group_queue_resume_dialog.as_ref().is_some_and(|d| {
            d.handle == handle
                && d.review.id() == review_id
                && self.group_queue_resume_pin(d.pin.core.room()).as_ref() == Some(&d.pin)
        })
    }
    fn close_group_queue_resume_handle(
        &mut self,
        handle: DialogId,
        review_id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .group_queue_resume_dialog
            .as_ref()
            .is_some_and(|d| d.handle == handle && d.review.id() == review_id)
        {
            self.group_queue_resume_dialog = None;
            w.close_dialog_by_id(handle, cx);
            cx.notify();
        }
    }
    pub(super) fn close_group_queue_resume(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some((handle, review_id)) = self
            .group_queue_resume_dialog
            .as_ref()
            .map(|d| (d.handle, d.review.id()))
        {
            self.close_group_queue_resume_handle(handle, review_id, w, cx);
        }
    }
    fn confirm_group_queue_resume(
        &mut self,
        handle: DialogId,
        review_id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.group_queue_resume_current(handle, review_id) {
            return;
        }
        let busy = self.room_caps_busy_ids();
        let Some(dialog) = self.group_queue_resume_dialog.take() else {
            return;
        };
        self.status=match self.store.confirm_group_queue_resume(&mut self.data,&self.credentials,&dialog.review,review_id,&busy){
            Ok(())=>"Remaining queue resumed locally. Unknown delivery kept; nothing retried or sent. Use Send next separately.".into(),
            Err(error)=>format!("Queue not resumed: {error}."),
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
        panic!("Cannot reveal exact resume control {id}");
    }

    #[::core::prelude::v1::test]
    fn native_group_resume_remaining_queue_without_retry_or_send() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            std::thread::Builder::new()
                .name(format!("group-queue-resume-{width}"))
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
        for name in ["Alpha", "Beta", "Gamma"] {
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
        let prompt = "Exact public queue prompt Ω";
        data.rooms[0].submit(prompt.into(), &members).unwrap();
        store.save(&data).unwrap();
        // Real local durable claim; then mirror the existing ambiguous
        // completion's local transition/fail, with no Adapter construction
        // or invocation in this desktop fixture.
        let dispatch = store
            .claim_dot_room_turn(&mut data, group, true)
            .unwrap()
            .unwrap();
        let unknown = dispatch.turn();
        assert_eq!(dispatch.account().id, members[0]);
        drop(dispatch);
        data.transition(members[0], unknown, Delivery::Unknown)
            .unwrap();
        data.rooms[0].fail(unknown, true).unwrap();
        store.save(&data).unwrap();
        assert_eq!(data.rooms[0].paused, Some(PauseReason::DeliveryUnknown));
        assert_eq!(data.rooms[0].queue.len(), 2);
        let pin =
            GroupQueueResumePin::capture(&data, &Credentials::default(), group, &BTreeSet::new())
                .unwrap();
        assert_eq!(pin.targets(), &["Beta".to_owned(), "Gamma".to_owned()]);
        let mut expected = data.clone();
        expected.rooms[0].paused = None;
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
        let (old_handle,old_review)=cx.update_window(window,|_,w,cx|{
            view.update(cx,|v,cx|{
                v.navigate(Selection::Room(group),w,cx);
                v.inspector=true;
                assert!(v.group_watch.is_some() && v.credentials.is_empty());
                cx.notify();
            });
            w.render_frame(cx);
            crate::open_inspector_section(w,"room-dispatch-section",cx);
            w.render_frame(cx);
            reveal(w,"group-queue-resume".into(),cx);
            assert_eq!(w.find("group-queue-resume").disabled(),Some(true));
            assert!(w.try_find("next-group-target").is_none());
            reveal(w,"observe-group".into(),cx);
            w.click("observe-group",cx);
            w.render_frame(cx);
            assert!(view.read(cx).group_watch.is_none());
            reveal(w,"group-queue-resume".into(),cx);
            assert_ne!(w.find("group-queue-resume").disabled(),Some(true));
            w.click("group-queue-resume",cx);
            w.render_frame(cx);
            let d=view.read(cx).group_queue_resume_dialog.as_ref().unwrap();
            assert_eq!(d.review.pin().count(),2);
            assert_eq!(d.review.pin().head_account().id,members[1]);
            let old=(d.handle,d.review.id());
            let texts=gpui_kit::base::test_support::texts(w);
            assert!(texts.iter().any(|t|t.visible()&&t.text()=="The previous delivery stays Unknown in its journal. It will not be retried."));
            assert!(texts.iter().any(|t|t.visible()&&t.text()=="Next target after resume: Beta"));
            assert_eq!(std::fs::read(&path).unwrap(),original);
            w.click("group-queue-resume-cancel",cx);
            w.render_frame(cx);
            assert!(view.read(cx).group_queue_resume_dialog.is_none());
            assert_eq!(std::fs::read(&path).unwrap(),original);
            old
        }).unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            reveal(w, "group-queue-resume".into(), cx);
            w.click("group-queue-resume", cx);
            w.render_frame(cx);
            let d = view.read(cx).group_queue_resume_dialog.as_ref().unwrap();
            let current = (d.handle, d.review.id());
            assert_ne!(current.1, old_review);
            view.update(cx, |v, cx| {
                v.confirm_group_queue_resume(old_handle, old_review, w, cx);
                v.close_group_queue_resume_handle(old_handle, old_review, w, cx);
                assert_eq!(
                    v.group_queue_resume_dialog.as_ref().unwrap().review.id(),
                    current.1
                );
                v.toggle_group_watch(group, cx);
                assert!(v.group_watch.is_none());
                v.data.rooms[0].queue.front_mut().unwrap().prompt.push('!');
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(w.find("group-queue-resume-confirm").disabled(), Some(true));
            view.update(cx, |v, cx| {
                v.confirm_group_queue_resume(current.0, current.1, w, cx)
            });
            assert_eq!(std::fs::read(&path).unwrap(), original);
            assert_eq!(
                view.read(cx).data.rooms[0].paused,
                Some(PauseReason::DeliveryUnknown)
            );
            w.click("group-queue-resume-cancel", cx);
            w.render_frame(cx);
            view.update(cx, |v, cx| {
                v.data.rooms[0].queue.front_mut().unwrap().prompt = prompt.into();
                cx.notify();
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            reveal(w, "group-queue-resume".into(), cx);
            w.click("group-queue-resume", cx);
            w.render_frame(cx);
            assert!(w.find("group-queue-resume-confirm").visible());
            assert_ne!(w.find("group-queue-resume-confirm").disabled(), Some(true));
            w.click("group-queue-resume-confirm", cx);
            w.render_frame(cx);
            let v = view.read(cx);
            assert!(v.group_queue_resume_dialog.is_none());
            assert!(
                v.group_watch.is_none()
                    && v.busy.is_empty()
                    && v.group_observation_leases.is_empty()
                    && v.credentials.is_empty()
            );
            assert_eq!(
                v.data
                    .messages(members[0])
                    .iter()
                    .find(|m| m.id == unknown)
                    .unwrap()
                    .delivery,
                Delivery::Unknown
            );
            assert_eq!(
                serde_json::to_vec(&v.data).unwrap(),
                serde_json::to_vec(&expected).unwrap()
            );
            // Inspect exact on-disk snapshot without triggering the separate
            // restart recovery policy which deliberately clears pending turns.
            let persisted: Snapshot =
                serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            assert_eq!(
                serde_json::to_vec(&persisted).unwrap(),
                serde_json::to_vec(&expected).unwrap()
            );
            assert!(w.try_find("group-queue-resume").is_none());
            reveal(w, "next-group-target".into(), cx);
            assert!(w.find("next-group-target").visible());
            assert_eq!(w.find("next-group-target").label(), Some("Send next: Beta"));
            // Never click Next in this fixture.
        })
        .unwrap();
    }
}
