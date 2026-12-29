//! Workspace Quick brief, a local draft handoff rather than BotArk's immediate
//! provider submission. No stored brief, route fallback, dispatch or observation.
use super::*;
use conclave::local_drafts::{DraftTarget, RoutePin};
use gpui_kit::component::{
    WindowExt as _,
    input::InputEvent,
    select::{Select, SelectEvent, SelectItem, SelectState},
};

const MAX_BRIEF_BYTES: usize = conclave::local_drafts::MAX_DRAFT_BYTES;

#[derive(Clone, PartialEq, Eq)]
struct BriefChoice {
    target: DraftTarget,
    pin: Option<RoutePin>,
    title: SharedString,
    unavailable: bool,
}
impl SelectItem for BriefChoice {
    type Value = DraftTarget;
    fn value(&self) -> &DraftTarget {
        &self.target
    }
    fn title(&self) -> SharedString {
        self.title.clone()
    }
    fn disabled(&self) -> bool {
        self.unavailable
    }
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct BriefActionPin {
    route: RoutePin,
    revision: Id,
    scope_generation: Id,
    settings_generation: Id,
    text_sha: [u8; 32],
}
fn digest(text: &str) -> [u8; 32] {
    ring::digest::digest(&ring::digest::SHA256, text.as_bytes())
        .as_ref()
        .try_into()
        .expect("SHA256 length")
}
pub(super) struct QuickBriefState {
    input: Entity<TextareaState>,
    select: Entity<SelectState<Vec<BriefChoice>>>,
    choices: Vec<BriefChoice>,
    revision: Id,
    error: Option<&'static str>,
}
impl QuickBriefState {
    pub(super) fn new(w: &mut Window, cx: &mut Context<View>) -> Self {
        let input = cx.new(|cx| {
            TextareaState::new(w, cx).placeholder("What should this bot or group work on?")
        });
        let select = cx.new(|cx| SelectState::new(Vec::<BriefChoice>::new(), None, w, cx));
        cx.subscribe(&input, |view, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                view.quick_brief.revision = Id::new_v4();
                view.quick_brief.error = None;
                cx.notify();
            }
        })
        .detach();
        Self {
            input,
            select,
            choices: vec![],
            revision: Id::new_v4(),
            error: None,
        }
    }
    pub(super) fn lifecycle_draft_pending(&self, cx: &App) -> bool {
        !self.input.read(cx).value().trim().is_empty()
    }
    // Retire pre-transition choices without touching the user's text or
    // selecting a restored account. The next workspace render rebuilds choices.
    pub(super) fn invalidate_lifecycle_choices(&mut self, w: &mut Window, cx: &mut Context<View>) {
        self.revision = Id::new_v4();
        self.error = None;
        self.choices.clear();
        self.select = cx.new(|cx| SelectState::new(Vec::<BriefChoice>::new(), None, w, cx));
    }
    fn selected(&self, cx: &App) -> Option<&BriefChoice> {
        let selected = self.select.read(cx).selected_value()?;
        self.choices
            .iter()
            .find(|choice| &choice.target == selected)
    }
}
impl View {
    fn quick_brief_target_idle(&self, target: DraftTarget) -> bool {
        match target {
            DraftTarget::Direct(id) => !self.direct_dot_send_blocked(id),
            DraftTarget::Group(id) => self
                .data
                .rooms
                .iter()
                .find(|room| room.id == id)
                .is_some_and(|room| {
                    room.paused.is_none()
                        && !self.group_watch.is_some_and(|(group, _, _, _)| group == id)
                        && room
                            .members
                            .iter()
                            .all(|member| !self.outbound_session_busy(*member, false))
                        && conclave::room_dispatch_fence::require_release(
                            &self.data,
                            id,
                            &room.members,
                            &self.ownership_busy_ids(),
                        )
                        .is_ok()
                }),
        }
    }
    fn quick_brief_choices(&self) -> Vec<BriefChoice> {
        let mut targets = Vec::new();
        let direct = self.data.accounts.iter().filter(|a| {
            a.provider == Provider::Dot
                && self
                    .data
                    .active_account_for(a, conclave::active_route::RouteUse::Direct)
                    .is_ok()
        });
        for (index, account) in direct.enumerate() {
            let target = DraftTarget::Direct(account.id);
            let pin = RoutePin::capture(&self.data, &self.credentials, target).ok();
            let unavailable = pin.is_none() || !self.quick_brief_target_idle(target);
            targets.push(BriefChoice {
                target,
                pin,
                title: format!(
                    "Bot · {} · #{}{}",
                    account.name,
                    index + 1,
                    if unavailable { " · unavailable" } else { "" }
                )
                .into(),
                unavailable,
            });
        }
        for (index, room) in self.data.rooms.iter().enumerate() {
            let target = DraftTarget::Group(room.id);
            let pin = RoutePin::capture(&self.data, &self.credentials, target).ok();
            let unavailable = pin.is_none() || !self.quick_brief_target_idle(target);
            targets.push(BriefChoice {
                target,
                pin,
                title: format!(
                    "Group · {} · {} members · #{}{}",
                    room.name,
                    room.members.len(),
                    index + 1,
                    if unavailable { " · unavailable" } else { "" }
                )
                .into(),
                unavailable,
            });
        }
        targets
    }
    fn quick_brief_route_ok(&self) -> bool {
        self.artifact_route_ok() && !self.workspace_artifacts
    }
    pub(super) fn sync_quick_brief(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.quick_brief_route_ok() {
            return;
        }
        let choices = self.quick_brief_choices();
        if choices == self.quick_brief.choices {
            return;
        }
        // Never let old popup rows resolve a new list index. Replacing the
        // entity retires its deferred Confirm events; no implicit selection
        // even when the prior target still exists. The brief remains intact.
        let select = cx.new(|cx| SelectState::new(choices.clone(), None, w, cx).searchable(true));
        cx.subscribe(
            &select,
            |view, observed, _: &SelectEvent<Vec<BriefChoice>>, cx| {
                if view.quick_brief.select.entity_id() == observed.entity_id() {
                    view.quick_brief.revision = Id::new_v4();
                    view.quick_brief.error = None;
                    cx.notify();
                }
            },
        )
        .detach();
        self.quick_brief.select = select;
        self.quick_brief.choices = choices;
        self.quick_brief.revision = Id::new_v4();
    }
    fn quick_brief_composer_clear(&self, cx: &App) -> bool {
        self.composer.read(cx).value().is_empty()
            && !self.app_settings_has_draft(cx)
            && !self.attachment_draft_pending(cx)
            && self.dot_picker_request.is_none()
            && self.restored_draft.is_none()
            && self.room_note_prompt_dialog.is_none()
            && !self.vault_busy
    }
    pub(super) fn quick_brief_action_pin(&self, cx: &App) -> Option<BriefActionPin> {
        if !self.quick_brief_route_ok() || !self.quick_brief_composer_clear(cx) {
            return None;
        }
        let input = self.quick_brief.input.read(cx);
        let text = input.value();
        if text.trim().is_empty() || text.len() > MAX_BRIEF_BYTES || input.is_composing() {
            return None;
        }
        let choice = self.quick_brief.selected(cx)?;
        let route = choice.pin.as_ref()?;
        if choice.unavailable
            || !route.matches(&self.data, &self.credentials)
            || !self.quick_brief_target_idle(choice.target)
        {
            return None;
        }
        Some(BriefActionPin {
            route: route.clone(),
            revision: self.quick_brief.revision,
            scope_generation: self.direct_scroll_generation,
            settings_generation: self.app_settings_scope_generation,
            text_sha: digest(&text),
        })
    }
    pub(super) fn transfer_quick_brief(
        &mut self,
        pin: &BriefActionPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.quick_brief_action_pin(cx).as_ref() != Some(pin)
        {
            return;
        }
        let text = self.quick_brief.input.read(cx).value();
        let selection = match pin.route.target() {
            DraftTarget::Direct(id) => Selection::Account(id),
            DraftTarget::Group(id) => Selection::Room(id),
        };
        self.navigate(selection, w, cx);
        if self.selection != selection
            || self.group_management
            || !self.composer.read(cx).value().is_empty()
        {
            self.quick_brief.error =
                Some("Clear or keep the existing chat draft before transferring this brief.");
            cx.notify();
            return;
        }
        // Navigation normally starts the selected group's read-only watcher.
        // A Quick brief promises a local transfer only, so disarm that newly
        // created lease synchronously, before any timer can observe it.
        if matches!(selection, Selection::Room(_)) {
            self.set_group_watch(None);
        }
        self.composer
            .update(cx, |input, cx| input.set_value(text.clone(), w, cx));
        self.composer.read(cx).focus_handle(cx).focus(w, cx);
        self.quick_brief
            .input
            .update(cx, |input, cx| input.set_value("", w, cx));
        self.quick_brief
            .select
            .update(cx, |select, cx| select.set_selected_index(None, w, cx));
        self.quick_brief.revision = Id::new_v4();
        self.quick_brief.error = None;
        self.status="Quick brief placed in the exact chat draft. Review recipients and send explicitly; nothing sent.".into();
        cx.notify();
    }
    pub(super) fn quick_brief_card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let text = self.quick_brief.input.read(cx).value();
        let bytes = text.len();
        let action = self.quick_brief_action_pin(cx);
        let ready = self
            .quick_brief
            .choices
            .iter()
            .any(|choice| !choice.unavailable);
        v_flex()
            .id("workspace-quick-brief")
            .gap_2()
            .p_3()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Quick brief"),
                    )
                    .child(
                        div().w_full().max_w(rems(18.)).min_w_0().child(
                            Select::new(&self.quick_brief.select)
                                .id("quick-brief-target")
                                .placeholder("Choose recipient")
                                .accessibility_label("Choose brief recipient")
                                .cleanable(true),
                        ),
                    ),
            )
            .child(
                div()
                    .id("quick-brief-input")
                    .child(
                        Textarea::new(&self.quick_brief.input)
                            .h(rems(4.))
                            .aria_label("Brief message"),
                    )
                    .test_support(),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(muted)
                            .child(if ready {
                                "Local draft · review in chat."
                            } else {
                                "No ready Dot chat. Brief stays local."
                            }),
                    )
                    .when(bytes > 0, |footer| {
                        footer.child(
                            div()
                                .text_xs()
                                .text_color(muted)
                                .child(format!("{bytes} / {MAX_BRIEF_BYTES} bytes")),
                        )
                    })
                    .child(
                        Button::new("quick-brief-review")
                            .small()
                            .primary()
                            .label("Review in chat")
                            .disabled(action.is_none())
                            .on_click(cx.listener(move |view, _, w, cx| {
                                if let Some(pin) = action.as_ref() {
                                    view.transfer_quick_brief(pin, w, cx)
                                }
                            })),
                    ),
            )
            .when(bytes > MAX_BRIEF_BYTES, |p| {
                p.child(
                    div().text_xs().text_color(cx.theme().danger).child(
                        "Brief exceeds the local message bound; shorten it before transfer.",
                    ),
                )
            })
            .when_some(self.quick_brief.error, |p, error| {
                p.child(div().text_xs().text_color(cx.theme().danger).child(error))
            })
            .test_support()
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    #[::core::prelude::v1::test]
    fn native_workspace_quick_brief_exact_local_transfer() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            std::thread::Builder::new()
                .name("quick-brief-fixture".into())
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise(width, height))
                .unwrap()
                .join()
                .unwrap();
        }
    }
    fn exercise(width: f32, height: f32) {
        use std::{cell::RefCell, rc::Rc};
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut data = Snapshot::default();
        let mut ids = Vec::new();
        for name in [
            "Direct fixture",
            "Grouped fixture",
            "Archived fixture",
            "Busy fixture",
        ] {
            let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("profile-{}", ids.len()));
            a.remote_room = Some(format!("room-{}", ids.len()));
            ids.push(a.id);
            data.add_account(a).unwrap();
        }
        let (direct, member, archive_member, busy) = (ids[0], ids[1], ids[2], ids[3]);
        let group = data
            .create_owned_room("Local group", vec![member], RoomMode::Manual)
            .unwrap();
        let archived = data
            .create_owned_room("Archived group", vec![archive_member], RoomMode::Manual)
            .unwrap();
        data.remove_owned_member(archived, archive_member).unwrap();
        store.save(&data).unwrap();
        let baseline = std::fs::read(store.path()).unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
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
                    let v = cx.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        app.run_until_parked();
        let handle = app.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            view.update(cx, |v, cx| {
                // Synthetic token bytes only; no transport is invoked in any
                // test action. Group transfer disarms watch before yielding.
                for id in [direct, member, busy] {
                    v.credentials.set(id, "local-fixture-token".into()).unwrap();
                }
                v.busy.insert(busy, Arc::new(AtomicBool::new(false)));
                cx.notify();
            });
            w.render_frame(cx);
            assert!(view.read(cx).selection == Selection::Workspace);
            assert!(w.find("quick-brief-review").disabled() == Some(true));
            let choices = &view.read(cx).quick_brief.choices;
            assert!(
                !choices
                    .iter()
                    .any(|c| c.target == DraftTarget::Direct(member))
            );
            assert!(
                choices
                    .iter()
                    .any(|c| c.target == DraftTarget::Group(archived) && c.unavailable)
            );
            assert!(
                choices
                    .iter()
                    .any(|c| c.target == DraftTarget::Direct(busy) && c.unavailable)
            );
            assert!(view.read(cx).quick_brief.selected(cx).is_none());
        })
        .unwrap();
        app.run_until_parked();
        // The stock Select commits deferred pointer events between updates.
        let choose = |app: &mut gpui_kit::HeadlessAppContext, target: DraftTarget| {
            let row = app
                .update_window(handle, |_, w, cx| {
                    w.render_frame(cx);
                    let row = view
                        .read(cx)
                        .quick_brief
                        .choices
                        .iter()
                        .position(|c| c.target == target)
                        .unwrap();
                    w.click("quick-brief-target", cx);
                    row
                })
                .unwrap();
            app.run_until_parked();
            app.update_window(handle, |_, w, cx| {
                w.render_frame(cx);
                let id = SharedString::from(format!(
                    "list-item-{}",
                    gpui_kit::component::IndexPath::new(row)
                ));
                assert!(w.find(id.clone()).visible());
                w.click(id, cx);
            })
            .unwrap();
            app.run_until_parked();
            app.update_window(handle, |_, w, cx| {
                w.render_frame(cx);
                assert_eq!(
                    view.read(cx).quick_brief.select.read(cx).selected_value(),
                    Some(&target)
                );
            })
            .unwrap();
        };
        choose(&mut app, DraftTarget::Direct(direct));
        app.update_window(handle, |_, w, cx| {
            w.click("quick-brief-input", cx);
            w.input("Draft for direct bot", cx);
        })
        .unwrap();
        app.run_until_parked();
        let old = app
            .update_window(handle, |_, w, cx| {
                w.render_frame(cx);
                let old = view.read(cx).quick_brief_action_pin(cx).unwrap();
                view.update(cx, |v, cx| {
                    v.composer
                        .update(cx, |i, cx| i.set_value("Existing draft", w, cx));
                    v.transfer_quick_brief(&old, w, cx);
                    assert!(v.selection == Selection::Workspace);
                    assert_eq!(v.composer.read(cx).value().as_ref(), "Existing draft");
                    v.composer.update(cx, |i, cx| i.set_value("", w, cx));
                    v.quick_brief
                        .input
                        .update(cx, |i, cx| i.set_value("Changed brief", w, cx));
                    v.transfer_quick_brief(&old, w, cx);
                    assert!(v.selection == Selection::Workspace);
                    assert_eq!(
                        v.quick_brief.input.read(cx).value().as_ref(),
                        "Changed brief"
                    );
                    v.quick_brief
                        .input
                        .update(cx, |i, cx| i.set_value("Draft for direct bot", w, cx));
                    v.credentials
                        .set(direct, "rotated-fixture-token".into())
                        .unwrap();
                    v.transfer_quick_brief(&old, w, cx);
                    assert!(v.selection == Selection::Workspace);
                    cx.notify();
                });
                old
            })
            .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(view.read(cx).quick_brief.selected(cx).is_none());
            assert_eq!(
                view.read(cx).quick_brief.input.read(cx).value().as_ref(),
                "Draft for direct bot"
            );
        })
        .unwrap();
        choose(&mut app, DraftTarget::Direct(direct));
        app.update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.transfer_quick_brief(&old, w, cx);
                assert!(v.selection == Selection::Workspace);
            });
            w.render_frame(cx);
            assert_ne!(w.find("quick-brief-review").disabled(), Some(true));
            w.click("quick-brief-review", cx);
            w.render_frame(cx);
            assert!(view.read(cx).selection == Selection::Account(direct));
            assert_eq!(
                view.read(cx).composer.read(cx).value().as_ref(),
                "Draft for direct bot"
            );
            assert!(view.read(cx).quick_brief.input.read(cx).value().is_empty());
            assert!(view.read(cx).quick_brief.selected(cx).is_none());
            view.update(cx, |v, cx| {
                v.composer.update(cx, |i, cx| i.set_value("", w, cx));
                v.navigate(Selection::Workspace, w, cx);
            });
        })
        .unwrap();
        app.run_until_parked();
        choose(&mut app, DraftTarget::Group(group));
        app.update_window(handle, |_, w, cx| {
            w.click("quick-brief-input", cx);
            w.input("Draft for group only", cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let pin = view.read(cx).quick_brief_action_pin(cx).unwrap();
            view.update(cx, |v, cx| {
                let room = v.data.rooms.iter_mut().find(|r| r.id == group).unwrap();
                let epoch = room.member_epochs[&member];
                room.member_epochs.get_mut(&member).unwrap().id = Id::new_v4();
                v.transfer_quick_brief(&pin, w, cx);
                assert!(v.selection == Selection::Workspace);
                let room = v.data.rooms.iter_mut().find(|r| r.id == group).unwrap();
                room.member_epochs.insert(member, epoch);
                assert_eq!(
                    v.quick_brief.input.read(cx).value().as_ref(),
                    "Draft for group only"
                );
                cx.notify();
            });
            w.render_frame(cx);
            assert_ne!(w.find("quick-brief-review").disabled(), Some(true));
            w.click("quick-brief-review", cx);
            w.render_frame(cx);
            let v = view.read(cx);
            assert!(v.selection == Selection::Room(group));
            assert!(!v.group_management);
            assert_eq!(v.composer.read(cx).value().as_ref(), "Draft for group only");
            assert!(
                v.group_recipients
                    .as_ref()
                    .is_none_or(|r| r.selected.is_empty())
            );
            assert!(v.group_watch.is_none() && v.dot_live.is_none() && v.dot_watch.is_none());
            assert!(
                v.data
                    .rooms
                    .iter()
                    .all(|r| r.active.is_none() && r.queue.is_empty() && r.messages.is_empty())
            );
            assert!(v.data.messages(direct).is_empty() && v.data.messages(member).is_empty());
            assert_eq!(v.busy.len(), 1);
            assert!(v.busy.contains_key(&busy));
            assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
        })
        .unwrap();
    }
}
