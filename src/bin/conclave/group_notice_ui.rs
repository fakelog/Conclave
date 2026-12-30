//! Optional generic and explicit one-shot notices for existing public group observations.
//! No observer, network request, completion claim, or private preview is added.
use super::*;
use conclave::{
    dot_history_cursor::CatchUpReport,
    group_observed_unread::{
        CompletedScan, GroupGlobalNoticePin, GroupNoticePin, GroupNoticePreference, ScanPin,
    },
};

#[derive(Clone)]
pub(super) struct GroupBell {
    pin: GroupNoticePin,
    route: Id,
    settings: Id,
}
struct GroupBellAction {
    scope: GroupBell,
    nonce: Id,
    armed: bool,
}

/// Only the existing verified group polling callback constructs this after
/// its exact live per-member lease check and successful history merge.
pub(super) struct GroupPollEvidence<'a> {
    pin: &'a ScanPin,
    report: &'a CatchUpReport,
    observed_ids: &'a BTreeSet<String>,
    sampled_ms: u64,
    global: Option<&'a GroupGlobalNoticePin>,
}
impl<'a> GroupPollEvidence<'a> {
    pub(super) fn new(
        pin: &'a ScanPin,
        report: &'a CatchUpReport,
        observed_ids: &'a BTreeSet<String>,
        sampled_ms: u64,
    ) -> Self {
        Self {
            pin,
            report,
            observed_ids,
            sampled_ms,
            global: None,
        }
    }
    pub(super) fn with_global(mut self, global: Option<&'a GroupGlobalNoticePin>) -> Self {
        self.global = global;
        self
    }
}
fn group_desktop_notice() -> gpui::SystemNotification {
    gpui::SystemNotification {
        tag: "conclave-group-observed".into(),
        title: "Conclave".into(),
        body: "A new group message was observed. Open Conclave to view it.".into(),
        actions: vec![],
    }
}
fn emit_group_notice(window_inactive: bool, cx: &App) {
    if window_inactive {
        cx.show_system_notification(group_desktop_notice());
    }
}
fn request_group_notice(
    gate: &mut conclave::local_settings::LiveNoticeGate,
    global: bool,
    one_shot: bool,
    window_inactive: bool,
    cx: &App,
) {
    if !window_inactive || (!global && !one_shot) {
        return;
    }
    let now = std::time::Instant::now();
    let allowed = if one_shot {
        gate.record_explicit(now);
        true
    } else {
        gate.claim(now)
    };
    if allowed {
        emit_group_notice(window_inactive, cx);
    }
}
impl View {
    pub(super) fn set_dot_group_notifications(
        &mut self,
        enabled: bool,
        scope: &app_settings::SettingsScopePin,
        previous: bool,
        nonce: Id,
        cx: &mut Context<Self>,
    ) {
        if self.vault_busy
            || !self.app_settings_open
            || self.app_settings_page(cx) != AppSettingsPage::General
            || &self.app_settings_scope_pin(cx) != scope
            || self.group_notice_toggle_nonce != nonce
            || self.data.local_settings.dot_group_notifications != previous
            || previous == enabled
        {
            return;
        }
        let mut next = self.data.local_settings;
        next.dot_group_notifications = enabled;
        self.status = match self.store.save_local_settings(&mut self.data, next) {
            Ok(()) => {
                self.group_notice_toggle_nonce = Id::new_v4();
                self.group_notice_preference =
                    GroupNoticePreference::from_committed(&self.data, conclave::now_ms());
                format!(
                    "Local group notifications {}.",
                    if enabled { "enabled" } else { "disabled" }
                )
            }
            Err(error) => format!("Notification preference unchanged: {error}"),
        };
        cx.notify();
    }
    /// Capture only from an existing selected group poll, never start one.
    pub(super) fn capture_group_global_notice(
        &self,
        room: Id,
        watch: Id,
    ) -> Option<GroupGlobalNoticePin> {
        if self.selection != Selection::Room(room) || self.group_bell_watch() != Some((room, watch))
        {
            return None;
        }
        self.group_notice_preference
            .as_ref()?
            .capture(&self.data, &self.credentials, (room, watch))
            .ok()
    }
    pub(super) fn group_bell_watch(&self) -> Option<(Id, Id)> {
        self.group_watch
            .map(|(room, _, _, generation)| (room, generation))
    }
    fn group_bell_available(&self, room: Id) -> bool {
        self.selection == Selection::Room(room)
            && self.workbench_page == WorkbenchPage::Chat
            && !self.group_management
            && !self.app_settings_open
            && !self.adding
            && !self.room_creating
            && !self.vault_busy
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
            && self.saved_document.is_none()
            && self.direct_reader.is_none()
            && self.room_history_member.is_none()
            && self
                .group_bell_watch()
                .is_some_and(|(current, _)| current == room)
    }
    fn group_bell_scope(&self, room: Id) -> Option<GroupBell> {
        if !self.group_bell_available(room) {
            return None;
        }
        Some(GroupBell {
            pin: GroupNoticePin::capture(
                &self.data,
                &self.credentials,
                self.group_bell_watch()?,
                conclave::now_ms(),
            )
            .ok()?,
            route: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
        })
    }
    fn group_bell_current(&self, scope: &GroupBell) -> bool {
        self.group_bell_available(scope.pin.room())
            && self.profile_switch_route_generation == scope.route
            && self.app_settings_scope_generation == scope.settings
            && scope
                .pin
                .current(&self.data, &self.credentials, self.group_bell_watch())
    }
    pub(super) fn clear_group_bell(&mut self) {
        self.group_bell = None;
        self.group_bell_nonce = Id::new_v4();
    }
    pub(super) fn reconcile_group_bell(&mut self) {
        if self
            .group_bell
            .as_ref()
            .is_some_and(|armed| !self.group_bell_current(armed))
        {
            self.clear_group_bell();
        }
    }
    fn group_bell_action(&self, room: Id) -> Option<GroupBellAction> {
        Some(GroupBellAction {
            scope: self.group_bell_scope(room)?,
            nonce: self.group_bell_nonce,
            armed: self
                .group_bell
                .as_ref()
                .is_some_and(|armed| self.group_bell_current(armed)),
        })
    }
    fn toggle_group_bell(
        &mut self,
        action: &GroupBellAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.keyboard_find_available(w, cx)
            || w.has_active_prompt()
            || self.group_bell_nonce != action.nonce
            || !self.group_bell_current(&action.scope)
            || action.armed
                != self
                    .group_bell
                    .as_ref()
                    .is_some_and(|armed| self.group_bell_current(armed))
        {
            return;
        }
        let fresh = self.group_bell_scope(action.scope.pin.room());
        self.clear_group_bell();
        if action.armed {
            self.status = "One-shot group message notice cancelled.".into();
        } else if let Some(fresh) = fresh {
            self.group_bell = Some(fresh);
            self.status = "Armed once for a new verified public group message on the existing observation. No completion guarantee; desktop notice only while unfocused.".into();
        }
        cx.notify();
    }
    pub(super) fn group_bell_button(&self, room: Id, cx: &mut Context<Self>) -> Button {
        use gpui_kit::{assets::IconName, component::Selectable as _};
        let action = self.group_bell_action(room);
        let armed = action.as_ref().is_some_and(|action| action.armed);
        let title = if armed {
            "Cancel one-shot group message notice"
        } else if action.is_some() {
            "Notify once on next new observed group message"
        } else {
            "One-shot group notice requires an existing group observation"
        };
        Button::new("group-message-bell")
            .icon(IconName::Bell)
            .small()
            .ghost()
            .selected(armed)
            .rounded_full()
            .w(rems(2.))
            .h(rems(2.))
            .tooltip(title)
            .accessibility_label(title)
            .aria_selected(armed)
            .disabled(action.is_none())
            .on_click(cx.listener(move |this, _, w, cx| {
                if let Some(action) = &action {
                    this.toggle_group_bell(action, w, cx);
                }
            }))
    }

    /// The calling group observer has already verified the exact live
    /// worker lease, selected group and scan route. Preserve the existing
    /// Store-before-observation ordering; a failed write cannot consume a notice.
    pub(super) fn commit_group_observation(
        &mut self,
        next: Snapshot,
        changed_state: bool,
        evidence: Option<GroupPollEvidence<'_>>,
        cx: &App,
    ) -> conclave::Result<()> {
        if changed_state {
            self.store.save(&next)?;
        }
        let completed_ms = conclave::now_ms();
        let window_inactive = cx.active_window().is_none();
        let qualified = evidence.map_or_else(Default::default, |evidence| {
            let notice = self
                .group_bell
                .as_ref()
                .filter(|armed| self.group_bell_current(armed))
                .map(|armed| &armed.pin);
            let global = evidence.global.zip(self.group_notice_preference.as_ref());
            let after = if changed_state { &next } else { &self.data };
            self.group_observed_unread.complete_scan_with_notices(
                &self.data,
                after,
                &self.credentials,
                CompletedScan {
                    pin: evidence.pin,
                    report: evidence.report,
                    observed_ids: evidence.observed_ids,
                    sampled_ms: evidence.sampled_ms,
                    completed_ms,
                    window_inactive,
                },
                notice,
                global,
            )
        });
        if changed_state {
            self.data = next;
            #[cfg(all(target_os = "linux", feature = "portal-open"))]
            self.cancel_group_link_if_source_changed();
        }
        let one_shot = qualified.one_shot
            && self
                .group_bell
                .as_ref()
                .is_some_and(|armed| self.group_bell_current(armed));
        if one_shot {
            self.clear_group_bell();
        }
        request_group_notice(
            &mut self.live_notice_gate,
            qualified.global,
            one_shot,
            window_inactive,
            cx,
        );
        Ok(())
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::{component::WindowExt as _, test::TestWindowExt};
    use std::{cell::RefCell, rc::Rc, time::Duration};

    fn synthetic_poll(
        v: &mut View,
        group: Id,
        member: Id,
        watch: Id,
        remote: Option<&str>,
        cx: &App,
    ) -> conclave::Result<()> {
        synthetic_poll_with_options(v, group, member, watch, remote, cx, PollOptions::default())
    }
    #[derive(Default)]
    struct PollOptions<'a> {
        global: Option<&'a GroupGlobalNoticePin>,
        persist: Option<bool>,
    }
    fn synthetic_poll_with_options(
        v: &mut View,
        group: Id,
        member: Id,
        watch: Id,
        remote: Option<&str>,
        cx: &App,
        options: PollOptions<'_>,
    ) -> conclave::Result<()> {
        // Real local Store commit and exact verified-message projection. No
        // worker, adapter, socket, or provider. Separate steps by clock ticks
        // so strict post-baseline/arm timestamp evidence is deterministic.
        std::thread::sleep(Duration::from_millis(8));
        let started = conclave::now_ms();
        let started_pin = ScanPin::capture(
            &v.data,
            &v.credentials,
            group,
            member,
            watch,
            &conclave::group_observed_unread::ScanBoundary {
                anchor: None,
                started_ms: started,
                normal: true,
            },
        )?;
        let mut next = v.data.clone();
        let mut ids = BTreeSet::new();
        if let Some(remote) = remote {
            let a = v.data.account(member)?.clone();
            let t =
                time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(started) * 1_000_000)
                    .unwrap();
            let stamp = format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
                t.year(),
                u8::from(t.month()),
                t.day(),
                t.hour(),
                t.minute(),
                t.second(),
                t.millisecond()
            );
            let row = conclave::dot::verified_message_for_desktop_fixture(
                &a,
                &serde_json::json!({
                    "id":remote,"room_id":a.remote_room,"account_user_id":"fixture-dot-member","created_at":stamp,
                    "content":{"text":"Synthetic public message body"}
                }),
            )?;
            let joined = next
                .rooms
                .iter()
                .find(|r| r.id == group)
                .unwrap()
                .member_epoch(member)?
                .joined_at_ms;
            let projection = conclave::room_async_projection::RoomProjection::capture(
                &next, member, group, joined,
            )?;
            projection.merge_celsius(
                &mut next,
                conclave::dot_celsius::CelsiusObservation {
                    account: member,
                    profile: a.remote_profile.unwrap(),
                    room: a.remote_room.unwrap(),
                    event: conclave::dot_celsius::CelsiusEvent::Message {
                        message: Box::new(row),
                        update: false,
                    },
                },
            )?;
            ids.insert(remote.to_owned());
        }
        let report = CatchUpReport {
            pages: 1,
            observed_ids: ids.len(),
            ..Default::default()
        };
        v.commit_group_observation(
            next,
            options.persist.unwrap_or(remote.is_some()),
            Some(
                GroupPollEvidence::new(&started_pin, &report, &ids, conclave::now_ms())
                    .with_global(options.global),
            ),
            cx,
        )
    }
    #[::core::prelude::v1::test]
    fn native_group_bell_exact_one_shot_existing_observation() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            std::thread::Builder::new()
                .name(format!("group-bell-fixture-{width}"))
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise(width, height))
                .unwrap()
                .join()
                .unwrap();
        }
    }
    fn exercise(width: f32, height: f32) {
        let dir = tempfile::tempdir().unwrap();
        let live = dir.path().join("live");
        std::fs::create_dir(&live).unwrap();
        let path = live.join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut a = Account::new(
            "Synthetic group member",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        a.remote_profile = Some("group-bell-profile".into());
        a.remote_room = Some("group-bell-room".into());
        let member = a.id;
        data.add_account(a).unwrap();
        let group = data
            .create_owned_room("Synthetic public group", vec![member], RoomMode::Manual)
            .unwrap();
        data.rooms[0]
            .member_epochs
            .get_mut(&member)
            .unwrap()
            .joined_at_ms = conclave::now_ms() - 1000;
        store.save(&data).unwrap();
        let original = std::fs::read(&path).unwrap();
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
        let watch = Id::new_v4();
        app.update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                // Navigate before any synthetic credential exists and
                // immediately stop normal watcher. Only inert future-due
                // tuples are installed for the actual Bell UI.
                v.navigate(Selection::Room(group), w, cx);
                v.set_group_watch(None);
                v.inspector = false;
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(w.find("group-message-bell").disabled(), Some(true));
            view.update(cx, |v, cx| {
                v.credentials
                    .set(member, "synthetic-group-bell-not-a-real-token".into())
                    .unwrap();
                v.set_group_watch(Some((group, u64::MAX, 0, watch)));
                cx.notify();
            });
            w.render_frame(cx);
            assert_ne!(w.find("group-message-bell").disabled(), Some(true));
            assert_eq!(
                w.find("group-message-bell").label(),
                Some("Notify once on next new observed group message")
            );
            let old = view.read(cx).group_bell_action(group).unwrap();
            let cover = w.open_dialog(cx, |d, _, _| {
                d.title("Synthetic cover")
                    .child(div().child("No group authorization"))
            });
            w.render_frame(cx);
            view.update(cx, |v, cx| {
                v.toggle_group_bell(&old, w, cx);
                assert!(v.group_bell.is_none());
            });
            w.close_dialog_by_id(cover, cx);
            w.render_frame(cx);
            let identity = w.find("conversation-identity-pill").bounds();
            let bell = w.find("group-message-bell").bounds();
            assert!(identity.origin.x + identity.size.width <= bell.origin.x);
            let rest = crate::live_runs::assert_stock_glyph(w, bell.center(), "Group Bell unarmed");
            w.click("group-message-bell", cx);
            w.render_frame(cx);
            assert_eq!(w.find("group-message-bell").selected(), Some(true));
            assert!(view.read(cx).group_bell.is_some());
            w.hover("workspace", cx);
            w.render_frame(cx);
            let armed = crate::live_runs::assert_stock_glyph(
                w,
                w.find("group-message-bell").bounds().center(),
                "Group Bell armed",
            );
            assert_ne!(rest, armed, "armed Bell must have stock selected fill");
            view.update(cx, |v, cx| {
                v.toggle_group_bell(&old, w, cx);
                assert!(v.group_bell.is_some());
                v.set_group_watch(Some((group, u64::MAX - 1, 1, watch)));
                assert!(v.group_bell.is_some());
                assert_eq!(v.group_bell_watch(), Some((group, watch)));
                cx.notify();
            });
            assert_eq!(std::fs::read(&path).unwrap(), original);
            w.click("group-message-bell", cx);
            w.render_frame(cx);
            assert!(view.read(cx).group_bell.is_none());
            // Re-arm after explicit cancellation. First complete scan is
            // baseline only even when it contains newly observed public text.
            w.click("group-message-bell", cx);
            w.render_frame(cx);
            view.update(cx, |v, cx| {
                synthetic_poll(v, group, member, watch, Some("baseline-public"), cx).unwrap();
                assert!(v.group_bell.is_some());
            });
            // A fabricated uncommitted "no change" snapshot is never evidence:
            // both notice and unread must use the actual committed state.
            view.update(cx, |v, cx| {
                let before = v.group_unread_summary(group);
                synthetic_poll_with_options(
                    v,
                    group,
                    member,
                    watch,
                    Some("unsaved-public"),
                    cx,
                    PollOptions {
                        persist: Some(false),
                        ..Default::default()
                    },
                )
                .unwrap();
                assert!(v.group_bell.is_some());
                assert!(v.group_unread_summary(group) == before);
                assert!(
                    !v.data.rooms[0]
                        .messages
                        .iter()
                        .any(|r| r.remote_id.as_deref() == Some("unsaved-public"))
                );
                assert!(
                    !v.store.load().unwrap().rooms[0]
                        .messages
                        .iter()
                        .any(|r| r.remote_id.as_deref() == Some("unsaved-public"))
                );
            });
            // Store failure must neither consume nor mutate a notice or row.
            let moved = dir.path().join("moved");
            std::fs::rename(&live, &moved).unwrap();
            std::fs::create_dir(&live).unwrap();
            view.update(cx, |v, cx| {
                assert!(
                    synthetic_poll(v, group, member, watch, Some("failed-public"), cx).is_err()
                );
                assert!(v.group_bell.is_some());
                assert!(
                    !v.data.rooms[0]
                        .messages
                        .iter()
                        .any(|r| r.remote_id.as_deref() == Some("failed-public"))
                );
            });
            std::fs::remove_dir(&live).unwrap();
            std::fs::rename(&moved, &live).unwrap();
            view.update(cx, |v, cx| {
                synthetic_poll(v, group, member, watch, Some("fresh-public"), cx).unwrap();
                assert!(v.group_bell.is_none());
                assert!(
                    v.data.rooms[0]
                        .messages
                        .iter()
                        .any(|r| r.remote_id.as_deref() == Some("fresh-public"))
                );
                assert_eq!(v.group_bell_watch(), Some((group, watch)));
                synthetic_poll(v, group, member, watch, Some("later-public"), cx).unwrap();
                assert!(v.group_bell.is_none());
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(w.find("group-message-bell").selected(), Some(false));
            // The shared compact header retains the existing title and
            // controls without intersecting the new Bell.
            view.update(cx, |v, cx| {
                v.inspector = true;
                cx.notify();
            });
            w.render_frame(cx);
            let identity = w.find("conversation-identity-pill").bounds();
            let bell = w.find("group-message-bell").bounds();
            assert!(identity.origin.x + identity.size.width <= bell.origin.x);
            assert!(w.find("group-message-bell").visible());
            w.activate_window();
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.is_window_active());
            assert!(cx.active_window().is_some());
            view.update(cx, |v, cx| {
                v.inspector = false;
                cx.notify();
            });
            w.render_frame(cx);
            w.click("group-message-bell", cx);
            w.render_frame(cx);
            assert!(view.read(cx).group_bell.is_some());
            view.update(cx, |v, cx| {
                let before = v.group_unread_summary(group);
                synthetic_poll(v, group, member, watch, Some("focused-public"), cx).unwrap();
                assert!(v.group_bell.is_none());
                assert!(v.group_unread_summary(group) == before);
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(w.find("group-message-bell").selected(), Some(false));
            w.click("group-message-bell", cx);
            w.render_frame(cx);
            let old = view.read(cx).group_bell_action(group).unwrap();
            view.update(cx, |v, cx| {
                v.credentials
                    .set(member, "replacement-synthetic-token".into())
                    .unwrap();
                v.reconcile_group_bell();
                assert!(v.group_bell.is_none());
                v.toggle_group_bell(&old, w, cx);
                assert!(v.group_bell.is_none());
                cx.notify();
            });
            w.render_frame(cx);
            w.click("group-message-bell", cx);
            w.render_frame(cx);
            view.update(cx, |v, cx| {
                assert!(v.group_bell.is_some());
                v.app_settings_scope_generation = Id::new_v4();
                v.reconcile_group_bell();
                assert!(v.group_bell.is_none());
                cx.notify();
            });
            w.render_frame(cx);
            w.click("group-message-bell", cx);
            w.render_frame(cx);
            let old = view.read(cx).group_bell_action(group).unwrap();
            view.update(cx, |v, cx| {
                assert!(v.group_bell.is_some());
                v.set_group_watch(Some((group, u64::MAX, 0, Id::new_v4())));
                assert!(v.group_bell.is_none());
                v.toggle_group_bell(&old, w, cx);
                assert!(v.group_bell.is_none());
                // Exact old watch cannot consume new scope.
                let current = v.group_bell_scope(group).unwrap();
                v.group_bell = Some(current);
                synthetic_poll(v, group, member, watch, None, cx).unwrap();
                assert!(v.group_bell.is_some());
                v.invalidate_profile_switch_route();
                assert!(v.group_bell.is_none());
                v.set_group_watch(None);
                assert!(
                    v.dot_live.is_none()
                        && v.dot_watch.is_none()
                        && v.group_observation_leases.is_empty()
                        && v.busy.is_empty()
                );
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(w.find("group-message-bell").disabled(), Some(true));
            // Same stock switch as direct notifications, independent opt-in.
            w.click("app-settings-open", cx);
            crate::app_settings::click_settings_page(w, "General & Security", cx);
            let settings = view.read(cx).app_settings_state.clone();
            settings.update(cx, |state, cx| state.set_query("notifications", w, cx));
            w.render_frame(cx);
            assert!(!view.read(cx).data.local_settings.dot_group_notifications);
            assert!(view.read(cx).group_notice_preference.is_none());
            let old_scope = view.read(cx).app_settings_scope_pin(cx);
            let old_nonce = view.read(cx).group_notice_toggle_nonce;
            let before = std::fs::read(&path).unwrap();
            w.click("app-settings-back", cx);
            w.click("app-settings-open", cx);
            crate::app_settings::click_settings_page(w, "General & Security", cx);
            let settings = view.read(cx).app_settings_state.clone();
            settings.update(cx, |state, cx| state.set_query("notifications", w, cx));
            w.render_frame(cx);
            view.update(cx, |v, cx| {
                v.set_dot_group_notifications(true, &old_scope, false, old_nonce, cx);
                assert!(!v.data.local_settings.dot_group_notifications);
                assert!(v.group_notice_preference.is_none());
                assert_eq!(v.group_notice_toggle_nonce, old_nonce);
            });
            assert_eq!(std::fs::read(&path).unwrap(), before);
            w.within("settings-group-notifications").click("check", cx);
            assert!(
                view.read(cx)
                    .store
                    .load()
                    .unwrap()
                    .local_settings
                    .dot_group_notifications
            );
            assert!(!view.read(cx).data.local_settings.dot_live_notifications);
            // Existing selected route is unchanged; preference never creates a watcher.
            view.update(cx, |v, cx| {
                assert!(v.group_notice_preference.is_some());
                assert!(v.group_watch.is_none() && v.dot_watch.is_none() && v.dot_live.is_none());
                assert!(v.busy.is_empty() && v.group_observation_leases.is_empty());
                // Install only a future-due inert watch for an exact captured generation.
                v.set_group_watch(Some((group, u64::MAX, 0, watch)));
                cx.notify();
            });
            let old = view
                .read(cx)
                .capture_group_global_notice(group, watch)
                .unwrap();
            w.within("settings-dot-notifications").click("check", cx);
            assert!(view.read(cx).data.local_settings.dot_live_notifications);
            let stale_toggle_scope = view.read(cx).app_settings_scope_pin(cx);
            let stale_toggle_nonce = view.read(cx).group_notice_toggle_nonce;
            // Failed save must leave persistent preference and exact captured pin alone.
            let moved = dir.path().join("moved-setting");
            std::fs::rename(&live, &moved).unwrap();
            std::fs::create_dir(&live).unwrap();
            w.within("settings-group-notifications").click("check", cx);
            assert!(view.read(cx).data.local_settings.dot_group_notifications);
            assert!(view.read(cx).group_notice_preference.is_some());
            assert_eq!(view.read(cx).group_notice_toggle_nonce, stale_toggle_nonce);
            std::fs::remove_dir(&live).unwrap();
            std::fs::rename(&moved, &live).unwrap();
            w.within("settings-group-notifications").click("check", cx);
            assert!(
                !view
                    .read(cx)
                    .store
                    .load()
                    .unwrap()
                    .local_settings
                    .dot_group_notifications
            );
            assert!(view.read(cx).group_notice_preference.is_none());
            assert!(
                view.read(cx)
                    .capture_group_global_notice(group, watch)
                    .is_none()
            );
            w.within("settings-group-notifications").click("check", cx);
            assert!(
                view.read(cx)
                    .store
                    .load()
                    .unwrap()
                    .local_settings
                    .dot_group_notifications
            );
            view.update(cx, |v, cx| {
                let committed = std::fs::read(&path).unwrap();
                v.set_dot_group_notifications(
                    false,
                    &stale_toggle_scope,
                    true,
                    stale_toggle_nonce,
                    cx,
                );
                assert!(v.data.local_settings.dot_group_notifications);
                assert_ne!(v.group_notice_toggle_nonce, stale_toggle_nonce);
                assert_eq!(std::fs::read(&path).unwrap(), committed);
                // This focused synthetic scan cannot request a desktop notice;
                // as in core ABA tests, the old captured pin is never current.
                synthetic_poll_with_options(
                    v,
                    group,
                    member,
                    watch,
                    Some("old-pref-scan"),
                    cx,
                    PollOptions {
                        global: Some(&old),
                        ..Default::default()
                    },
                )
                .unwrap();
                assert!(v.group_notice_preference.is_some());
                assert!(v.capture_group_global_notice(group, watch).is_some());
                assert_eq!(v.group_bell_watch(), Some((group, watch)));
                v.set_group_watch(None);
                cx.notify();
            });
            w.within("settings-group-notifications").click("check", cx);
            assert!(!view.read(cx).data.local_settings.dot_group_notifications);
            assert!(view.read(cx).data.local_settings.dot_live_notifications);
            w.within("settings-dot-notifications").click("check", cx);
            assert!(!view.read(cx).data.local_settings.dot_live_notifications);
        })
        .unwrap();
    }
    #[::core::prelude::v1::test]
    fn group_notice_backend_generic_only_and_focused_silent() {
        let mut cx = gpui::TestAppContext::single();
        let mut gate = conclave::local_settings::LiveNoticeGate::default();
        cx.update(|app| {
            app.set_app_identity(super::super::live_notices::APP_ID, "Conclave");
            // Both eligible categories produce a single generic notice; a
            // succeeding global is coalesced and never retried.
            request_group_notice(&mut gate, true, true, app.active_window().is_none(), app);
            request_group_notice(&mut gate, true, false, app.active_window().is_none(), app);
            // A preceding direct one-shot rewrites the same shared cooldown.
            gate.record_explicit(std::time::Instant::now());
            request_group_notice(&mut gate, true, false, app.active_window().is_none(), app);
            // Explicit group Bell bypasses the global cooldown as before.
            request_group_notice(&mut gate, false, true, app.active_window().is_none(), app);
        });
        cx.add_empty_window().update(|window, app| {
            window.activate_window();
            assert!(app.active_window().is_some());
            request_group_notice(&mut gate, true, true, app.active_window().is_none(), app);
        });
        assert_eq!(
            cx.shown_system_notifications(),
            vec![group_desktop_notice(), group_desktop_notice()]
        );
        let notice = group_desktop_notice();
        assert_eq!(
            notice.body.as_ref(),
            "A new group message was observed. Open Conclave to view it."
        );
        assert!(notice.actions.is_empty());
    }
}
