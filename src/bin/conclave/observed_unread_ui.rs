//! BotArk SidebarRow unread badges and Needs You opening, limited to local
//! verified direct Dot observations in this session. No remote read receipt.
use super::*;
use conclave::observed_unread::{ReadPin, Summary};
use gpui_kit::component::{WindowExt as _, avatar::Avatar, badge::Badge, tag::Tag};

struct ChatReadPin {
    given: ReadPin,
    navigation: Id,
    settings: Id,
}
struct WorkspaceUnreadPin {
    header: WorkspaceHeaderPin,
    given: ReadPin,
}

fn description(summary: Summary) -> String {
    if summary.limit_reached {
        format!("{} tracked new · tracking limit reached", summary.count)
    } else {
        format!("{} new this session", summary.count)
    }
}
fn badge_label(summary: Summary) -> String {
    if summary.limit_reached {
        "More".into()
    } else if summary.count > 99 {
        "99+".into()
    } else {
        summary.count.to_string()
    }
}

impl View {
    pub(super) fn unread_summary(&self, id: Id) -> Option<Summary> {
        self.observed_unread
            .summary(&self.data, &self.credentials, id)
    }
    pub(super) fn unread_account_label(&self, a: &Account, pinned: bool) -> String {
        let label = if pinned {
            format!("{} · pinned", a.name)
        } else {
            a.name.clone()
        };
        self.unread_summary(a.id)
            .map_or(label.clone(), |s| format!("{label} · {}", description(s)))
    }
    pub(super) fn unread_avatar(&self, id: Id, avatar: Avatar, max: usize, cx: &App) -> AnyElement {
        let Some(summary) = self.unread_summary(id) else {
            return avatar.into_any_element();
        };
        let badge = Badge::new().color(cx.theme().primary).max(max);
        let badge = if summary.limit_reached {
            badge.dot()
        } else {
            badge.count(summary.count)
        };
        div()
            .id(SharedString::from(format!("unread-sidebar-{id}")))
            .child(badge.child(avatar))
            .test_support()
            .into_any_element()
    }
    pub(super) fn unread_inline_badge(&self, id: Id, summary: Summary) -> impl IntoElement {
        div()
            .id(SharedString::from(format!("unread-sidebar-{id}")))
            .flex_shrink_0()
            .child(
                Tag::primary()
                    .small()
                    .rounded_full()
                    .child(badge_label(summary).test_text(badge_label(summary))),
            )
            .test_support()
    }

    fn direct_unread_read_pin(&self, id: Id) -> Option<ChatReadPin> {
        if self.selection != Selection::Account(id)
            || self.group_management
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || self.vault_busy
            || self.dot_pane != DotPane::Chat
            || self.workbench_page != WorkbenchPage::Chat
            || self.workbench_tool.is_some()
            || self.command_palette.is_some()
            || self.saved_document.is_some()
            || self.direct_reader.is_some()
            || self.direct_search.is_some()
        {
            return None;
        }
        Some(ChatReadPin {
            given: self
                .observed_unread
                .read_pin(&self.data, &self.credentials, id)?,
            navigation: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
        })
    }
    fn mark_direct_unread(
        &mut self,
        pin: &ChatReadPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !w.is_window_active()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || !self
                .direct_unread_read_pin(pin.given.account())
                .is_some_and(|current| {
                    current.navigation == pin.navigation
                        && current.settings == pin.settings
                        && current.given == pin.given
                })
        {
            return false;
        }
        if !self
            .observed_unread
            .mark_read(&self.data, &self.credentials, &pin.given)
        {
            return false;
        }
        self.status = "Local new-message markers cleared. No remote read receipt sent.".into();
        cx.notify();
        true
    }
    pub(super) fn direct_unread_strip(&self, id: Id, cx: &mut Context<Self>) -> Option<AnyElement> {
        let summary = self.unread_summary(id)?;
        let pin = self.direct_unread_read_pin(id);
        Some(h_flex().id("direct-new-observations").flex_shrink_0().min_w_0()
            .flex_wrap().gap_2().items_center().px_4().py_2()
            .border_b_1().border_color(cx.theme().border)
            .child(div().flex_1().min_w_0().text_xs().text_color(cx.theme().muted_foreground)
                .child(description(summary).test_text(description(summary))))
            .child(Button::new("mark-direct-read").small().label("Mark read")
                .tooltip("Clear only these locally observed new-message markers. No remote read receipt.")
                .disabled(pin.is_none())
                .on_click(cx.listener(move|v,_,w,cx|if let Some(pin)=pin.as_ref(){v.mark_direct_unread(pin,w,cx);})))
            .test_support().into_any_element())
    }
    fn workspace_unread_pin(&self, id: Id) -> Option<WorkspaceUnreadPin> {
        let header = self.workspace_header_pin()?;
        if self.workspace_artifacts {
            return None;
        }
        Some(WorkspaceUnreadPin {
            header,
            given: self
                .observed_unread
                .read_pin(&self.data, &self.credentials, id)?,
        })
    }
    fn open_workspace_unread(
        &mut self,
        pin: &WorkspaceUnreadPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.workspace_header_current(&pin.header, w, cx)
            || !self
                .workspace_unread_pin(pin.given.account())
                .is_some_and(|p| p.header == pin.header && p.given == pin.given)
        {
            return false;
        }
        self.navigate(Selection::Account(pin.given.account()), w, cx);
        self.selection == Selection::Account(pin.given.account())
            && !self.app_settings_open
            && !self.group_management
    }
    pub(super) fn workspace_unread_open_button(
        &self,
        id: Id,
        target: conclave::workspace_status::Target,
        cx: &mut Context<Self>,
    ) -> Button {
        let pin = self.workspace_unread_pin(id);
        Button::new(SharedString::from(format!("workspace-route-{target:?}")))
            .small()
            .label("Open")
            .disabled(pin.is_none())
            .on_click(cx.listener(move |v, _, w, cx| {
                if let Some(pin) = pin.as_ref() {
                    v.open_workspace_unread(pin, w, cx);
                }
            }))
    }
    pub(super) fn workspace_unread_label(&self, id: Id, summary: Summary) -> impl IntoElement {
        let text = description(summary);
        div()
            .id(SharedString::from(format!("workspace-unread-{id}")))
            .text_xs()
            .child(text.clone().test_text(text))
            .test_support()
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn native_direct_local_unread_badges_and_exact_mark_read() {
        std::thread::Builder::new()
            .name("observed-unread-fixture".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                exercise(1440., 900.);
                exercise(1024., 768.);
            })
            .unwrap()
            .join()
            .unwrap();
    }
    fn synthetic_observation(v: &mut View, id: Id, remote: &str) {
        let a = v.data.account(id).unwrap().clone();
        let before = v.data.clone();
        let mut after = before.clone();
        let row=conclave::dot::verified_message_for_desktop_fixture(&a,&serde_json::json!({
            "id":remote,"room_id":a.remote_room.as_deref().unwrap(),"account_user_id":"fixture-dot-member",
            "created_at":"1970-01-01T00:01:40.020Z","content":{"text":"Synthetic local observed reply"}
        })).unwrap();
        after.append(id, row).unwrap();
        v.store.save(&after).unwrap();
        v.observed_unread.observe_live(
            &before,
            &after,
            &v.credentials,
            conclave::observed_unread::Observation {
                account: &a,
                generation: v.credentials.generation(id).unwrap(),
                started_ms: 100_000,
                now_ms: 100_100,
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
        for (name, tag) in [("Unread fixture A", "a"), ("Unread fixture B", "b")] {
            let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("fixture-profile-{tag}"));
            a.remote_room = Some(format!("fixture-room-{tag}"));
            ids.push(a.id);
            data.add_account(a).unwrap();
        }
        let [a, b]: [Id; 2] = ids.try_into().unwrap();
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
        let badge = SharedString::from(format!("unread-sidebar-{a}"));
        let account = SharedString::from(format!("account-{a}"));
        let route = SharedString::from(format!("workspace-route-Account({a})"));
        let old_workspace = app
            .update_window(handle, |_, w, cx| {
                w.render_frame(cx);
                assert!(w.try_find(badge.clone()).is_none());
                view.update(cx, |v, cx| {
                    v.credentials.set(a, "synthetic-only-a".into()).unwrap();
                    v.credentials.set(b, "synthetic-only-b".into()).unwrap();
                    synthetic_observation(v, a, "fresh-a");
                    assert_eq!(v.unread_summary(a).unwrap().count, 1);
                    assert!(v.unread_summary(b).is_none());
                    cx.notify();
                });
                w.render_frame(cx);
                assert!(w.find(badge.clone()).visible());
                assert!(
                    w.try_find(SharedString::from(format!("unread-sidebar-{b}")))
                        .is_none()
                );
                crate::desktop_workspace_dashboard_layout_smoke::reveal_workspace_button(
                    w,
                    route.clone(),
                    cx,
                );
                assert!(
                    w.find(SharedString::from(format!("workspace-unread-{a}")))
                        .visible()
                );
                let old = view.read(cx).workspace_unread_pin(a).unwrap();
                w.click(route.clone(), cx);
                w.render_frame(cx);
                assert!(view.read(cx).selection == Selection::Account(a));
                assert_eq!(view.read(cx).unread_summary(a).unwrap().count, 1);
                assert!(w.find("mark-direct-read").visible());
                view.update(cx, |v, cx| assert!(!v.open_workspace_unread(&old, w, cx)));
                // Inactive window must not clear locally observed markers.
                let pin = view.read(cx).direct_unread_read_pin(a).unwrap();
                view.update(cx, |v, cx| assert!(!v.mark_direct_unread(&pin, w, cx)));
                w.activate_window();
                old
            })
            .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.is_window_active());
            let old = view.read(cx).direct_unread_read_pin(a).unwrap();
            view.update(cx, |v, cx| {
                v.navigate(Selection::Account(b), w, cx);
                assert!(!v.mark_direct_unread(&old, w, cx));
                v.navigate(Selection::Account(a), w, cx);
                assert!(!v.mark_direct_unread(&old, w, cx));
                let earlier = v.direct_unread_read_pin(a).unwrap();
                // Inject only a second exact synthetic post-save event.
                synthetic_observation(v, a, "later-a");
                assert!(!v.mark_direct_unread(&earlier, w, cx));
                assert_eq!(v.unread_summary(a).unwrap().count, 2);
                assert!(!v.open_workspace_unread(&old_workspace, w, cx));
                cx.notify();
            });
            w.render_frame(cx);
            w.click("pin-account", cx);
            w.render_frame(cx);
            assert!(view.read(cx).data.is_account_pinned(a));
            assert!(w.find(badge.clone()).visible());
            w.click("sidebar-collapse", cx);
            w.render_frame(cx);
            assert!(w.find(badge.clone()).visible());
            w.click("sidebar-expand", cx);
            w.render_frame(cx);
            assert!(w.find(badge.clone()).visible());
            let baseline = std::fs::read(view.read(cx).store.path()).unwrap();
            w.click("mark-direct-read", cx);
            w.render_frame(cx);
            let v = view.read(cx);
            assert!(v.unread_summary(a).is_none());
            assert!(w.try_find(badge.clone()).is_none());
            assert!(w.try_find("mark-direct-read").is_none());
            assert!(w.find(account.clone()).visible());
            assert!(v.busy.is_empty() && v.dot_live.is_none() && v.dot_watch.is_none());
            assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
        })
        .unwrap();
    }
}
