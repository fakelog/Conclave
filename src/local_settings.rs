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
}
impl LocalSettings {
    /// Older snapshots lacking this field retain their original light UI.
    pub fn is_default(&self) -> bool {
        self == &Self::default()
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
                .save_local_settings(&mut state, LocalSettings { appearance })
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
                    appearance: AppearancePreference::Dark
                }
            ),
            Err(Error::WorkspaceLocked)
        ));
        assert_eq!(state.local_settings, LocalSettings::default());
        assert!(!path.exists());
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
