//! Local, non-secret application preferences. No provider or network access.
use crate::{Result, Snapshot, Store};
use serde::{Deserialize, Serialize};

/// Preserve the old application default: light until the user selects another
/// preference. System is a preference, not a persisted effective color mode.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppearancePreference {
    #[default]
    Light,
    Dark,
    System,
}
impl AppearancePreference {
    pub const ALL: [Self; 3] = [Self::Light, Self::Dark, Self::System];
    pub const fn label(self) -> &'static str {
        match self {
            Self::Light => "Light",
            Self::Dark => "Dark",
            Self::System => "System",
        }
    }
    pub const fn is_dark(self, system_dark: bool) -> bool {
        match self {
            Self::Light => false,
            Self::Dark => true,
            Self::System => system_dark,
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LocalSettings {
    pub appearance: AppearancePreference,
    /// Opt in to generic local desktop notices for fresh live Dot observations.
    #[serde(skip_serializing_if = "is_false")]
    pub dot_live_notifications: bool,
    /// Opt in to generic notices for new public messages on existing group observations.
    #[serde(skip_serializing_if = "is_false")]
    pub dot_group_notifications: bool,
}
fn is_false(value: &bool) -> bool {
    !*value
}

impl LocalSettings {
    /// Older snapshots lacking this field retain their original light UI.
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }
}

/// Only a distinct, newly persisted assistant remote record from the exact
/// live direct account qualifies. Unknown timestamps, historical replay,
/// future records, user echoes, changes, tombstones and group routes do not.
/// Caller must run this only for an existing explicit live subscription.
pub fn fresh_live_dot_reply(
    before: &Snapshot,
    after: &Snapshot,
    id: crate::Id,
    started_ms: u64,
    now_ms: u64,
) -> bool {
    before.local_settings.dot_live_notifications
        && fresh_observed_dot_message(before, after, id, started_ms, now_ms)
}

/// Independent evidence for an explicitly armed, session-local notice.
/// The caller still must hold the exact live callback lease and commit successfully.
pub fn fresh_observed_dot_message(
    before: &Snapshot,
    after: &Snapshot,
    id: crate::Id,
    started_ms: u64,
    now_ms: u64,
) -> bool {
    !crate::observed_unread::fresh_live_dot_message_ids(before, after, id, started_ms, now_ms)
        .is_empty()
}

/// Rate limit one generic notification per five monotonic seconds; a burst
/// is coalesced without queuing or replay. Never routes a provider call.
#[derive(Default)]
pub struct LiveNoticeGate(Option<std::time::Instant>);
impl LiveNoticeGate {
    /// Explicit one-shot notices bypass the global cooldown but restart it.
    pub fn record_explicit(&mut self, now: std::time::Instant) {
        self.0 = Some(now);
    }
    pub fn claim(&mut self, now: std::time::Instant) -> bool {
        if self.0.is_some_and(|previous| {
            now.saturating_duration_since(previous) < std::time::Duration::from_secs(5)
        }) {
            return false;
        }
        self.0 = Some(now);
        true
    }
}

impl Store {
    /// Persist the preference atomically through the locked workspace store
    /// before updating the live view. A failed save leaves in-memory data and
    /// appearance unchanged.
    pub fn save_local_settings(&self, state: &mut Snapshot, settings: LocalSettings) -> Result<()> {
        let mut next = state.clone();
        next.local_settings = settings;
        self.save(&next)?;
        *state = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Account, Delivery, Error, Message, Provider, Role};
    use serde_json::json;

    #[test]
    fn legacy_snapshot_default_omitted_and_strict_settings_values() {
        let mut raw = serde_json::to_value(Snapshot::default()).unwrap();
        assert!(raw.get("local_settings").is_none());
        let restored: Snapshot = serde_json::from_value(raw.clone()).unwrap();
        restored.validate().unwrap();
        assert_eq!(
            restored.local_settings.appearance,
            AppearancePreference::Light
        );
        raw["local_settings"] = json!({"appearance":"system"});
        let restored: Snapshot = serde_json::from_value(raw.clone()).unwrap();
        assert_eq!(
            restored.local_settings.appearance,
            AppearancePreference::System
        );
        raw["local_settings"] = json!({"appearance":"invented"});
        assert!(serde_json::from_value::<Snapshot>(raw.clone()).is_err());
        raw["local_settings"] = json!({"appearance":"dark","unknown":true});
        assert!(serde_json::from_value::<Snapshot>(raw).is_err());
    }

    #[test]
    fn saved_appearance_reopens_without_mutating_other_records() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut state = store.load().unwrap();
        let account = Account::new(
            "local fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let id = account.id;
        state.add_account(account).unwrap();
        state
            .append(
                id,
                Message::new(
                    Role::User,
                    "local transcript".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        store.save(&state).unwrap();
        let baseline = serde_json::to_value(&state).unwrap();
        for appearance in [
            AppearancePreference::Dark,
            AppearancePreference::System,
            AppearancePreference::Light,
        ] {
            store
                .save_local_settings(
                    &mut state,
                    LocalSettings {
                        appearance,
                        ..LocalSettings::default()
                    },
                )
                .unwrap();
            let saved = store.load().unwrap();
            assert_eq!(saved.local_settings.appearance, appearance);
            let mut value = serde_json::to_value(&saved).unwrap();
            value.as_object_mut().unwrap().remove("local_settings");
            assert_eq!(value, baseline);
        }
        store
            .save_local_settings(
                &mut state,
                LocalSettings {
                    appearance: AppearancePreference::Dark,
                    ..LocalSettings::default()
                },
            )
            .unwrap();
        drop(store);
        let reopened = Store::new(path).lock().unwrap().load().unwrap();
        assert_eq!(
            reopened.local_settings.appearance,
            AppearancePreference::Dark
        );
        assert_eq!(reopened.messages(id)[0].text, "local transcript");
    }
    #[test]
    fn failed_unlocked_save_leaves_memory_and_disk_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone());
        let mut state = Snapshot::default();
        assert!(matches!(
            store.save_local_settings(
                &mut state,
                LocalSettings {
                    appearance: AppearancePreference::Dark,
                    ..LocalSettings::default()
                }
            ),
            Err(Error::WorkspaceLocked)
        ));
        assert_eq!(state.local_settings, LocalSettings::default());
        assert!(!path.exists());
    }
    #[test]
    fn live_notification_preferences_are_strict_opt_in_and_keep_appearance() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut state = Snapshot::default();
        assert!(!state.local_settings.dot_live_notifications);
        let mut preferences = state.local_settings;
        preferences.appearance = AppearancePreference::Dark;
        store.save_local_settings(&mut state, preferences).unwrap();
        assert!(
            serde_json::to_value(&state).unwrap()["local_settings"]
                .get("dot_live_notifications")
                .is_none()
        );
        preferences.dot_live_notifications = true;
        store.save_local_settings(&mut state, preferences).unwrap();
        assert_eq!(store.load().unwrap().local_settings, preferences);
        assert!(
            serde_json::from_value::<LocalSettings>(json!({"dot_live_notifications":"yes"}))
                .is_err()
        );
        preferences.dot_live_notifications = false;
        store.save_local_settings(&mut state, preferences).unwrap();
        assert_eq!(store.load().unwrap().local_settings, preferences);
    }
    #[test]
    fn group_notification_setting_is_independent_default_off_and_atomic() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut state = store.load().unwrap();
        assert!(!state.local_settings.dot_group_notifications);
        let mut settings = state.local_settings;
        settings.dot_live_notifications = true;
        store.save_local_settings(&mut state, settings).unwrap();
        let old = serde_json::to_value(&state).unwrap();
        assert!(
            old["local_settings"]
                .get("dot_group_notifications")
                .is_none()
        );
        assert!(
            !serde_json::from_value::<Snapshot>(old.clone())
                .unwrap()
                .local_settings
                .dot_group_notifications
        );
        settings.dot_group_notifications = true;
        store.save_local_settings(&mut state, settings).unwrap();
        assert_eq!(store.load().unwrap().local_settings, settings);
        let mut enabled = serde_json::to_value(&state).unwrap();
        assert_eq!(enabled["local_settings"]["dot_group_notifications"], true);
        enabled["local_settings"]
            .as_object_mut()
            .unwrap()
            .remove("dot_group_notifications");
        assert_eq!(old, enabled);
        assert!(
            serde_json::from_value::<LocalSettings>(json!({"dot_group_notifications":"yes"}))
                .is_err()
        );
        settings.dot_group_notifications = false;
        assert!(
            Store::new(path.clone())
                .save_local_settings(&mut state, settings)
                .is_err()
        );
        assert!(state.local_settings.dot_group_notifications);
        assert!(store.load().unwrap().local_settings.dot_group_notifications);
        store.save_local_settings(&mut state, settings).unwrap();
        assert_eq!(serde_json::to_value(&state).unwrap(), old);
        assert!(state.local_settings.dot_live_notifications);
    }
    #[test]
    fn new_live_dot_reply_is_exact_fresh_and_never_ack_or_history() {
        use crate::RoomMode;
        let mut before = Snapshot::default();
        let mut account = Account::new(
            "private fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.remote_profile = Some("fixture-profile".into());
        account.remote_room = Some("fixture-room".into());
        let id = account.id;
        before.add_account(account).unwrap();
        let row = |role, delivery, remote: Option<&str>, stamp| {
            let mut m = Message::new(role, "private fixture text".into(), None, delivery).unwrap();
            m.remote_id = remote.map(str::to_owned);
            m.created_at_ms = stamp;
            if delivery == Delivery::Accepted
                && matches!(role, Role::Assistant | Role::User)
                && stamp != 0
                && remote.is_some_and(crate::dot::valid_id)
            {
                crate::dot_observation::record_verified_created_at(
                    &mut m,
                    "fixture-room",
                    stamp * 1_000_000,
                )
                .unwrap();
            }
            m
        };
        let mut after = before.clone();
        after
            .append(
                id,
                row(Role::Assistant, Delivery::Accepted, Some("fresh"), 100_005),
            )
            .unwrap();
        assert!(!fresh_live_dot_reply(&before, &after, id, 100_000, 100_010));
        assert!(fresh_observed_dot_message(
            &before, &after, id, 100_005, 100_010
        ));
        assert!(!fresh_observed_dot_message(
            &before, &after, id, 100_006, 100_010
        ));
        before.local_settings.dot_live_notifications = true;
        assert!(fresh_live_dot_reply(&before, &after, id, 100_000, 100_010));
        for (role, delivery, remote, stamp) in [
            (Role::User, Delivery::Accepted, Some("echo"), 100_005),
            (Role::Assistant, Delivery::Unknown, Some("unknown"), 100_005),
            (Role::Assistant, Delivery::Accepted, None, 100_005),
            (Role::Assistant, Delivery::Accepted, Some("old"), 99_999),
            (Role::Assistant, Delivery::Accepted, Some("future"), 100_011),
            (Role::Assistant, Delivery::Accepted, Some("unknown time"), 0),
        ] {
            let mut sample = before.clone();
            sample
                .append(id, row(role, delivery, remote, stamp))
                .unwrap();
            assert!(!fresh_live_dot_reply(
                &before, &sample, id, 100_000, 100_010
            ));
        }
        assert!(!fresh_live_dot_reply(&before, &after, id, 100_000, 160_006));
        let mut seen = before.clone();
        seen.append(
            id,
            row(Role::Assistant, Delivery::Accepted, Some("fresh"), 100_002),
        )
        .unwrap();
        assert!(!fresh_live_dot_reply(&seen, &after, id, 100_000, 100_010));
        let mut group = before.clone();
        group
            .create_owned_room("fixture group", vec![id], RoomMode::Manual)
            .unwrap();
        assert!(!fresh_live_dot_reply(&group, &after, id, 100_000, 100_010));
    }
    #[test]
    fn notification_bursts_do_not_queue_or_replay() {
        let mut gate = LiveNoticeGate::default();
        let at = std::time::Instant::now();
        assert!(gate.claim(at));
        assert!(!gate.claim(at + std::time::Duration::from_secs(4)));
        assert!(gate.claim(at + std::time::Duration::from_secs(5)));
        assert!(!gate.claim(at));
        gate.record_explicit(at + std::time::Duration::from_secs(6));
        assert!(!gate.claim(at + std::time::Duration::from_secs(10)));
        assert!(gate.claim(at + std::time::Duration::from_secs(11)));
    }

    #[test]
    fn explicit_modes_ignore_system_and_system_follows_effective_appearance() {
        for system_dark in [false, true] {
            assert!(!AppearancePreference::Light.is_dark(system_dark));
            assert!(AppearancePreference::Dark.is_dark(system_dark));
            assert_eq!(
                AppearancePreference::System.is_dark(system_dark),
                system_dark
            );
        }
    }
}
