//! Optional generic local desktop notifications. No secrets, routing actions
//! or provider work is started by either the preference or test button.
use super::*;
use conclave::local_settings::fresh_live_dot_reply;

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
impl View {
    pub(super) fn set_dot_live_notifications(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.vault_busy
            || !self.app_settings_open
            || self.app_settings_page(cx) != AppSettingsPage::General
            || self.data.local_settings.dot_live_notifications == enabled
        {
            return;
        }
        let mut next = self.data.local_settings;
        next.dot_live_notifications = enabled;
        self.status = match self.store.save_local_settings(&mut self.data, next) {
            Ok(()) => format!(
                "Local live Dot notifications {}.",
                if enabled { "enabled" } else { "disabled" }
            ),
            Err(error) => format!("Notification preference unchanged: {error}"),
        };
        cx.notify();
    }
    pub(super) fn test_dot_live_notification(&mut self, cx: &mut Context<Self>) {
        if self.vault_busy
            || !self.app_settings_open
            || self.app_settings_page(cx) != AppSettingsPage::General
            || !self.data.local_settings.dot_live_notifications
        {
            return;
        }
        cx.show_system_notification(desktop_notice(true));
        self.status = "Test desktop notification requested; the desktop controls delivery.".into();
        cx.notify();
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
    pub(super) fn request_live_dot_notice(&mut self, cx: &App) {
        if self.data.local_settings.dot_live_notifications
            && cx.active_window().is_none()
            && self.live_notice_gate.claim(std::time::Instant::now())
        {
            cx.show_system_notification(desktop_notice(false));
        }
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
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
