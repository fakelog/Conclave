//! Compact, read-only local group goal/dispatch strip above the transcript.
use super::*;
use conclave::{group_dispatch_checklist::DispatchState, group_goal_strip::GroupGoalStrip};
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, WindowExt as _, collapsible::Collapsible, tag::Tag,
};

#[derive(Clone, PartialEq, Eq)]
struct GoalPin {
    strip: GroupGoalStrip,
    navigation: Id,
    settings: Id,
}

impl View {
    fn group_goal_route_ok(&self, room: Id) -> bool {
        self.selection == Selection::Room(room)
            && !self.group_management
            && !self.app_settings_open
            && !self.adding
            && !self.room_creating
            && self.workbench_page == WorkbenchPage::Chat
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
            && self.saved_document.is_none()
    }
    fn group_goal_pin(&self, room: Id) -> Option<GoalPin> {
        if !self.group_goal_route_ok(room) {
            return None;
        }
        Some(GoalPin {
            strip: GroupGoalStrip::capture(&self.data, room).ok()??,
            navigation: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
        })
    }
    fn group_goal_pin_current(
        &self,
        pin: &GoalPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.group_goal_route_ok(pin.strip.room())
            && !w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
            && self.profile_switch_route_generation == pin.navigation
            && self.app_settings_scope_generation == pin.settings
            && pin.strip.current(&self.data)
    }
    fn toggle_group_goal(
        &mut self,
        pin: &GoalPin,
        expanded: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let room = pin.strip.room();
        if !self.group_goal_pin_current(pin, w, cx)
            || (self.group_goal_expanded == Some(room)) != expanded
        {
            return;
        }
        self.group_goal_expanded = if expanded { None } else { Some(room) };
        cx.notify();
    }
    fn jump_group_goal(&mut self, pin: &GoalPin, w: &mut Window, cx: &mut Context<Self>) {
        if !self.group_goal_pin_current(pin, w, cx) {
            return;
        }
        let room = pin.strip.room();
        let Some(message) = pin.strip.message() else {
            return;
        };
        self.request_group_reveal(room, message, virtual_group::GroupReveal::Goal);
        cx.notify();
    }
    pub(super) fn group_goal_strip(&self, room: Id, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pin = self.group_goal_pin(room)?;
        let strip = &pin.strip;
        let expanded = self.group_goal_expanded == Some(room);
        let prompt = SharedString::from(strip.prompt().to_owned());
        let references = match strip.reference_count() {
            0 => String::new(),
            1 => " · 1 reference".to_owned(),
            count => format!(" · {count} references"),
        };
        let summary = SharedString::from(format!(
            "{} queued · {} claimed{}{}",
            strip.queued(),
            usize::from(strip.active()),
            if strip.paused() { " · paused" } else { "" },
            references,
        ));
        let toggle_pin = pin.clone();
        let jump_pin = pin.clone();
        let header = Button::new("group-goal-toggle")
            .small()
            .ghost()
            .w_full()
            .aria_expanded(expanded)
            .accessibility_label(if expanded {
                "Hide current group goal and dispatch"
            } else {
                "Show current group goal and dispatch"
            })
            .child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .items_center()
                    .gap_2()
                    .child(
                        Icon::new(if expanded {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .xsmall()
                        .flex_shrink_0(),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .flex_shrink_0()
                            .child("Goal"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_left()
                            .truncate()
                            .child(prompt.clone().test_text(prompt.clone())),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(summary.clone().test_text(summary.clone())),
                    ),
            )
            .on_click(
                cx.listener(move |v, _, w, cx| v.toggle_group_goal(&toggle_pin, expanded, w, cx)),
            );
        let content = v_flex()
            .id("group-goal-expanded")
            .gap_1()
            .min_w_0()
            .px_2()
            .pb_2()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .min_w_0()
                    .items_center()
                    .gap_1()
                    .pt_1()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Local dispatch only; a claim is not a remote reply."),
                    )
                    .when(strip.message().is_some(), |p| {
                        p.child(
                            Button::new("group-goal-jump")
                                .small()
                                .ghost()
                                .label("Show prompt")
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    v.jump_group_goal(&jump_pin, w, cx)
                                })),
                        )
                    }),
            )
            .when(strip.rows().is_empty(), |p| {
                p.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("No current queued or claimed tasks"),
                )
            })
            .when(!strip.rows().is_empty(), |p| {
                p.child(
                    div()
                        .id("group-goal-dispatch-scroll")
                        .max_h(rems(6.))
                        .overflow_y_scroll()
                        .child(v_flex().gap_1().children(strip.rows().iter().map(|row| {
                            let name = SharedString::from(row.assignee().to_owned());
                            let state = row.state();
                            let tag = match state {
                                DispatchState::Queued => Tag::secondary(),
                                DispatchState::SendingClaim => Tag::info(),
                            };
                            h_flex()
                                .id(SharedString::from(format!(
                                    "group-goal-task-{}",
                                    row.turn()
                                )))
                                .items_center()
                                .gap_2()
                                .min_w_0()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_xs()
                                        .child(name.clone().test_text(name)),
                                )
                                .child(tag.small().child(state.label().test_text(state.label())))
                                .test_support()
                        })))
                        .test_support(),
                )
            })
            .when(strip.hidden() > 0, |p| {
                p.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!("{} additional queued dispatches", strip.hidden())),
                )
            })
            .test_support();
        Some(
            v_flex()
                .id("group-goal-strip")
                .flex_shrink_0()
                .min_w_0()
                .px_4()
                .pb_1()
                .items_center()
                .child(
                    Collapsible::new()
                        .w_full()
                        .max_w(px(780.))
                        .min_w_0()
                        .rounded_lg()
                        .border_1()
                        .border_color(cx.theme().border)
                        .open(expanded)
                        .child(header)
                        .content(content),
                )
                .test_support()
                .into_any_element(),
        )
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn native_group_goal_strip_local_prompt_and_dispatch_both_themes() {
        for theme in [ThemeMode::Light, ThemeMode::Dark] {
            for (width, height) in [(1440., 900.), (1024., 768.)] {
                std::thread::Builder::new()
                    .stack_size(64 * 1024 * 1024)
                    .spawn(move || exercise(width, height, theme, false, false))
                    .unwrap()
                    .join()
                    .unwrap();
            }
        }
    }
    #[::core::prelude::v1::test]
    fn native_virtual_group_goal_jump_exact_public_row() {
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(|| exercise(1024., 768., ThemeMode::Dark, true, false))
            .unwrap()
            .join()
            .unwrap();
    }
    #[::core::prelude::v1::test]
    fn native_group_goal_reviewed_reference_header_and_exact_jump() {
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(|| exercise(1024., 768., ThemeMode::Dark, false, true))
            .unwrap()
            .join()
            .unwrap();
    }
    fn exercise(width: f32, height: f32, theme: ThemeMode, long: bool, tagged: bool) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let path = store.path().to_owned();
        let mut state = Snapshot::default();
        let mut ids = Vec::new();
        for name in ["Alpha", "Beta"] {
            let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("profile-{name}"));
            a.remote_room = Some(format!("room-{name}"));
            ids.push(a.id);
            state.add_account(a).unwrap();
        }
        let (a, b) = (ids[0], ids[1]);
        state
            .append(
                a,
                Message::new(
                    Role::Assistant,
                    "PRIVATE RETAINED SENTINEL".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        let room = state
            .create_owned_room("Synthetic tasks", vec![a, b], RoomMode::Manual)
            .unwrap();
        let prompt = "Exact current public group prompt Ω";
        if tagged {
            use conclave::group_text_reference::{
                OutboundReferenceInput, OutboundReferenceReview, PreparedReferences,
                Selection as ReferenceSelection,
            };
            let reference = dir.path().join("reference.txt");
            std::fs::write(&reference, "HIDDEN REFERENCE BODY").unwrap();
            let mut credentials = Credentials::default();
            credentials.set(a, "synthetic-alpha".into()).unwrap();
            credentials.set(b, "synthetic-beta".into()).unwrap();
            let prepared = PreparedReferences::open_picker_selection(
                &state,
                room,
                &[ReferenceSelection::new(
                    &reference,
                    "reference.txt",
                    "text/plain",
                )],
                std::slice::from_ref(&reference),
                0,
                true,
            )
            .unwrap();
            let ids = [prepared.added()[0].id()];
            let input = OutboundReferenceInput {
                caption: prompt,
                targets: &[b, a],
                explicit_selected_target: true,
                reference_ids: &ids,
                credentials: &credentials,
                busy: &BTreeSet::new(),
            };
            let review = OutboundReferenceReview::prepare(&state, &prepared, &input).unwrap();
            let id = review.id();
            let body = review.body().to_owned();
            let candidate = review.confirm(id, &state, &prepared, &input, true).unwrap();
            store
                .enqueue_group_text_reference(&mut state, candidate, &prepared, &input)
                .unwrap();
            assert!(state.rooms[0].queue.iter().all(|turn| turn.prompt == body));
        } else {
            state.rooms[0].submit(prompt.into(), &[b, a]).unwrap();
        }
        let goal = state.rooms[0].messages[0].id;
        let first = state.rooms[0].queue[0].id;
        let second = state.rooms[0].queue[1].id;
        // Later visible group notices are not a replacement user goal,
        // nor evidence of any completed or remotely executing task.
        for i in 0..if long { 599 } else { 32 } {
            state.rooms[0].messages.push(Message::new(Role::System,
                format!("Synthetic local notice {i}\nThis does not establish a remote reply or task completion."),
                None,Delivery::Accepted).unwrap());
        }
        store.save(&state).unwrap();
        let baseline = std::fs::read(&path).unwrap();
        let cell = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = cell.clone();
        let mut cx = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(gpui_kit::init);
        cx.update(|cx| Theme::change(theme, None, cx));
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
        let handle = cx.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = cell.borrow_mut().take().unwrap();
        let message = SharedString::from(format!("chat-message-{goal}"));
        let first_task = SharedString::from(format!("group-goal-task-{first}"));
        let second_task = SharedString::from(format!("group-goal-task-{second}"));
        let strip_scope: ElementId = "group-goal-strip".into();
        cx.update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.navigate(Selection::Room(room), w, cx);
                // Navigation intentionally starts a read-only group observer.
                // Isolate the goal strip from that independent timer; with no
                // credentials, neither member can have obtained a lease.
                assert!(v.group_watch.is_some_and(|(id, _, _, _)| id == room));
                assert!(v.credentials.is_empty() && v.group_observation_leases.is_empty());
                v.set_group_watch(None);
                v.inspector = false;
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(view.read(cx).virtual_group.is_some(), long);
            assert!(w.find("group-goal-strip").visible());
            assert!(!view.read(cx).inspector);
            assert_eq!(w.find("group-goal-toggle").expanded(), Some(false));
            assert!(w.try_find("group-goal-expanded").is_none());
            let labels = gpui_kit::base::test_support::texts(w);
            assert!(
                labels
                    .iter()
                    .any(|t| t.visible() && t.path().contains(&strip_scope) && t.text() == prompt)
            );
            assert!(labels.iter().any(|t| t.visible()
                && t.path().contains(&strip_scope)
                && t.text()
                    == if tagged {
                        "2 queued · 0 claimed · 1 reference"
                    } else {
                        "2 queued · 0 claimed"
                    }));
            assert!(!labels.iter().any(|t| t.path().contains(&strip_scope)
                && (t.text().contains("PRIVATE RETAINED")
                    || t.text().contains("HIDDEN REFERENCE BODY"))));
            let strip = w.find("group-goal-strip").bounds();
            let transcript = w.find("messages").bounds();
            assert!(strip.origin.y + strip.size.height <= transcript.origin.y);
            assert!(transcript.size.height > px(160.));
            w.click("group-goal-toggle", cx);
            w.render_frame(cx);
            assert_eq!(w.find("group-goal-toggle").expanded(), Some(true));
            assert!(w.find("group-goal-expanded").visible());
            assert!(w.find(first_task.clone()).visible() && w.find(second_task.clone()).visible());
            assert!(w.find("messages").bounds().size.height > px(120.));
            assert!(w.find("send").visible());
            assert_eq!(std::fs::read(&path).unwrap(), baseline);

            // Real vertical scroll to place the exact public prompt out of
            // view, then exercise the strip's existing exact row mapping.
            for _ in 0..4 {
                w.scroll(
                    "messages",
                    gpui_kit::ScrollDelta::Pixels(point(px(0.), px(-900.))),
                    cx,
                );
                w.render_frame(cx);
            }
            assert!(w.try_find(message.clone()).is_none_or(|row| !row.visible()));
            w.click("group-goal-jump", cx);
            w.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.find(message.clone()).visible());
            assert_eq!(std::fs::read(&path).unwrap(), baseline);
            view.update(cx, |v, cx| {
                // Durable synthetic claim only. No Adapter/send call.
                let d = v
                    .store
                    .claim_dot_room_turn(&mut v.data, room, true)
                    .unwrap()
                    .unwrap();
                assert_eq!(d.turn(), first);
                cx.notify();
            });
            w.render_frame(cx);
            let labels = gpui_kit::base::test_support::texts(w);
            assert!(labels.iter().any(|t| t.visible()
                && t.path().contains(&strip_scope)
                && t.text()
                    == if tagged {
                        "1 queued · 1 claimed · 1 reference"
                    } else {
                        "1 queued · 1 claimed"
                    }));
            assert!(labels.iter().any(|t| t.visible()
                && t.path().contains(&strip_scope)
                && t.text() == "Sending (claimed)"));
            assert!(!labels.iter().any(|t| t.path().contains(&strip_scope)
                && (t.text().contains("PRIVATE RETAINED")
                    || t.text().contains("HIDDEN REFERENCE BODY"))));
            let claimed = std::fs::read(&path).unwrap();
            w.click("group-goal-toggle", cx);
            w.render_frame(cx);
            assert!(w.try_find("group-goal-expanded").is_none());
            assert!(w.find("messages").bounds().size.height > px(160.));
            assert!(w.find("send").visible());
            assert_eq!(std::fs::read(&path).unwrap(), claimed);
            let v = view.read(cx);
            assert!(v.credentials.is_empty());
            assert!(v.busy.is_empty());
            assert!(v.group_observation_leases.is_empty());
            assert!(v.group_watch.is_none());
            assert_eq!(v.data.rooms[0].active.as_ref().unwrap().id, first);
            assert_eq!(v.data.rooms[0].queue.front().unwrap().id, second);
        })
        .unwrap();
    }
}
