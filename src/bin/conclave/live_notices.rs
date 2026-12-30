//! Optional generic local desktop notifications. No secrets, routing actions
//! or provider work is started by either the preference or test button.
use super::*;
use conclave::local_settings::fresh_live_dot_reply;
use gpui_kit::component::WindowExt as _;

pub(super) const APP_ID: &str = "io.github.fakelog.Conclave";
fn desktop_notice(test: bool) -> gpui::SystemNotification {
    let (tag, body) = if test {
        (
            "conclave-test",
            "Desktop notification test. No account data was included.",
        )
    } else {
        (
            "conclave-dot-live",
            "A new Dot assistant message was observed. Open Conclave to view it.",
        )
    };
    gpui::SystemNotification {
        tag: tag.into(),
        title: "Conclave".into(),
        body: body.into(),
        actions: vec![],
    }
}
#[derive(Clone)]
pub(super) struct LiveBellPin {
    account: Account,
    credential: Id,
    lifecycle: Option<Id>,
    lease: Arc<AtomicBool>,
    mode: DotLiveMode,
    route: Id,
    settings: Id,
}
impl LiveBellPin {
    pub(super) fn matches(&self, other: &Self) -> bool {
        self.account == other.account
            && self.credential == other.credential
            && self.lifecycle == other.lifecycle
            && Arc::ptr_eq(&self.lease, &other.lease)
            && self.mode == other.mode
            && self.route == other.route
            && self.settings == other.settings
    }
}
pub(super) struct LiveActivity {
    pin: LiveBellPin,
    label: SharedString,
}
pub(super) struct LiveBell {
    pin: LiveBellPin,
    armed_ms: u64,
}
#[derive(Clone)]
struct BellAction {
    pin: LiveBellPin,
    nonce: Id,
    armed: bool,
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct NotificationTestPin {
    scope: app_settings::SettingsScopePin,
    direct: bool,
    direct_nonce: Id,
    group: bool,
    group_nonce: Id,
}

impl View {
    pub(super) fn set_dot_live_notifications(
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
            || self.live_notice_toggle_nonce != nonce
            || self.data.local_settings.dot_live_notifications != previous
            || previous == enabled
        {
            return;
        }
        let mut next = self.data.local_settings;
        next.dot_live_notifications = enabled;
        self.status = match self.store.save_local_settings(&mut self.data, next) {
            Ok(()) => {
                self.live_notice_toggle_nonce = Id::new_v4();
                format!(
                    "Local live Dot notifications {}.",
                    if enabled { "enabled" } else { "disabled" }
                )
            }
            Err(error) => format!("Notification preference unchanged: {error}"),
        };
        cx.notify();
    }
    /// The generic test is independent of any account or notification
    /// category. Bind its painted action to both committed preferences.
    pub(super) fn notification_test_pin(&self, cx: &App) -> Option<NotificationTestPin> {
        let direct = self.data.local_settings.dot_live_notifications;
        let group = self.data.local_settings.dot_group_notifications;
        if self.vault_busy
            || !self.app_settings_open
            || self.app_settings_page(cx) != AppSettingsPage::General
            || (!direct && !group)
        {
            return None;
        }
        Some(NotificationTestPin {
            scope: self.app_settings_scope_pin(cx),
            direct,
            direct_nonce: self.live_notice_toggle_nonce,
            group,
            group_nonce: self.group_notice_toggle_nonce,
        })
    }
    pub(super) fn test_dot_notification(
        &mut self,
        pin: &NotificationTestPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.notification_test_pin(cx).as_ref() != Some(pin)
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || w.has_active_prompt()
        {
            return;
        }
        cx.show_system_notification(desktop_notice(true));
        self.status = "Test desktop notification requested; the desktop controls delivery.".into();
        cx.notify();
    }
    pub(super) fn live_bell_pin(&self, id: Id) -> Option<LiveBellPin> {
        let (account, lease) = self.dot_live.as_ref()?;
        if account.id != id
            || account.provider != Provider::Dot
            || account.remote_profile.is_none()
            || account.remote_room.is_none()
            || lease.load(Ordering::Acquire)
            || self.selection != Selection::Account(id)
            || self.dot_pane != DotPane::Chat
            || self.workbench_page != WorkbenchPage::Chat
            || self.app_settings_open
            || self.group_management
            || self.adding
            || self.room_creating
            || self.vault_busy
            || self.workbench_tool.is_some()
            || self.command_palette.is_some()
            || self.saved_document.is_some()
            || self
                .data
                .active_account_for(account, conclave::active_route::RouteUse::Direct)
                .is_err()
        {
            return None;
        }
        Some(LiveBellPin {
            account: account.clone(),
            credential: self.credentials.generation(id)?,
            lifecycle: self.data.account_lifecycle_revision(id).ok()?,
            lease: lease.clone(),
            mode: self.dot_live_mode,
            route: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
        })
    }
    /// Called only after the existing authenticated live callback admits an
    /// activity event. Unknown wire states are not admitted by the parser;
    /// absence of an event is not evidence of idle or completion.
    pub(super) fn record_live_activity(
        &mut self,
        pin: &LiveBellPin,
        busy: bool,
        label: Option<&str>,
    ) {
        if !self
            .live_bell_pin(pin.account.id)
            .is_some_and(|current| current.matches(pin))
        {
            return;
        }
        self.live_activity = busy.then(|| {
            let label = label
                .filter(|s| s.len() <= 512 && !s.chars().any(|c| {
                    c.is_control() || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
                }))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Busy");
            LiveActivity {
                pin: pin.clone(),
                label: format!("Last observed: {label}").into(),
            }
        });
    }
    pub(super) fn reconcile_live_activity(&mut self) {
        if self.live_activity.as_ref().is_some_and(|activity| {
            !self
                .live_bell_pin(activity.pin.account.id)
                .is_some_and(|current| current.matches(&activity.pin))
        }) {
            self.live_activity = None;
        }
    }
    pub(super) fn live_activity_label(&self, id: Id, cx: &App) -> Option<impl IntoElement> {
        let activity = self.live_activity.as_ref()?;
        if !self
            .live_bell_pin(id)
            .is_some_and(|current| current.matches(&activity.pin))
        {
            return None;
        }
        let label = activity.label.clone();
        let tooltip: SharedString = format!(
            "{label}\nLast admitted busy observation; not current status or a delivery guarantee."
        )
        .into();
        Some(
            div()
                .id("dot-live-activity")
                .role(gpui_kit::Role::Status)
                .aria_label(label.clone())
                .min_w_0()
                .w_full()
                .truncate()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(label.clone().test_text(label.clone()))
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(tooltip.clone()).build(window, cx)
                })
                .test_support(),
        )
    }
    pub(super) fn clear_live_bell(&mut self) {
        self.live_bell = None;
        self.live_bell_nonce = Id::new_v4();
    }
    pub(super) fn reconcile_live_bell(&mut self) {
        if self.live_bell.as_ref().is_some_and(|armed| {
            !self
                .live_bell_pin(armed.pin.account.id)
                .is_some_and(|current| current.matches(&armed.pin))
        }) {
            self.clear_live_bell();
        }
    }
    fn bell_action(&self, id: Id) -> Option<BellAction> {
        let pin = self.live_bell_pin(id)?;
        let armed = self
            .live_bell
            .as_ref()
            .is_some_and(|armed| armed.pin.matches(&pin));
        Some(BellAction {
            pin,
            nonce: self.live_bell_nonce,
            armed,
        })
    }
    fn toggle_live_bell(&mut self, action: &BellAction, w: &mut Window, cx: &mut Context<Self>) {
        if !self.keyboard_find_available(w, cx) {
            return;
        }
        let Some(current) = self.bell_action(action.pin.account.id) else {
            return;
        };
        if !current.pin.matches(&action.pin)
            || current.nonce != action.nonce
            || current.armed != action.armed
        {
            return;
        }
        self.clear_live_bell();
        if action.armed {
            self.status = "One-shot Dot message notice cancelled.".into();
        } else {
            self.live_bell = Some(LiveBell {
                pin: current.pin,
                armed_ms: conclave::now_ms(),
            });
            self.status = "Armed once for a new verified message on the existing observation. No completion guarantee; desktop notice only while unfocused.".into();
        }
        cx.notify();
    }
    pub(super) fn live_bell_button(&self, id: Id, cx: &mut Context<Self>) -> Button {
        use gpui_kit::{assets::IconName, component::Selectable as _};
        let action = self.bell_action(id);
        let armed = action.as_ref().is_some_and(|action| action.armed);
        let title = if armed {
            "Cancel one-shot message notice"
        } else if action.is_some() {
            "Notify once on next new observed Dot message"
        } else {
            "One-shot message notice requires an existing live observation"
        };
        Button::new("dot-message-bell")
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
                    this.toggle_live_bell(action, w, cx);
                }
            }))
    }
    /// Only from the already authenticated callback, before its Store write.
    pub(super) fn qualifies_one_shot_live_notice(
        &self,
        after: &Snapshot,
        id: Id,
        started_ms: u64,
        now_ms: u64,
    ) -> bool {
        self.live_bell.as_ref().is_some_and(|armed| {
            self.live_bell_pin(id)
                .is_some_and(|current| current.matches(&armed.pin))
                && armed.armed_ms.checked_add(1).is_some_and(|lower| {
                    conclave::local_settings::fresh_observed_dot_message(
                        &self.data,
                        after,
                        id,
                        lower.max(started_ms),
                        now_ms,
                    )
                })
        })
    }
    pub(super) fn qualifies_live_dot_notice(
        &self,
        after: &Snapshot,
        id: Id,
        started_ms: u64,
        cx: &App,
    ) -> bool {
        cx.active_window().is_none()
            && fresh_live_dot_reply(&self.data, after, id, started_ms, conclave::now_ms())
    }
    /// Existing exact verified callback only. Save before changing the view,
    /// unread markers or consuming either notification.
    pub(super) fn commit_live_observation(
        &mut self,
        next: Snapshot,
        added: bool,
        observation: conclave::observed_unread::Observation<'_>,
        cx: &mut Context<Self>,
    ) -> conclave::Result<()> {
        let id = observation.account.id;
        let global = added && self.qualifies_live_dot_notice(&next, id, observation.started_ms, cx);
        let one_shot = added
            && self.qualifies_one_shot_live_notice(
                &next,
                id,
                observation.started_ms,
                observation.now_ms,
            );
        self.store.save(&next)?;
        self.record_tail_badge(&next, &observation, cx);
        self.observed_unread
            .observe_live(&self.data, &next, &self.credentials, observation);
        self.data = next;
        #[cfg(all(target_os = "linux", feature = "portal-open"))]
        self.cancel_reader_link_if_source_changed();
        self.status = format!(
            "{}: room message observed (not turn completion)",
            self.dot_live_mode.label()
        );
        self.request_live_dot_notice(global, one_shot, cx);
        Ok(())
    }
    pub(super) fn request_live_dot_notice(&mut self, global: bool, one_shot: bool, cx: &App) {
        if one_shot {
            self.clear_live_bell();
        }
        emit_live_notice(
            &mut self.live_notice_gate,
            global && self.data.local_settings.dot_live_notifications,
            one_shot,
            cx,
        );
        if one_shot {
            self.status =
                "One-shot notice consumed by a new verified Dot message (not turn completion)."
                    .into();
        }
    }
}

fn emit_live_notice(
    gate: &mut conclave::local_settings::LiveNoticeGate,
    global: bool,
    one_shot: bool,
    cx: &App,
) {
    if cx.active_window().is_none() && (one_shot || global) {
        let now = std::time::Instant::now();
        let allowed = if one_shot {
            gate.record_explicit(now);
            true
        } else {
            gate.claim(now)
        };
        if allowed {
            cx.show_system_notification(desktop_notice(false));
        }
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn live_bell_exact_pointer_and_stale_actions() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            std::thread::Builder::new()
                .name(format!("live-bell-fixture-{width}"))
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise_live_bell(width, height))
                .unwrap()
                .join()
                .unwrap();
        }
    }
    fn exercise_live_bell(width: f32, height: f32) {
        use gpui_kit::test::TestWindowExt;
        use std::{cell::RefCell, rc::Rc};
        let mut data = Snapshot::default();
        let mut account = Account::new(
            "Fixture Dot",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.remote_profile = Some("fixture-profile".into());
        account.remote_room = Some("fixture-room".into());
        let id = account.id;
        data.add_account(account.clone()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let live_dir = dir.path().join("live");
        std::fs::create_dir(&live_dir).unwrap();
        let path = live_dir.join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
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
                        size: size(px(width), px(height)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |window, cx| {
                    let view = cx.new(move |cx| View::new(store, data, window, cx));
                    *capture.borrow_mut() = Some(view.clone());
                    view
                },
            )
        });
        cx.run_until_parked();
        let handle = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = cell.borrow_mut().take().unwrap();
        cx.update_window(handle, |_, w, cx| {
            view.update(cx, |v, _| {
                v.credentials
                    .set(id, "fixture-not-a-real-token".into())
                    .unwrap();
            });
            w.render_frame(cx);
            w.click(SharedString::from(format!("account-{id}")), cx);
            w.render_frame(cx);
            assert_eq!(w.find("dot-message-bell").disabled(), Some(true));
            // Register only an inert exact lease; no Adapter or observer is created.
            let flag = Arc::new(AtomicBool::new(false));
            view.update(cx, |v, cx| {
                v.dot_pane = DotPane::Chat;
                v.workbench_page = WorkbenchPage::Chat;
                v.inspector = true;
                v.dot_live = Some((account.clone(), flag.clone()));
                v.clear_live_bell();
                cx.notify();
            });
            w.render_frame(cx);
            assert_ne!(w.find("dot-message-bell").disabled(), Some(true));
            let rest = crate::live_runs::assert_stock_glyph(w, w.find("dot-message-bell").bounds().center(), "Direct Bell unarmed");
            let old = view.update(cx, |v, _| v.bell_action(id).unwrap());
            w.click("dot-message-bell", cx);
            w.render_frame(cx);
            assert!(view.read(cx).live_bell.is_some());
            w.hover("workspace", cx);
            w.render_frame(cx);
            assert_eq!(w.find("dot-message-bell").selected(), Some(true));
            let armed = crate::live_runs::assert_stock_glyph(w, w.find("dot-message-bell").bounds().center(), "Direct Bell armed");
            assert_ne!(rest, armed, "armed Bell must have stock selected fill");
            assert!(!view.read(cx).data.local_settings.dot_live_notifications);
            view.update(cx, |v, cx| v.toggle_live_bell(&old, w, cx));
            assert!(view.read(cx).live_bell.is_some());
            w.click("dot-message-bell", cx);
            w.render_frame(cx);
            assert!(view.read(cx).live_bell.is_none());
            w.click("dot-message-bell", cx);
            w.render_frame(cx);
            assert!(view.read(cx).live_bell.is_some());
            assert_eq!(std::fs::read(&path).unwrap(), original);
            // Exact synthetic verified rows, no network. Time is fixed relative
            // to the injected arm time; the real commit path is used.
            view.update(cx, |v,cx| {
                let now=conclave::now_ms();
                let armed=now-500;
                let started=now-1000;
                v.live_bell.as_mut().unwrap().armed_ms=armed;
                let fixture=|remote:&str,stamp:u64| {
                    let t=time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(stamp)*1_000_000).unwrap();
                    let stamp=format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",t.year(),u8::from(t.month()),t.day(),t.hour(),t.minute(),t.second(),t.millisecond());
                    conclave::dot::verified_message_for_desktop_fixture(&account,&serde_json::json!({
                        "id":remote,"room_id":account.remote_room,"account_user_id":"fixture-dot-member",
                        "created_at":stamp,"text":"synthetic body"
                    })).unwrap()
                };
                let generation=v.credentials.generation(id).unwrap();
                let observation=||conclave::observed_unread::Observation {
                    account:&account,generation,started_ms:started,now_ms:now,window_inactive:false,
                };
                for (remote,stamp) in [("old",armed-1),("same-ms",armed)] {
                    let mut next=v.data.clone();
                    next.append(id,fixture(remote,stamp)).unwrap();
                    v.commit_live_observation(next,true,observation(),cx).unwrap();
                    assert!(v.live_bell.is_some());
                }
                let mut deleted=v.data.clone();
                deleted.append(id,fixture("deleted",armed+1)).unwrap();
                deleted.merge_dot_page(id,conclave::dot::tombstone_page_for_desktop_fixture(&account,"deleted").unwrap()).unwrap();
                v.commit_live_observation(deleted,true,observation(),cx).unwrap();
                assert!(v.live_bell.is_some());
                let mut fresh=v.data.clone();
                fresh.append(id,fixture("new",armed+2)).unwrap();
                let moved=dir.path().join("moved");
                std::fs::rename(&live_dir,&moved).unwrap();
                std::fs::create_dir(&live_dir).unwrap();
                assert!(v.commit_live_observation(fresh.clone(),true,observation(),cx).is_err());
                assert!(v.live_bell.is_some());
                assert!(!v.data.messages(id).iter().any(|m|m.remote_id.as_deref()==Some("new")));
                std::fs::remove_dir(&live_dir).unwrap();
                std::fs::rename(&moved,&live_dir).unwrap();
                v.commit_live_observation(fresh,true,observation(),cx).unwrap();
                assert!(v.live_bell.is_none());
                let current=v.bell_action(id).unwrap();
                v.toggle_live_bell(&current,w,cx);
                assert!(v.live_bell.is_some());
                v.live_bell.as_mut().unwrap().armed_ms=armed;
                let known=v.data.clone();
                v.commit_live_observation(known,true,observation(),cx).unwrap();
                assert!(v.live_bell.is_some());
            });
            view.update(cx, |v, cx| {
                let old = v.bell_action(id).unwrap();
                flag.store(true, Ordering::Release);
                v.reconcile_live_bell();
                assert!(v.live_bell.is_none());
                v.dot_live = Some((account, Arc::new(AtomicBool::new(false))));
                v.toggle_live_bell(&old, w, cx);
                assert!(v.live_bell.is_none());
                v.dot_live = None;
                cx.notify();
            });
            assert!(view.read(cx).dot_watch.is_none());
            assert!(view.read(cx).data.messages(id).iter().any(|m|m.remote_id.as_deref()==Some("new")));
            assert_ne!(std::fs::read(&path).unwrap(), original);
        }).unwrap();
    }
    #[::core::prelude::v1::test]
    fn live_header_last_observed_activity_is_exact_and_bounded() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            std::thread::Builder::new()
                .name(format!("live-activity-fixture-{width}"))
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise_live_activity(width, height))
                .unwrap()
                .join()
                .unwrap();
        }
    }
    fn exercise_live_activity(width: f32, height: f32) {
        use gpui_kit::test::TestWindowExt;
        use std::{cell::RefCell, rc::Rc};
        let mut data = Snapshot::default();
        let mut account = Account::new(
            "Fixture Dot",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.remote_profile = Some("fixture-profile".into());
        account.remote_room = Some("fixture-room".into());
        let id = account.id;
        data.add_account(account.clone()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let live_dir = dir.path().join("live");
        std::fs::create_dir(&live_dir).unwrap();
        let path = live_dir.join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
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
                        size: size(px(width), px(height)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |window, cx| {
                    let view = cx.new(move |cx| View::new(store, data, window, cx));
                    *capture.borrow_mut() = Some(view.clone());
                    view
                },
            )
        });
        cx.run_until_parked();
        let handle = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = cell.borrow_mut().take().unwrap();
        cx.update_window(handle, |_, w, cx| {
            view.update(cx, |v, _| {
                v.credentials
                    .set(id, "fixture-not-a-real-token".into())
                    .unwrap();
            });
            w.render_frame(cx);
            w.click(SharedString::from(format!("account-{id}")), cx);
            w.render_frame(cx);

            assert!(w.try_find("dot-live-activity").is_none());
            let flag = Arc::new(AtomicBool::new(false));
            let pin = view.update(cx, |v, cx| {
                v.dot_pane = DotPane::Chat;
                v.workbench_page = WorkbenchPage::Chat;
                v.inspector = false;
                v.dot_live = Some((account.clone(), flag.clone()));
                v.dot_live_mode = DotLiveMode::Sse;
                cx.notify();
                v.live_bell_pin(id).unwrap()
            });
            w.render_frame(cx);
            assert!(w.try_find("dot-live-activity").is_none());
            let identity = w.find("conversation-identity-pill").bounds();
            let bell = w.find("dot-message-bell").bounds();
            let long = "Checking fixture source — σύνθεση ".repeat(8);
            assert!(long.len() <= 512);
            let expected = format!("Last observed: {}", long.trim());
            view.update(cx, |v, cx| {
                v.record_live_activity(&pin, true, Some(&long));
                v.status = "Unrelated local operation completed".into();
                cx.notify();
            });
            w.render_frame(cx);
            let row = w.find("dot-live-activity");
            assert!(row.visible());
            assert_eq!(row.label(), Some(expected.as_str()));
            assert_eq!(row.role(), Some(gpui_kit::Role::Status));
            assert!(row.bounds().origin.x + row.bounds().size.width <= identity.origin.x);
            assert_eq!(w.find("conversation-identity-pill").bounds(), identity);
            assert_eq!(w.find("dot-message-bell").bounds(), bell);
            assert_eq!(view.read(cx).status, "Unrelated local operation completed");
            // Unknown room state is intentionally not admitted by the parser;
            // absence of an event, unrelated status, or Bell is not idle.
            view.update(cx, |v, cx| {
                v.clear_live_bell();
                v.status = "Another unrelated local operation".into();
                v.inspector = true;
                cx.notify();
            });
            w.render_frame(cx);
            let identity = w.find("conversation-identity-pill").bounds();
            let row = w.find("dot-live-activity");
            assert!(row.bounds().origin.x + row.bounds().size.width <= identity.origin.x);
            assert_eq!(row.label(), Some(expected.as_str()));
            view.update(cx, |v, cx| {
                v.record_live_activity(&pin, false, Some("Done"));
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find("dot-live-activity").is_none());
            view.update(cx, |v, cx| {
                v.inspector = false;
                v.record_live_activity(&pin, true, Some("\u{202e}not a safe label"));
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(
                w.find("dot-live-activity").label(),
                Some("Last observed: Busy")
            );
            view.update(cx, |v, cx| {
                v.record_live_activity(&pin, true, None);
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(
                w.find("dot-live-activity").label(),
                Some("Last observed: Busy")
            );
            // Stop and old observer cannot repaint a new lease.
            view.update(cx, |v, cx| {
                flag.store(true, Ordering::Release);
                v.record_live_activity(&pin, true, Some("Late stopped source"));
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find("dot-live-activity").is_none());
            let new = view.update(cx, |v, cx| {
                v.dot_live = Some((account.clone(), Arc::new(AtomicBool::new(false))));
                let new = v.live_bell_pin(id).unwrap();
                v.record_live_activity(&new, true, Some("Synthetic current lease"));
                v.record_live_activity(&pin, false, None);
                v.record_live_activity(&pin, true, Some("Stale old lease"));
                cx.notify();
                new
            });
            w.render_frame(cx);
            assert_eq!(
                w.find("dot-live-activity").label(),
                Some("Last observed: Synthetic current lease")
            );
            let new = view.update(cx, |v, cx| {
                v.dot_live_mode = DotLiveMode::Celsius;
                v.reconcile_live_activity();
                assert!(v.live_activity.is_none());
                v.record_live_activity(&new, true, Some("Wrong mode"));
                assert!(v.live_activity.is_none());
                v.dot_live_mode = DotLiveMode::Sse;
                v.invalidate_profile_switch_route();
                v.record_live_activity(&new, true, Some("Old route revision"));
                assert!(v.live_activity.is_none());
                let scoped = v.live_bell_pin(id).unwrap();
                v.record_live_activity(&scoped, true, Some("Current route revision"));
                v.app_settings_scope_generation = Id::new_v4();
                v.reconcile_live_activity();
                assert!(v.live_activity.is_none());
                v.record_live_activity(&scoped, true, Some("Old settings revision"));
                assert!(v.live_activity.is_none());
                let new = v.live_bell_pin(id).unwrap();
                v.record_live_activity(&new, true, Some("Current settings"));
                cx.notify();
                new
            });
            w.render_frame(cx);
            assert_eq!(
                w.find("dot-live-activity").label(),
                Some("Last observed: Current settings")
            );
            // Same account and observer pointer cannot bypass changed
            // credential generation or active lifecycle revision.
            let new = view.update(cx, |v, cx| {
                v.credentials
                    .set(id, "second-fixture-not-a-real-token".into())
                    .unwrap();
                v.reconcile_live_activity();
                v.record_live_activity(&new, true, Some("Old credential"));
                assert!(v.live_activity.is_none());
                let new = v.live_bell_pin(id).unwrap();
                v.record_live_activity(&new, true, Some("Current credential"));
                let mut snapshot = serde_json::to_value(&v.data).unwrap();
                snapshot["account_lifecycle"] =
                    serde_json::json!([{"account":id,"revision":Id::new_v4(),"state":"active"}]);
                v.data = serde_json::from_value(snapshot).unwrap();
                v.data.validate().unwrap();
                v.reconcile_live_activity();
                v.record_live_activity(&new, true, Some("Old lifecycle"));
                assert!(v.live_activity.is_none());
                let new = v.live_bell_pin(id).unwrap();
                v.record_live_activity(&new, true, Some("Current lifecycle"));
                cx.notify();
                new
            });
            w.render_frame(cx);
            assert_eq!(
                w.find("dot-live-activity").label(),
                Some("Last observed: Current lifecycle")
            );
            view.update(cx, |v, cx| {
                v.invalidate_profile_switch_route();
                v.selection = Selection::Workspace;
                v.reconcile_live_activity();
                assert!(v.live_activity.is_none());
                v.selection = Selection::Account(id);
                v.record_live_activity(&new, true, Some("Old selection route"));
                v.dot_live = None;
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find("dot-live-activity").is_none());
            assert_eq!(std::fs::read(&path).unwrap(), original);
            assert!(view.read(cx).dot_watch.is_none());
        })
        .unwrap();
    }
    #[::core::prelude::v1::test]
    fn one_shot_notice_backend_dedupes_global_and_bypasses_cooldown() {
        let mut cx = gpui::TestAppContext::single();
        let mut gate = conclave::local_settings::LiveNoticeGate::default();
        cx.update(|app| {
            app.set_app_identity(APP_ID, "Conclave");
            assert!(app.active_window().is_none());
            emit_live_notice(&mut gate, true, false, app);
            emit_live_notice(&mut gate, true, true, app);
            emit_live_notice(&mut gate, true, false, app);
        });
        cx.add_empty_window().update(|window, app| {
            window.activate_window();
            assert!(app.active_window().is_some());
            emit_live_notice(&mut gate, false, true, app);
        });
        assert_eq!(
            cx.shown_system_notifications(),
            vec![desktop_notice(false), desktop_notice(false)]
        );
    }
    #[::core::prelude::v1::test]
    fn native_notification_test_group_only_and_painted_preference_fences() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            std::thread::Builder::new()
                .stack_size(64 * 1024 * 1024)
                .spawn(move || {
                    let mut cx = gpui_kit::TestAppContext::build(
                        gpui_kit::TestDispatcher::new(0),
                        Some("notification-settings-test"),
                    );
                    exercise_notification_settings(&mut cx, width, height);
                    cx.quit();
                    cx.run_until_parked();
                })
                .unwrap()
                .join()
                .unwrap();
        }
    }

    fn exercise_notification_settings(cx: &mut gpui_kit::TestAppContext, width: f32, height: f32) {
        use gpui_kit::test::TestWindowExt;
        use std::{cell::RefCell, rc::Rc};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let data = Snapshot::default();
        store.save(&data).unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
        cx.update(gpui_kit::init);
        cx.update(|app| app.set_app_identity(APP_ID, "Conclave"));
        let opening = cx.update(move |app| {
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
                app,
                move |w, cx| {
                    let view = cx.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(view.clone());
                    view
                },
            )
        });
        cx.run_until_parked();
        let handle = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        let settings = |w: &mut Window, app: &mut App| {
            w.render_frame(app);
            w.click("app-settings-open", app);
            crate::app_settings::click_settings_page(w, "General & Security", app);
            let state = view.read(app).app_settings_state.clone();
            state.update(app, |state, cx| state.set_query("notifications", w, cx));
            w.render_frame(app);
        };
        cx.update_window(handle, |_, w, app| {
            settings(w, app);
            assert_eq!(w.find("settings-notification-test").disabled(), Some(true));
            assert!(view.read(app).notification_test_pin(app).is_none());
            w.within("settings-group-notifications").click("check", app);
            w.render_frame(app);
            assert!(view.read(app).data.local_settings.dot_group_notifications);
            assert!(!view.read(app).data.local_settings.dot_live_notifications);
            assert_ne!(w.find("settings-notification-test").disabled(), Some(true));
            let before = std::fs::read(&path).unwrap();
            w.click("settings-notification-test", app);
            assert_eq!(std::fs::read(&path).unwrap(), before);
            assert!(view.read(app).status.contains("desktop controls delivery"));
        })
        .unwrap();
        assert_eq!(cx.shown_system_notifications(), vec![desktop_notice(true)]);
        cx.update_window(handle, |_, w, app| {
            let old_test = view.read(app).notification_test_pin(app).unwrap();
            let old_scope = view.read(app).app_settings_scope_pin(app);
            let direct_nonce = view.read(app).live_notice_toggle_nonce;
            // A real Direct on/off ABA invalidates both old painted actions;
            // the current group-only setting remains independently enabled.
            w.within("settings-dot-notifications").click("check", app);
            w.render_frame(app);
            assert!(view.read(app).data.local_settings.dot_live_notifications);
            w.within("settings-dot-notifications").click("check", app);
            w.render_frame(app);
            assert!(!view.read(app).data.local_settings.dot_live_notifications);
            let before = std::fs::read(&path).unwrap();
            view.update(app, |v, cx| {
                assert_ne!(v.live_notice_toggle_nonce, direct_nonce);
                v.set_dot_live_notifications(true, &old_scope, false, direct_nonce, cx);
                v.test_dot_notification(&old_test, w, cx);
                assert!(!v.data.local_settings.dot_live_notifications);
                assert!(v.data.local_settings.dot_group_notifications);
            });
            assert_eq!(std::fs::read(&path).unwrap(), before);
            let exact = view.read(app).notification_test_pin(app).unwrap();
            let cover = w.open_dialog(app, |d, _, _| d.title("fixture cover"));
            view.update(app, |v, cx| v.test_dot_notification(&exact, w, cx));
            w.close_dialog_by_id(cover, app);
            w.render_frame(app);
            w.click("app-settings-back", app);
            settings(w, app);
            view.update(app, |v, cx| v.test_dot_notification(&exact, w, cx));
            assert_eq!(std::fs::read(&path).unwrap(), before);
        })
        .unwrap();
        assert_eq!(cx.shown_system_notifications(), vec![desktop_notice(true)]);
        cx.update_window(handle, |_, w, app| {
            // Group off, Direct on: still supports the original test.
            w.within("settings-group-notifications").click("check", app);
            w.render_frame(app);
            assert_eq!(w.find("settings-notification-test").disabled(), Some(true));
            w.within("settings-dot-notifications").click("check", app);
            w.render_frame(app);
            assert!(!view.read(app).data.local_settings.dot_group_notifications);
            assert!(view.read(app).data.local_settings.dot_live_notifications);
            assert_ne!(w.find("settings-notification-test").disabled(), Some(true));
            let before = std::fs::read(&path).unwrap();
            w.click("settings-notification-test", app);
            assert_eq!(std::fs::read(&path).unwrap(), before);
            w.within("settings-dot-notifications").click("check", app);
            w.render_frame(app);
            assert_eq!(w.find("settings-notification-test").disabled(), Some(true));
            let v = view.read(app);
            assert!(v.data.accounts.is_empty());
            assert!(v.credentials.is_empty() && v.busy.is_empty());
            assert!(v.dot_watch.is_none() && v.dot_live.is_none() && v.group_watch.is_none());
            let raw: Snapshot = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            assert!(!raw.local_settings.dot_live_notifications);
            assert!(!raw.local_settings.dot_group_notifications);
        })
        .unwrap();
        assert_eq!(
            cx.shown_system_notifications(),
            vec![desktop_notice(true), desktop_notice(true)]
        );
    }

    #[::core::prelude::v1::test]
    fn desktop_notice_backend_receives_generic_only() {
        let cx = gpui::TestAppContext::single();
        cx.update(|app| {
            app.set_app_identity(APP_ID, "Conclave");
            app.show_system_notification(desktop_notice(false));
            app.show_system_notification(desktop_notice(true));
        });
        let notices = cx.shown_system_notifications();
        assert_eq!(notices.len(), 2);
        assert_eq!(notices[0], desktop_notice(false));
        assert_eq!(notices[1], desktop_notice(true));
        assert!(notices.iter().all(|n| n.actions.is_empty()));
    }
}
