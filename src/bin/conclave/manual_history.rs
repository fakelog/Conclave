//! A manually painted history action may read only the exact direct Dot route
//! that rendered it. Observer callbacks keep their independent lease scope.
use super::*;
use gpui_kit::component::WindowExt as _;

#[derive(Clone, PartialEq, Eq)]
pub(super) enum ManualHistoryAction {
    Header,
    Verified,
    After(String),
    Older(older_history::OlderHistoryIntent),
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct ManualHistoryPin {
    account: Account,
    credential_generation: Id,
    navigation: Id,
    settings: Id,
    pane: DotPane,
    action: ManualHistoryAction,
}
/// Exact explicit Direct history view/session at worker admission. The
/// actual transport authorization remains the original pin and its lease.
pub(super) struct HistoryChallengePin {
    view: dot_challenge_hold::ManagementReadViewPin,
    generation: Id,
}
impl HistoryChallengePin {
    pub(super) fn capture(view: &View) -> Self {
        Self {
            view: dot_challenge_hold::ManagementReadViewPin::capture(view),
            generation: view.older_history_generation,
        }
    }
    fn current(&self, view: &View, account: Id) -> bool {
        self.generation == view.older_history_generation
            && self.view.visible(view, account)
            && view.dot_pane == DotPane::Chat
            && view.details_visible()
            && view.workbench_page == WorkbenchPage::Chat
            && view.workbench_section_closed.is_none()
            && !view.group_management
    }
}

impl View {
    /// A typed challenge is consumed before ordinary completion can merge
    /// anything. An older-page request retains its terminal pending marker;
    /// an explicit future refresh is still required to begin a new session.
    pub(super) fn finish_explicit_history_challenge<T>(
        &mut self,
        pin: &conclave::active_route::WorkerRoutePin,
        scope: &HistoryChallengePin,
        older_request: Option<Id>,
        result: &conclave::Result<T>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Err(error @ Error::DotChallenge) = result else {
            return false;
        };
        let id = pin.account().id;
        let lease = self.busy.get(&id).cloned();
        if !pin.owns_lease(lease.as_ref()) {
            return true;
        }
        let operation_current = match older_request {
            Some(request) => {
                self.inspector
                    && self
                        .older_history_progress
                        .as_ref()
                        .is_some_and(|progress| {
                            progress.pending_id() == Some(request)
                                && progress.matches(&self.data, &self.credentials, id)
                                && !progress.can_continue()
                        })
            }
            None => self.older_history_progress.is_none(),
        };
        if scope.current(self, id)
            && operation_current
            && self.record_dot_challenge(pin, lease.as_ref(), error)
        {
            self.status = if self.dot_challenge_holds.schedule_pause_pending(id) {
                "Dot challenge reported. History unchanged; schedule pause not saved. Automatic scheduled work stays blocked this session. Explicitly pause all enabled schedules for this account before closing or restarting Conclave. Complete verification on the official ChatGPT site if requested. No retry.".into()
            } else {
                "Dot challenge reported. History unchanged; automatic observation and schedules paused. Complete verification on the official ChatGPT site if requested. No retry.".into()
            };
        }
        let _ = pin.retire_callback(&self.data, &self.credentials, &mut self.busy);
        cx.notify();
        true
    }

    fn manual_history_pin(&self, id: Id, action: ManualHistoryAction) -> Option<ManualHistoryPin> {
        if self.selection != Selection::Account(id)
            || self.group_management
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || self.workbench_tool.is_some()
            || self.command_palette.is_some()
            || self.saved_document.is_some()
            || self.dot_pane == DotPane::Native
            || self.proxy_locked(id)
        {
            return None;
        }
        let account = self
            .data
            .active_account(id, conclave::active_route::RouteUse::Direct)
            .ok()?
            .account()
            .clone();
        if account.provider != Provider::Dot
            || account.remote_profile.is_none()
            || account.remote_room.is_none()
        {
            return None;
        }
        match &action {
            ManualHistoryAction::Header => {}
            ManualHistoryAction::Verified
                if !self.verified_dot_read_allowed(id)
                    || self.workbench_section_closed.is_some()
                    || self.workbench_page != WorkbenchPage::Chat =>
            {
                return None;
            }
            ManualHistoryAction::After(cursor)
                if self.dot_pane != DotPane::Chat
                    || !self.details_visible()
                    || self.workbench_section_closed.is_some()
                    || self.workbench_page != WorkbenchPage::Chat
                    || conclave::dot_history_cursor::latest_direct_after_anchor(&self.data, id)
                        .as_ref()
                        != Some(cursor) =>
            {
                return None;
            }
            ManualHistoryAction::Older(intent)
                if self.older_history_intent(id).as_ref() != Some(intent) =>
            {
                return None;
            }
            _ => {}
        }
        Some(ManualHistoryPin {
            account,
            credential_generation: self.credentials.generation(id)?,
            navigation: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
            pane: self.dot_pane,
            action,
        })
    }
    fn manual_history_current(&self, pin: &ManualHistoryPin, w: &mut Window, cx: &mut App) -> bool {
        !w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
            && self
                .manual_history_pin(pin.account.id, pin.action.clone())
                .as_ref()
                == Some(pin)
    }
    fn open_manual_history(
        &mut self,
        pin: &ManualHistoryPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.manual_history_current(pin, w, cx) {
            return;
        }
        let id = pin.account.id;
        match &pin.action {
            ManualHistoryAction::Header => self.refresh_history(id, cx),
            ManualHistoryAction::Verified => self.read_verified_dot_history(id, cx),
            ManualHistoryAction::After(cursor) => {
                self.refresh_dot_page(id, Some(cursor.clone()), false, cx)
            }
            ManualHistoryAction::Older(intent) => self.read_older_dot_history(id, intent, cx),
        }
    }
    pub(super) fn manual_history_button(
        &self,
        id: Id,
        action: ManualHistoryAction,
        button: Button,
        cx: &mut Context<Self>,
    ) -> Button {
        let painted = self.manual_history_pin(id, action);
        button
            .disabled(painted.is_none())
            .on_click(cx.listener(move |this, _, w, cx| {
                if let Some(pin) = painted.as_ref() {
                    this.open_manual_history(pin, w, cx)
                }
            }))
    }
}

#[cfg(all(test, target_os = "linux", feature = "desktop-smoke"))]
mod tests {
    use super::*;
    use gpui_kit::{
        AppContext as _, Bounds, WindowBounds, WindowOptions, size, test::TestWindowExt,
    };
    use std::{cell::RefCell, rc::Rc};
    #[::core::prelude::v1::test]
    fn native_manual_dot_history_exact_painted_route_no_stale_request() {
        std::thread::Builder::new()
            .name("manual-history-pin".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise)
            .unwrap()
            .join()
            .unwrap();
    }
    fn exercise() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut data = Snapshot::default();
        let mut ids = Vec::new();
        for suffix in ["one", "two"] {
            let mut a =
                Account::new(suffix, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("fixture-profile-{suffix}"));
            a.remote_room = Some(format!("fixture-room-{suffix}"));
            ids.push(a.id);
            data.add_account(a).unwrap();
        }
        let [id, other] = [ids[0], ids[1]];
        let row = conclave::dot::verified_message_for_desktop_fixture(data.account(id).unwrap(), &serde_json::json!({
            "id":"fixture-history-one", "room_id":"fixture-room-one", "account_user_id":"fixture-dot-member", "content":{"text":"Local history fixture"}, "created_at":"2026-01-02T00:00:10Z"
        })).unwrap();
        data.append(id, row).unwrap();
        store.save(&data).unwrap();
        let path = store.path().to_owned();
        let baseline = std::fs::read(&path).unwrap();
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
                        size: size(px(1440.), px(900.)),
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
        let window = app.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.navigate(Selection::Account(id), w, cx);
                v.credentials.set(id, "local-only-fake-one".into()).unwrap();
                v.dot_pane = DotPane::Chat;
                v.inspector = true;
                cx.notify();
            });
            w.render_frame(cx);
            assert_ne!(w.find("refresh-room").disabled(), Some(true));
            view.update(cx, |v, cx| {
                let header = v
                    .manual_history_pin(id, ManualHistoryAction::Header)
                    .unwrap();
                let verified = v
                    .manual_history_pin(id, ManualHistoryAction::Verified)
                    .unwrap();
                let after = v
                    .manual_history_pin(
                        id,
                        ManualHistoryAction::After("fixture-history-one".into()),
                    )
                    .unwrap();
                assert!(v.manual_history_current(&header, w, cx));
                assert!(v.manual_history_current(&verified, w, cx));
                assert!(v.manual_history_current(&after, w, cx));
                let older_pin = |v: &View| v.manual_history_pin(id, ManualHistoryAction::Older(v.older_history_intent(id).unwrap())).unwrap();
                let older = older_pin(v);
                assert!(v.manual_history_current(&older,w,cx));
                v.reset_older_history();
                assert!(!v.manual_history_current(&older,w,cx));
                v.open_manual_history(&older,w,cx);
                // Same verified anchor and route, but a different observed previous
                // cursor must never be consumed by a painted older action.
                let initial = older_pin(v);
                let (scope, _) = conclave::dot_history_older::OlderHistoryScope::capture(&v.data,&v.credentials,id).unwrap();
                let page = conclave::dot::verified_older_page_for_desktop_fixture(scope,&serde_json::json!({"items":[],"prev_cursor":"fixture-prev-one","has_more":true})).unwrap();
                let (report,progress)=page.merge_direct_with_progress(&mut v.data,&v.credentials).unwrap();
                assert!(!report.oldest_anchor_advanced && progress.can_continue());
                v.older_history_progress=Some(progress);
                assert!(!v.manual_history_current(&initial,w,cx));
                v.open_manual_history(&initial,w,cx);
                let prev=older_pin(v);
                assert!(v.manual_history_current(&prev,w,cx));
                let (scope,_)=v.older_history_progress.take().unwrap().claim(&v.data,&v.credentials).unwrap();
                let page=conclave::dot::verified_older_page_for_desktop_fixture(scope,&serde_json::json!({"items":[],"prev_cursor":"fixture-prev-two","has_more":true})).unwrap();
                let (report,progress)=page.merge_direct_with_progress(&mut v.data,&v.credentials).unwrap();
                assert!(!report.oldest_anchor_advanced && progress.can_continue());
                v.older_history_progress=Some(progress);
                assert!(!v.manual_history_current(&prev,w,cx));
                v.open_manual_history(&prev,w,cx);
                let older=older_pin(v);
                let row=&mut v.data.conversations.get_mut(&id).unwrap().messages[0];
                row.text.push_str(" edit");
                assert!(!v.manual_history_current(&older,w,cx));
                v.open_manual_history(&older,w,cx);
                let older=older_pin(v);
                // Never invoke a current authenticated action in the fixture.
                v.credentials.set(id, "local-only-fake-two".into()).unwrap();
                for old in [&header, &verified, &after, &older] {
                    assert!(!v.manual_history_current(old, w, cx));
                    v.open_manual_history(old, w, cx);
                }
                let header = v
                    .manual_history_pin(id, ManualHistoryAction::Header)
                    .unwrap();
                v.data.account_mut(id).unwrap().remote_profile =
                    Some("fixture-changed-profile".into());
                assert!(!v.manual_history_current(&header, w, cx));
                v.open_manual_history(&header, w, cx);
                let header = v
                    .manual_history_pin(id, ManualHistoryAction::Header)
                    .unwrap();
                v.navigate(Selection::Account(other), w, cx);
                assert!(!v.manual_history_current(&header, w, cx));
                v.open_manual_history(&header, w, cx);
                v.navigate(Selection::Account(id), w, cx);
                v.dot_pane = DotPane::Chat;
                assert!(!v.manual_history_current(&header, w, cx));
                v.open_manual_history(&header, w, cx);
                let after = v
                    .manual_history_pin(
                        id,
                        ManualHistoryAction::After("fixture-history-one".into()),
                    )
                    .unwrap();
                let mut row = Message::new(
                    Role::Assistant,
                    "New local anchor".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap();
                row.remote_id = Some("fixture-history-two".into());
                v.data.append(id, row).unwrap();
                assert!(!v.manual_history_current(&after, w, cx));
                v.open_manual_history(&after, w, cx);
                assert!(v.busy.is_empty() && v.dot_watch.is_none() && v.dot_live.is_none());
            });
        })
        .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
    }
}
