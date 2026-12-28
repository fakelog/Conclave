//! Local group-observation badges and exact Mark read. No private member
//! transcript, new observer, remote read receipt, or dispatch is involved.
use super::*;
use conclave::{group_observed_unread::GroupReadPin, observed_unread::Summary};
use gpui_kit::component::{WindowExt as _, badge::Badge, tag::Tag};

struct PaintedGroupRead {
    given: GroupReadPin,
    navigation: Id,
    settings: Id,
}

fn description(s: Summary) -> String {
    if s.limit_reached {
        format!("{} tracked new · tracking limit reached", s.count)
    } else {
        format!("{} new this session", s.count)
    }
}
fn badge_label(s: Summary) -> String {
    if s.limit_reached {
        "More".into()
    } else if s.count > 99 {
        "99+".into()
    } else {
        s.count.to_string()
    }
}
impl View {
    pub(super) fn group_unread_summary(&self, room: Id) -> Option<Summary> {
        self.group_observed_unread
            .summary(&self.data, &self.credentials, room)
    }
    pub(super) fn group_unread_room_label(&self, room: &conclave::Room, pinned: bool) -> String {
        let label = format!(
            "{} · {} members{}",
            room.name,
            room.members.len(),
            if pinned { " · pinned" } else { "" }
        );
        self.group_unread_summary(room.id)
            .map_or(label.clone(), |s| format!("{label} · {}", description(s)))
    }
    pub(super) fn group_unread_workspace_label(
        &self,
        room: &conclave::Room,
        chips: &str,
    ) -> String {
        let label = format!("Open group {} · {chips}", room.name);
        self.group_unread_summary(room.id)
            .map_or(label.clone(), |s| format!("{label} · {}", description(s)))
    }
    pub(super) fn group_unread_avatar(
        &self,
        id: Id,
        avatar: AnyElement,
        max: usize,
        cx: &App,
    ) -> AnyElement {
        let Some(s) = self.group_unread_summary(id) else {
            return avatar;
        };
        let badge = Badge::new().color(cx.theme().primary).max(max);
        let badge = if s.limit_reached {
            badge.dot()
        } else {
            badge.count(s.count)
        };
        div()
            .id(SharedString::from(format!("group-unread-sidebar-{id}")))
            .child(badge.child(avatar))
            .test_support()
            .into_any_element()
    }
    pub(super) fn group_unread_tag(&self, id: Id, s: Summary, workspace: bool) -> impl IntoElement {
        let prefix = if workspace {
            "group-unread-workspace"
        } else {
            "group-unread-sidebar"
        };
        let text = badge_label(s);
        div()
            .id(SharedString::from(format!("{prefix}-{id}")))
            .flex_shrink_0()
            .child(
                Tag::primary()
                    .small()
                    .rounded_full()
                    .child(text.clone().test_text(text)),
            )
            .test_support()
    }
    fn group_unread_read_pin(&self, room: Id) -> Option<PaintedGroupRead> {
        if self.selection != Selection::Room(room)
            || self.group_management
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || self.vault_busy
            || self.workbench_page != WorkbenchPage::Chat
            || self.workbench_tool.is_some()
            || self.command_palette.is_some()
            || self.saved_document.is_some()
            || self.direct_reader.is_some()
            || self.room_history_member.is_some()
            || self.group_find.is_some()
            || self.group_forward.is_some()
            || self.group_text_reference_active()
            || self.room_note_prompt_dialog.is_some()
        {
            return None;
        }
        Some(PaintedGroupRead {
            given: self
                .group_observed_unread
                .read_pin(&self.data, &self.credentials, room)?,
            navigation: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
        })
    }
    fn mark_group_unread(
        &mut self,
        pin: &PaintedGroupRead,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !w.is_window_active()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || !self
                .group_unread_read_pin(pin.given.room())
                .is_some_and(|current| {
                    current.navigation == pin.navigation
                        && current.settings == pin.settings
                        && current.given == pin.given
                })
        {
            return false;
        }
        if !self
            .group_observed_unread
            .mark_read(&self.data, &self.credentials, &pin.given)
        {
            return false;
        }
        self.status =
            "Local group observation markers cleared. No remote read receipt sent.".into();
        cx.notify();
        true
    }
    pub(super) fn group_unread_strip(
        &self,
        room: Id,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let s = self.group_unread_summary(room)?;
        let pin = self.group_unread_read_pin(room);
        let text = description(s);
        Some(h_flex().id("group-new-observations").flex_shrink_0().min_w_0()
            .flex_wrap().gap_2().items_center().px_4().py_2().border_b_1().border_color(cx.theme().border)
            .child(div().flex_1().min_w_0().text_xs().text_color(cx.theme().muted_foreground).child(text.clone().test_text(text)))
            .child(Button::new("mark-group-read").small().label("Mark read")
                .tooltip("Clear only these locally observed current group messages. No remote read receipt.")
                .disabled(pin.is_none())
                .on_click(cx.listener(move|v,_,w,cx|if let Some(pin)=pin.as_ref(){v.mark_group_unread(pin,w,cx);})))
            .test_support().into_any_element())
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, rc::Rc};
    #[::core::prelude::v1::test]
    fn native_group_local_unread_badges_and_exact_mark_read() {
        std::thread::Builder::new()
            .name("group-observed-unread-fixture".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                exercise(1440., 900.);
                exercise(1024., 768.);
            })
            .unwrap()
            .join()
            .unwrap();
    }
    // Synthetic verified row and real projection; the core tests separately
    // exercise the actual ForwardScan parser and bounded catch-up reports.
    // This native fixture never starts an observer or provider worker.
    fn synthetic_poll(
        v: &mut View,
        room: Id,
        member: Id,
        watch: Id,
        started: u64,
        completed: u64,
        remote: Option<&str>,
    ) {
        use conclave::group_observed_unread::{CompletedScan, ScanBoundary, ScanPin};
        let a = v.data.account(member).unwrap().clone();
        let pin = ScanPin::capture(
            &v.data,
            &v.credentials,
            room,
            member,
            watch,
            &ScanBoundary {
                anchor: None,
                started_ms: started,
                normal: true,
            },
        )
        .unwrap();
        let before = v.data.clone();
        let mut after = before.clone();
        let mut ids = BTreeSet::new();
        if let Some(remote) = remote {
            let ms = completed - 1;
            assert!(ms < 3_600_000);
            let stamp = format!(
                "1970-01-01T00:{:02}:{:02}.{:03}Z",
                ms / 60_000,
                (ms / 1_000) % 60,
                ms % 1_000
            );
            let row=conclave::dot::verified_message_for_desktop_fixture(&a,&serde_json::json!({
                "id":remote,"room_id":a.remote_room.as_deref().unwrap(),"account_user_id":"fixture-dot-member","created_at":stamp,
                "content":{"text":"Verified public group fixture"}
            })).unwrap();
            let joined = after
                .rooms
                .iter()
                .find(|r| r.id == room)
                .unwrap()
                .member_epoch(member)
                .unwrap()
                .joined_at_ms;
            let projection = conclave::room_async_projection::RoomProjection::capture(
                &after, member, room, joined,
            )
            .unwrap();
            projection
                .merge_celsius(
                    &mut after,
                    conclave::dot_celsius::CelsiusObservation {
                        account: member,
                        profile: a.remote_profile.clone().unwrap(),
                        room: a.remote_room.clone().unwrap(),
                        event: conclave::dot_celsius::CelsiusEvent::Message {
                            message: Box::new(row),
                            update: false,
                        },
                    },
                )
                .unwrap();
            ids.insert(remote.into());
            v.store.save(&after).unwrap();
        }
        let report = conclave::dot_history_cursor::CatchUpReport {
            pages: 1,
            observed_ids: ids.len(),
            ..Default::default()
        };
        v.group_observed_unread.complete_scan(
            &before,
            &after,
            &v.credentials,
            CompletedScan {
                pin: &pin,
                report: &report,
                observed_ids: &ids,
                sampled_ms: completed,
                completed_ms: completed,
                window_inactive: true,
            },
        );
        v.data = after;
    }
    fn exercise(width: f32, height: f32) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut data = Snapshot::default();
        let mut ids = vec![];
        for (label, tag) in [("Group Alpha", "a"), ("Group Beta", "b")] {
            let mut a =
                Account::new(label, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("fixture-profile-{tag}"));
            a.remote_room = Some(format!("fixture-room-{tag}"));
            ids.push(a.id);
            data.add_account(a).unwrap();
        }
        let [a, b]: [Id; 2] = ids.try_into().unwrap();
        let mut private = Message::new(
            Role::Assistant,
            "Private retained DM must not show on group unread surfaces".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        private.remote_id = Some("private-prior".into());
        private.created_at_ms = 99_999;
        data.append(a, private).unwrap();
        let group = data
            .create_owned_room("Unread group", vec![a, b], RoomMode::Manual)
            .unwrap();
        for e in data.rooms[0].member_epochs.values_mut() {
            e.joined_at_ms = 100_000;
        }
        store.save(&data).unwrap();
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
                    let v = cx.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        app.run_until_parked();
        let handle = app.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = cell.borrow_mut().take().unwrap();
        let badge = SharedString::from(format!("group-unread-sidebar-{group}"));
        let card = SharedString::from(format!("workspace-room-{group}"));
        let workspace_badge = SharedString::from(format!("group-unread-workspace-{group}"));
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.try_find(badge.clone()).is_none());
            view.update(cx, |v, cx| {
                v.credentials.set(a, "synthetic-only-a".into()).unwrap();
                v.credentials.set(b, "synthetic-only-b".into()).unwrap();
                let watch = Id::new_v4();
                v.group_observed_unread.set_watch(Some((group, watch)));
                synthetic_poll(v, group, a, watch, 100_010, 100_020, Some("initial"));
                assert!(v.group_unread_summary(group).is_none());
                synthetic_poll(v, group, a, watch, 100_030, 100_040, Some("fresh"));
                assert_eq!(v.group_unread_summary(group).unwrap().count, 1);
                assert!(v.unread_summary(a).is_none());
                v.group_observed_unread.set_watch(None);
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.find(badge.clone()).visible());
            assert!(
                w.try_find(SharedString::from(format!("account-{a}")))
                    .is_none()
            );
            crate::desktop_workspace_dashboard_layout_smoke::reveal_workspace_button(
                w,
                card.clone(),
                cx,
            );
            assert!(w.find(workspace_badge.clone()).visible());
            assert!(
                gpui_kit::base::test_support::texts(w)
                    .into_iter()
                    .filter(|t| t.path().contains(&"workspace-rooms".into()))
                    .all(|t| !t.text().contains("Private retained DM"))
            );
            w.click(card.clone(), cx);
            // Prevent even a synthetic credential from reaching a real
            // selected-group polling worker when this App update drains.
            view.update(cx, |v, cx| {
                v.set_group_watch(None);
                cx.notify();
            });
            w.render_frame(cx);
            assert!(view.read(cx).selection == Selection::Room(group));
            assert_eq!(view.read(cx).group_unread_summary(group).unwrap().count, 1);
            assert!(w.find("mark-group-read").visible());
            let pin = view.read(cx).group_unread_read_pin(group).unwrap();
            view.update(cx, |v, cx| assert!(!v.mark_group_unread(&pin, w, cx)));
            w.activate_window();
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.is_window_active());
            let old = view.read(cx).group_unread_read_pin(group).unwrap();
            view.update(cx, |v, cx| {
                v.room_history_member = Some(a);
                assert!(!v.mark_group_unread(&old, w, cx));
                v.room_history_member = None;
                cx.notify();
            });
            w.render_frame(cx);
            w.click("group-search-toggle", cx);
            w.render_frame(cx);
            assert_eq!(w.find("mark-group-read").disabled(), Some(true));
            view.update(cx, |v, cx| assert!(!v.mark_group_unread(&old, w, cx)));
            w.click("group-search-toggle", cx);
            view.update(cx, |v, cx| {
                v.navigate(Selection::Workspace, w, cx);
                assert!(!v.mark_group_unread(&old, w, cx));
                v.navigate(Selection::Room(group), w, cx);
                v.set_group_watch(None);
                assert!(!v.mark_group_unread(&old, w, cx));
                let earlier = v.group_unread_read_pin(group).unwrap();
                let watch = Id::new_v4();
                v.group_observed_unread.set_watch(Some((group, watch)));
                synthetic_poll(v, group, a, watch, 100_050, 100_060, None);
                synthetic_poll(v, group, a, watch, 100_070, 100_080, Some("later"));
                v.group_observed_unread.set_watch(None);
                assert!(!v.mark_group_unread(&earlier, w, cx));
                assert_eq!(v.group_unread_summary(group).unwrap().count, 2);
                cx.notify();
            });
            w.render_frame(cx);
            w.click("pin-room", cx);
            w.render_frame(cx);
            assert!(view.read(cx).data.is_room_pinned(group));
            assert!(w.find(badge.clone()).visible());
            w.click("sidebar-collapse", cx);
            w.render_frame(cx);
            assert!(w.find(badge.clone()).visible());
            w.click("sidebar-expand", cx);
            w.render_frame(cx);
            assert!(w.find(badge.clone()).visible());
            let baseline = std::fs::read(view.read(cx).store.path()).unwrap();
            w.click("mark-group-read", cx);
            w.render_frame(cx);
            let v = view.read(cx);
            assert!(v.group_unread_summary(group).is_none());
            assert!(w.try_find("mark-group-read").is_none() && w.try_find(badge.clone()).is_none());
            assert!(
                v.group_watch.is_none()
                    && v.group_observation_leases.is_empty()
                    && v.busy.is_empty()
            );
            assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
        })
        .unwrap();
    }
}
