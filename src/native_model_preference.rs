//! Explicit local Native model/effort preferences, source-backed by BotArk's
//! stored model/effort metadata. Never a mode switch, thread selection,
//! credential, entitlement claim, or transport operation.
use crate::{
    Account, Error, Id, Provider, Result, Snapshot, Store,
    active_route::RouteUse,
    dot_goal::{DotModelRoster, DotNativeModelSelection},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const MAX_PREFERENCES: usize = 512;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Route {
    account: Id,
    profile: String,
    room: String,
}
impl Route {
    fn capture(account: &Account) -> Result<Self> {
        // Native App-Server currently supports only the exact default
        // endpoint/workspace and direct transport, with no proxy fallback.
        if account.provider != Provider::Dot
            || account.base_url != Provider::Dot.default_url()
            || account.dot_account_id.is_some()
            || account.proxy.is_some()
        {
            return Err(Error::Unsupported);
        }
        let result = Self {
            account: account.id,
            profile: account.remote_profile.clone().ok_or(Error::NotFound)?,
            room: account.remote_room.clone().ok_or(Error::NotFound)?,
        };
        result.validate()?;
        Ok(result)
    }
    fn validate(&self) -> Result<()> {
        if self.account.is_nil()
            || !crate::dot::valid_id(&self.profile)
            || !crate::dot::valid_id(&self.room)
        {
            return Err(Error::Invalid("exact Native model preference route"));
        }
        Ok(())
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RememberedNativePair {
    row_id: String,
    model: String,
    effort: String,
}
impl RememberedNativePair {
    pub fn row_id(&self) -> &str {
        &self.row_id
    }
    pub fn model(&self) -> &str {
        &self.model
    }
    pub fn effort(&self) -> &str {
        &self.effort
    }
    fn validate(&self) -> Result<()> {
        fn option(text: &str, max: usize) -> bool {
            !text.is_empty()
                && text.len() <= max
                && text
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        }
        if self.row_id.is_empty()
            || self.row_id.len() > 512
            || self.row_id.chars().any(|c| {
                c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            })
            || !option(&self.model, 160)
            || !option(&self.effort, 64)
        {
            return Err(Error::Invalid("observed Native model/effort preference"));
        }
        Ok(())
    }
    fn from_roster(roster: &DotModelRoster, row_id: &str, effort: &str) -> Result<Self> {
        if roster.models.len() > 100 {
            return Err(Error::Limit);
        }
        let mut rows = roster.models.iter().filter(|row| row.id == row_id);
        let row = rows.next().ok_or(Error::NotFound)?;
        if rows.next().is_some()
            || row
                .supported_reasoning_efforts
                .as_ref()
                .is_some_and(|options| {
                    options.len() > 32
                        || options
                            .iter()
                            .filter(|option| option.reasoning_effort == effort)
                            .count()
                            != 1
                })
        {
            return Err(Error::Conflict);
        }
        let selected = roster.select_native(row_id, effort)?;
        let result = Self {
            row_id: row_id.to_owned(),
            model: selected.model,
            effort: selected.effort,
        };
        result.validate()?;
        Ok(result)
    }
    fn verify_roster(&self, roster: &DotModelRoster) -> Result<()> {
        if Self::from_roster(roster, &self.row_id, &self.effort)? != *self {
            return Err(Error::Conflict);
        }
        Ok(())
    }
}

/// A revision-only tombstone fences create/forget ABA. Historical preference
/// routes remain inert until explicitly replaced or forgotten.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NativeModelPreferenceRecord {
    route: Route,
    revision: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pair: Option<RememberedNativePair>,
}
impl std::fmt::Debug for NativeModelPreferenceRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeModelPreferenceRecord")
            .field("account", &self.route.account)
            .field("revision", &self.revision)
            .field("has_pair", &self.pair.is_some())
            .finish()
    }
}

pub(crate) fn validate_records(
    records: &[NativeModelPreferenceRecord],
    accounts: &[Account],
) -> Result<()> {
    if records.len() > MAX_PREFERENCES {
        return Err(Error::Limit);
    }
    let mut ids = BTreeSet::new();
    let mut revisions = BTreeSet::new();
    for record in records {
        record.route.validate()?;
        if record.revision.is_nil()
            || !ids.insert(record.route.account)
            || !revisions.insert(record.revision)
            || !accounts
                .iter()
                .any(|a| a.id == record.route.account && a.provider == Provider::Dot)
        {
            return Err(Error::Conflict);
        }
        if let Some(pair) = &record.pair {
            pair.validate()?;
        }
    }
    Ok(())
}

impl Snapshot {
    /// Metadata only; removal of the exact unused local account also removes
    /// its non-secret model preference and revision-only tombstone.
    pub(crate) fn forget_native_model_preference(&mut self, id: Id) {
        self.native_model_preferences
            .retain(|r| r.route.account != id);
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct NativeModelPreferenceScope {
    account: Account,
    lifecycle_revision: Option<Id>,
    route: Route,
    prior: Option<NativeModelPreferenceRecord>,
}
impl NativeModelPreferenceScope {
    pub fn capture(state: &Snapshot, id: Id) -> Result<Self> {
        let account = state.active_account(id, RouteUse::Direct)?.account();
        let route = Route::capture(account)?;
        let mut records = state
            .native_model_preferences
            .iter()
            .filter(|r| r.route.account == id);
        let prior = records.next().cloned();
        if records.next().is_some() {
            return Err(Error::Conflict);
        }
        Ok(Self {
            account: account.clone(),
            lifecycle_revision: state.account_lifecycle_revision(id)?,
            route,
            prior,
        })
    }
    pub fn account(&self) -> &Account {
        &self.account
    }
    pub fn revision(&self) -> Option<Id> {
        self.prior.as_ref().map(|record| record.revision)
    }
    /// Historical pair is never presented as usable on a changed route.
    pub fn pair(&self) -> Option<&RememberedNativePair> {
        self.prior
            .as_ref()
            .filter(|r| r.route == self.route)
            .and_then(|r| r.pair.as_ref())
    }
    pub fn has_stale_pair(&self) -> bool {
        self.prior
            .as_ref()
            .is_some_and(|r| r.route != self.route && r.pair.is_some())
    }
    pub fn matches(&self, state: &Snapshot) -> bool {
        Self::capture(state, self.account.id).is_ok_and(|current| current == *self)
    }
    /// This returns editor text, not authorization to send. Offline use
    /// only recalls a historically observed pair; a currently observed
    /// roster, if supplied, must still advertise that *exact* row and pair.
    pub fn use_pair(
        &self,
        state: &Snapshot,
        current_roster: Option<&DotModelRoster>,
    ) -> Result<DotNativeModelSelection> {
        if !self.matches(state) {
            return Err(Error::Conflict);
        }
        let pair = self.pair().ok_or(Error::NotFound)?;
        pair.validate()?;
        if let Some(roster) = current_roster {
            pair.verify_roster(roster)?;
        }
        Ok(DotNativeModelSelection {
            model: pair.model.clone(),
            effort: pair.effort.clone(),
        })
    }
}

/// Immutable, explicit metadata-write review; never persisted or dispatched.
pub struct NativeModelPreferenceReview {
    id: Id,
    scope: NativeModelPreferenceScope,
    desired: Option<RememberedNativePair>,
}
impl NativeModelPreferenceReview {
    pub fn prepare_remember(
        state: &Snapshot,
        scope: &NativeModelPreferenceScope,
        roster: &DotModelRoster,
        row_id: &str,
        effort: &str,
    ) -> Result<Self> {
        if !scope.matches(state) {
            return Err(Error::Conflict);
        }
        let desired = RememberedNativePair::from_roster(roster, row_id, effort)?;
        if scope.pair() == Some(&desired) {
            return Err(Error::Invalid("unchanged Native model preference"));
        }
        Ok(Self {
            id: Id::new_v4(),
            scope: scope.clone(),
            desired: Some(desired),
        })
    }
    pub fn prepare_forget(state: &Snapshot, scope: &NativeModelPreferenceScope) -> Result<Self> {
        if !scope.matches(state) {
            return Err(Error::Conflict);
        }
        if scope.prior.as_ref().is_none_or(|r| r.pair.is_none()) {
            return Err(Error::NotFound);
        }
        Ok(Self {
            id: Id::new_v4(),
            scope: scope.clone(),
            desired: None,
        })
    }
    pub fn id(&self) -> Id {
        self.id
    }
    pub fn account(&self) -> &Account {
        self.scope.account()
    }
    pub fn desired(&self) -> Option<&RememberedNativePair> {
        self.desired.as_ref()
    }
    pub fn current(&self, state: &Snapshot) -> bool {
        self.scope.matches(state)
    }
    fn apply(self, state: &mut Snapshot, current_roster: Option<&DotModelRoster>) -> Result<()> {
        if !self.current(state) {
            return Err(Error::Conflict);
        }
        if let Some(pair) = &self.desired {
            // A Remember commit requires currently observed exact evidence.
            // Forget is local metadata removal and needs no roster.
            pair.verify_roster(current_roster.ok_or(Error::Conflict)?)?;
        }
        let record = NativeModelPreferenceRecord {
            route: self.scope.route,
            revision: self.id,
            pair: self.desired,
        };
        if let Some(prior) = state
            .native_model_preferences
            .iter_mut()
            .find(|r| r.route.account == record.route.account)
        {
            *prior = record;
        } else {
            if state.native_model_preferences.len() >= MAX_PREFERENCES {
                return Err(Error::Limit);
            }
            state.native_model_preferences.push(record);
        }
        Ok(())
    }
}
impl Store {
    pub fn save_native_model_preference(
        &self,
        state: &mut Snapshot,
        review: NativeModelPreferenceReview,
        approved: Id,
        current_roster: Option<&DotModelRoster>,
    ) -> Result<()> {
        if review.id() != approved {
            return Err(Error::Conflict);
        }
        state.validate()?;
        let mut next = state.clone();
        review.apply(&mut next, current_roster)?;
        self.save(&next)?;
        *state = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dot_goal::{DotCatalogModel, DotReasoningEffort};
    fn fixture() -> (Snapshot, Id, Id) {
        let mut state = Snapshot::default();
        let mut accounts = vec![];
        for name in ["one", "two"] {
            let mut account =
                Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            account.remote_profile = Some(format!("profile-{name}"));
            account.remote_room = Some(format!("room-{name}"));
            accounts.push(account.id);
            state.add_account(account).unwrap();
        }
        (state, accounts[0], accounts[1])
    }
    fn roster(model: &str, effort: &str) -> DotModelRoster {
        DotModelRoster {
            more_available: false,
            models: vec![DotCatalogModel {
                id: "row-exact".into(),
                model: model.into(),
                display_name: "Friendly name, not slug".into(),
                hidden: false,
                is_default: false,
                description: None,
                supported_reasoning_efforts: Some(vec![DotReasoningEffort {
                    reasoning_effort: effort.into(),
                    description: "Observed effort".into(),
                }]),
                default_reasoning_effort: None,
                input_modalities: None,
                model_specialty: None,
                multi_agent_version: None,
                service_tiers: None,
                default_service_tier: None,
                additional_speed_tiers: None,
            }],
        }
    }
    #[test]
    fn remember_use_offline_and_current_roster_exact_no_route_or_journal_mutation() {
        let (mut state, one, two) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(&state).unwrap();
        let baseline = serde_json::to_value(&state).unwrap();
        assert!(baseline.get("native_model_preferences").is_none());
        let scope = NativeModelPreferenceScope::capture(&state, one).unwrap();
        let exact = roster("fixture-model", "ultra");
        let review = NativeModelPreferenceReview::prepare_remember(
            &state,
            &scope,
            &exact,
            "row-exact",
            "ultra",
        )
        .unwrap();
        let approval = review.id();
        assert_eq!(review.desired().unwrap().model(), "fixture-model");
        store
            .save_native_model_preference(&mut state, review, approval, Some(&exact))
            .unwrap();
        let saved = store.load().unwrap();
        let mut other = serde_json::to_value(&saved).unwrap();
        other
            .as_object_mut()
            .unwrap()
            .remove("native_model_preferences");
        assert_eq!(other, baseline);
        let scope = NativeModelPreferenceScope::capture(&saved, one).unwrap();
        let recalled = scope.use_pair(&saved, None).unwrap();
        assert_eq!(
            (recalled.model.as_str(), recalled.effort.as_str()),
            ("fixture-model", "ultra")
        );
        assert_eq!(scope.use_pair(&saved, Some(&exact)).unwrap(), recalled);
        assert!(
            scope
                .use_pair(&saved, Some(&roster("changed-model", "ultra")))
                .is_err()
        );
        assert!(
            scope
                .use_pair(&saved, Some(&roster("fixture-model", "medium")))
                .is_err()
        );
        assert!(
            NativeModelPreferenceScope::capture(&saved, two)
                .unwrap()
                .pair()
                .is_none()
        );
    }
    #[test]
    fn stale_route_group_owner_forget_aba_and_wrong_approval_fail() {
        let (mut state, one, _) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(&state).unwrap();
        let exact = roster("fixture-model", "ultra");
        let initial = NativeModelPreferenceScope::capture(&state, one).unwrap();
        let remember = || {
            NativeModelPreferenceReview::prepare_remember(
                &state,
                &initial,
                &exact,
                "row-exact",
                "ultra",
            )
            .unwrap()
        };
        // Prepare two identical independent reviews; the first approval
        // invalidates the other revision and a later Forget does not revive it.
        let stale = remember();
        let first = remember();
        let id = first.id();
        store
            .save_native_model_preference(&mut state, first, id, Some(&exact))
            .unwrap();
        let saved_scope = NativeModelPreferenceScope::capture(&state, one).unwrap();
        let forget = NativeModelPreferenceReview::prepare_forget(&state, &saved_scope).unwrap();
        let forget_id = forget.id();
        store
            .save_native_model_preference(&mut state, forget, forget_id, None)
            .unwrap();
        let stale_id = stale.id();
        assert!(
            store
                .save_native_model_preference(&mut state, stale, stale_id, Some(&exact))
                .is_err()
        );
        assert!(saved_scope.use_pair(&state, None).is_err());
        let new_scope = NativeModelPreferenceScope::capture(&state, one).unwrap();
        let wrong = NativeModelPreferenceReview::prepare_remember(
            &state,
            &new_scope,
            &exact,
            "row-exact",
            "ultra",
        )
        .unwrap();
        assert!(
            store
                .save_native_model_preference(&mut state, wrong, Id::new_v4(), Some(&exact))
                .is_err()
        );
        let fresh = NativeModelPreferenceReview::prepare_remember(
            &state,
            &new_scope,
            &exact,
            "row-exact",
            "ultra",
        )
        .unwrap();
        let id = fresh.id();
        store
            .save_native_model_preference(&mut state, fresh, id, Some(&exact))
            .unwrap();
        let before_route = NativeModelPreferenceScope::capture(&state, one).unwrap();
        state
            .accounts
            .iter_mut()
            .find(|a| a.id == one)
            .unwrap()
            .remote_room = Some("different-room".into());
        state.validate().unwrap();
        assert!(before_route.use_pair(&state, None).is_err());
        let changed = NativeModelPreferenceScope::capture(&state, one).unwrap();
        assert!(changed.has_stale_pair() && changed.pair().is_none());
        assert!(changed.use_pair(&state, None).is_err());
        state
            .create_owned_room("group", vec![one], crate::RoomMode::Manual)
            .unwrap();
        assert!(NativeModelPreferenceScope::capture(&state, one).is_err());
    }
    #[test]
    fn exact_observation_required_at_remember_commit_and_invalid_pairs_rejected() {
        let (mut state, one, _) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        store.save(&state).unwrap();
        let baseline = std::fs::read(path).unwrap();
        let scope = NativeModelPreferenceScope::capture(&state, one).unwrap();
        let exact = roster("fixture-model", "ultra");
        for changed in [None, Some(roster("changed", "ultra"))] {
            let review = NativeModelPreferenceReview::prepare_remember(
                &state,
                &scope,
                &exact,
                "row-exact",
                "ultra",
            )
            .unwrap();
            let id = review.id();
            assert!(
                store
                    .save_native_model_preference(&mut state, review, id, changed.as_ref())
                    .is_err()
            );
        }
        let mut duplicate = exact.clone();
        duplicate.models.push(duplicate.models[0].clone());
        assert!(
            NativeModelPreferenceReview::prepare_remember(
                &state,
                &scope,
                &duplicate,
                "row-exact",
                "ultra"
            )
            .is_err()
        );
        assert!(
            NativeModelPreferenceReview::prepare_remember(
                &state,
                &scope,
                &exact,
                "row-exact",
                "unobserved"
            )
            .is_err()
        );
        assert!(
            NativeModelPreferenceReview::prepare_remember(
                &state,
                &scope,
                &roster("a b", "ultra"),
                "row-exact",
                "ultra"
            )
            .is_err()
        );
        assert!(state.native_model_preferences.is_empty());
        assert_eq!(
            std::fs::read(dir.path().join("workspace.json")).unwrap(),
            baseline
        );
    }
    #[test]
    fn persisted_records_reject_duplicates_orphans_bad_pairs_and_workspace_proxy() {
        let (mut state, one, _) = fixture();
        let scope = NativeModelPreferenceScope::capture(&state, one).unwrap();
        let exact = roster("fixture-model", "ultra");
        let review = NativeModelPreferenceReview::prepare_remember(
            &state,
            &scope,
            &exact,
            "row-exact",
            "ultra",
        )
        .unwrap();
        review.apply(&mut state, Some(&exact)).unwrap();
        state.validate().unwrap();
        let record = state.native_model_preferences[0].clone();
        state.native_model_preferences.push(record.clone());
        assert!(state.validate().is_err());
        state.native_model_preferences.pop();
        state.native_model_preferences[0].route.account = Id::new_v4();
        assert!(state.validate().is_err());
        state.native_model_preferences[0] = record.clone();
        state.native_model_preferences[0]
            .pair
            .as_mut()
            .unwrap()
            .effort = "bad\ntext".into();
        assert!(state.validate().is_err());
        state.native_model_preferences[0] = record;
        state
            .accounts
            .iter_mut()
            .find(|a| a.id == one)
            .unwrap()
            .dot_account_id = Some("workspace-other".into());
        assert!(NativeModelPreferenceScope::capture(&state, one).is_err());
        state
            .accounts
            .iter_mut()
            .find(|a| a.id == one)
            .unwrap()
            .dot_account_id = None;
        state
            .accounts
            .iter_mut()
            .find(|a| a.id == one)
            .unwrap()
            .proxy = Some("http://127.0.0.1:8888".into());
        assert!(NativeModelPreferenceScope::capture(&state, one).is_err());
    }
}
