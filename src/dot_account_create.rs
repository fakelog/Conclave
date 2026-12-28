//! Reviewed creation of one new, unbound local Dot account. No login,
//! refresh, remote verification, credential persistence or provider I/O.
use crate::{
    Account, Credentials, Error, Id, Provider, Result, Snapshot, Store,
    dot_credentials::{CredentialImport, json_is_session_record},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NewDotCredentialKind {
    AccessToken,
    MinimalJson,
    SessionJson,
}
impl NewDotCredentialKind {
    /// Shared strict shape classifier for manually pasted single records.
    /// Selection is not authority to change an existing workspace.
    pub(crate) fn classify_pasted(raw: &[u8]) -> Result<Self> {
        match raw.iter().copied().find(|b| !b.is_ascii_whitespace()) {
            Some(b'{') if json_is_session_record(raw)? => Ok(Self::SessionJson),
            Some(b'{') => Ok(Self::MinimalJson),
            Some(b'[') => Err(Error::Invalid("Dot credential JSON")),
            _ => Ok(Self::AccessToken),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::AccessToken => "Raw access-token syntax",
            Self::MinimalJson => "Single access-token JSON record",
            Self::SessionJson => "Pasted ChatGPT session JSON (access token only)",
        }
    }
}

/// One-use prepared credential, exact new account, and non-secret input kind.
/// Deliberately no Clone or Debug exposing token or workspace metadata.
pub struct NewDotAccountReview {
    import: CredentialImport,
    kind: NewDotCredentialKind,
}
impl NewDotAccountReview {
    /// Existing minimal-only entry point retained for bounded batch import.
    /// No parser fallback or automatic detection of full session records.
    pub fn prepare(account: &Account, raw: &[u8]) -> Result<Self> {
        let kind = if raw.iter().copied().find(|b| !b.is_ascii_whitespace()) == Some(b'{') {
            NewDotCredentialKind::MinimalJson
        } else {
            NewDotCredentialKind::AccessToken
        };
        Self::prepare_kind(account, raw, kind)
    }
    /// One pasted New bot field: pick exactly one strict parser from the
    /// bounded top-level shape, never retry or infer credentials from values.
    /// An explicit JSON workspace (minimal record or session account.id)
    /// is only a new-account review candidate, never committed before the
    /// separate explicit creation approval.
    pub fn prepare_pasted(account: &Account, raw: &[u8]) -> Result<Self> {
        Self::validate_new_account(account)?;
        let kind = NewDotCredentialKind::classify_pasted(raw)?;
        let import = match kind {
            NewDotCredentialKind::AccessToken => {
                CredentialImport::prepare_pasted_access_token(account, raw)?
            }
            NewDotCredentialKind::MinimalJson => {
                CredentialImport::prepare_new_minimal_candidate(account, raw)?
            }
            NewDotCredentialKind::SessionJson => {
                CredentialImport::prepare_new_session_candidate(account, raw)?
            }
        };
        Ok(Self { import, kind })
    }

    /// The New bot form explicitly selects one parser. Full session JSON
    /// requires the already configured workspace to match account.id exactly.
    pub fn prepare_kind(account: &Account, raw: &[u8], kind: NewDotCredentialKind) -> Result<Self> {
        Self::validate_new_account(account)?;
        let import = match kind {
            NewDotCredentialKind::AccessToken => {
                CredentialImport::prepare_access_token(account, raw)?
            }
            NewDotCredentialKind::MinimalJson => CredentialImport::prepare(account, raw)?,
            NewDotCredentialKind::SessionJson => {
                CredentialImport::prepare_session_record(account, raw)?
            }
        };
        Ok(Self { import, kind })
    }
    fn validate_new_account(account: &Account) -> Result<()> {
        if account.provider != Provider::Dot
            || account.remote_profile.is_some()
            || account.remote_room.is_some()
            || account.local_session.is_some()
        {
            return Err(Error::Conflict);
        }
        Ok(())
    }
    pub fn account(&self) -> &Account {
        self.import.target()
    }
    pub fn kind(&self) -> NewDotCredentialKind {
        self.kind
    }
    /// Stage an exact reviewed credential in a caller-owned scratch map.
    /// No local metadata or live credential is changed.
    pub(crate) fn stage(self, staged: &mut Credentials) -> Result<()> {
        let account = self.account().clone();
        if staged.contains(account.id) {
            return Err(Error::Conflict);
        }
        self.import.install(&account, staged, true)
    }
    /// Publish local metadata once through the locked Store, then install the
    /// staged in-memory session credential. On an error no credential is
    /// installed; no token is written to the store. Like all Store writes,
    /// a crash/late fsync failure can leave metadata present without a key.
    pub fn commit(
        self,
        store: &Store,
        state: &mut Snapshot,
        credentials: &mut Credentials,
        approved: bool,
    ) -> Result<Id> {
        let account = self.account().clone();
        let id = account.id;
        if !approved || credentials.contains(id) || state.accounts.iter().any(|a| a.id == id) {
            return Err(Error::Conflict);
        }
        let mut staged_credentials = Credentials::default();
        self.stage(&mut staged_credentials)?;
        let mut next = state.clone();
        next.add_account(account)?;
        store.save(&next)?;
        *state = next;
        credentials.merge(staged_credentials);
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn account() -> Account {
        Account::new(
            "Local fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap()
    }
    #[test]
    fn strict_new_dot_credential_review_uses_single_parser() {
        let a = account();
        for raw in [
            b"rt_fixture".as_slice(),
            b"some whitespace",
            b" ",
            b"[]",
            b"{\"accessToken\":\"fixture\",\"refreshToken\":\"no\"}",
            b"{\"accessToken\":\"fixture\",\"account\":{\"id\":\"workspace\"}}",
            b"{\"accessToken\":\"fixture\",\"chatgptAccountId\":\"wrong\"}",
        ] {
            assert!(NewDotAccountReview::prepare(&a, raw).is_err());
        }
        assert!(NewDotAccountReview::prepare(&a, b"fixture-access-token").is_ok());
        let mut explicit = a.clone();
        explicit.set_dot_account_id("fixture-workspace").unwrap();
        assert!(
            NewDotAccountReview::prepare(
                &explicit,
                br#"{"accessToken":"fixture","chatgptAccountId":"fixture-workspace"}"#
            )
            .is_ok()
        );
        assert!(NewDotAccountReview::prepare(&explicit, br#"{"accessToken":"fixture"}"#).is_err());
    }
    #[test]
    fn explicitly_selected_session_json_never_infers_workspace_or_falls_back() {
        let raw = br#"{"accessToken":"fixture-pasted-access","account":{"id":"fixture-workspace","planType":"plus"},"user":{"name":"Discarded fixture user"},"expires":"Discarded expiry","authProvider":"fixture-provider","isNewUser":false}"#;
        let mut a = account();
        assert!(matches!(
            NewDotAccountReview::prepare_kind(&a, raw, NewDotCredentialKind::SessionJson),
            Err(Error::Invalid(
                "select matching workspace before session JSON import"
            ))
        ));
        assert!(
            NewDotAccountReview::prepare_kind(&a, raw, NewDotCredentialKind::MinimalJson).is_err()
        );
        assert!(
            NewDotAccountReview::prepare_kind(&a, raw, NewDotCredentialKind::AccessToken).is_err()
        );
        a.set_dot_account_id("wrong-workspace").unwrap();
        assert!(matches!(
            NewDotAccountReview::prepare_kind(&a, raw, NewDotCredentialKind::SessionJson),
            Err(Error::Conflict)
        ));
        a.set_dot_account_id("fixture-workspace").unwrap();
        for rejected in [
            br#"{"accessToken":"fixture-pasted-access","account":{"id":"fixture-workspace"},"refreshToken":"NEVER_RETAIN"}"#.as_slice(),
            br#"{"accessToken":"fixture-pasted-access","account":{"id":"fixture-workspace"},"sessionToken":"NEVER_RETAIN"}"#,
            br#"{"accessToken":"fixture-pasted-access","account":{"id":"fixture-workspace"},"cookies":["NEVER_RETAIN"]}"#,
            br#"{"accessToken":"fixture-pasted-access","account":{"id":"fixture-workspace","id":"fixture-workspace"}}"#,
            br#"[{"accessToken":"fixture-pasted-access","account":{"id":"fixture-workspace"}}]"#,
        ] {
            assert!(NewDotAccountReview::prepare_kind(&a, rejected, NewDotCredentialKind::SessionJson).is_err());
        }
        let review =
            NewDotAccountReview::prepare_kind(&a, raw, NewDotCredentialKind::SessionJson).unwrap();
        assert!(review.kind() == NewDotCredentialKind::SessionJson);
        let mut credentials = Credentials::default();
        let mut data = Snapshot::default();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(&data).unwrap();
        assert_eq!(
            review
                .commit(&store, &mut data, &mut credentials, true)
                .unwrap(),
            a.id
        );
        assert_eq!(
            credentials.get(a.id).unwrap().as_str(),
            "fixture-pasted-access"
        );
        assert_eq!(data.account(a.id).unwrap(), &a);
        let saved = std::fs::read_to_string(store.path()).unwrap();
        for secret in [
            "fixture-pasted-access",
            "Discarded fixture user",
            "Discarded expiry",
            "fixture-provider",
        ] {
            assert!(!saved.contains(secret));
        }
    }
    #[test]
    fn single_pasted_field_classifies_exactly_and_reviews_new_workspace_candidate() {
        let a = account();
        let raw = br#"{"accessToken":"fixture-pasted","account":{"id":"workspace-from-session","planType":"plus"},"user":{"name":"Discard me"}}"#;
        assert!(
            NewDotAccountReview::prepare_pasted(&a, b"fixture-raw")
                .unwrap()
                .kind()
                == NewDotCredentialKind::AccessToken
        );
        assert!(
            NewDotAccountReview::prepare_pasted(&a, br#"{"accessToken":"fixture-minimal"}"#)
                .unwrap()
                .kind()
                == NewDotCredentialKind::MinimalJson
        );
        let review = NewDotAccountReview::prepare_pasted(&a, raw).unwrap();
        assert!(review.kind() == NewDotCredentialKind::SessionJson);
        assert_eq!(
            review.account().dot_account_id.as_deref(),
            Some("workspace-from-session")
        );
        assert!(a.dot_account_id.is_none());
        assert_eq!(review.account().id, a.id);
        let mut explicit = a.clone();
        explicit.set_dot_account_id("different-workspace").unwrap();
        assert!(matches!(
            NewDotAccountReview::prepare_pasted(&explicit, raw),
            Err(Error::Conflict)
        ));
        explicit
            .set_dot_account_id("workspace-from-session")
            .unwrap();
        assert_eq!(
            NewDotAccountReview::prepare_pasted(&explicit, raw)
                .unwrap()
                .account(),
            &explicit
        );
        // No fallback to minimal/raw for any malformed or forbidden format.
        for rejected in [
            br#"{"accessToken":"fixture","account":null}"#.as_slice(),
            br#"{"accessToken":"fixture","account":{"id":"workspace-from-session"},"refreshToken":"NEVER"}"#,
            br#"{"accessToken":"fixture","account":{"id":"workspace-from-session"},"sessionToken":"NEVER"}"#,
            br#"{"accessToken":"fixture","account":{"id":"workspace-from-session"},"cookies":[]}"#,
            br#"{"accessToken":"fixture","account":{"id":"workspace-from-session"},"account":{"id":"workspace-from-session"}}"#,
            br#"{"accessToken":"fixture","accessToken":"fixture"}"#,
            br#"{"accessToken":"fixture","account":{"id":"workspace-from-session"}} trailing"#,
            br#"[{"accessToken":"fixture"}]"#,
            br#"{"tokens":{"accessToken":"fixture"}}"#,
            br#"{"accessToken":"fixture","chatgptAccountId":"workspace-from-session"}"#,
        ] {
            assert!(NewDotAccountReview::prepare_pasted(&a, rejected).is_err());
        }
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut state = Snapshot::default();
        store.save(&state).unwrap();
        let baseline = std::fs::read(store.path()).unwrap();
        let mut credentials = Credentials::default();
        assert!(
            review
                .commit(&store, &mut state, &mut credentials, false)
                .is_err()
        );
        assert_eq!(std::fs::read(store.path()).unwrap(), baseline);
        assert!(state.accounts.is_empty() && credentials.is_empty());
        let fresh = NewDotAccountReview::prepare_pasted(&a, raw).unwrap();
        assert_eq!(
            fresh
                .commit(&store, &mut state, &mut credentials, true)
                .unwrap(),
            a.id
        );
        assert_eq!(
            state.account(a.id).unwrap().dot_account_id.as_deref(),
            Some("workspace-from-session")
        );
        assert_eq!(credentials.get(a.id).unwrap().as_str(), "fixture-pasted");
        let saved = std::fs::read_to_string(store.path()).unwrap();
        assert!(!saved.contains("fixture-pasted") && !saved.contains("Discard me"));
    }
    #[test]
    fn original_minimal_json_workspace_is_only_a_new_account_review_candidate() {
        // Exact access_token/chatgpt_account_id pair from BotArk's
        // dotAuth.test.ts safeStorage fixture, with our synthetic values.
        let a = account();
        let raw =
            br#"{"access_token":"fixture-minimal-token","chatgpt_account_id":"workspace-minimal"}"#;
        let review = NewDotAccountReview::prepare_pasted(&a, raw).unwrap();
        assert!(review.kind() == NewDotCredentialKind::MinimalJson);
        assert_eq!(
            review.account().dot_account_id.as_deref(),
            Some("workspace-minimal")
        );
        assert!(a.dot_account_id.is_none());
        assert_eq!(review.account().id, a.id);
        // Legacy strict single record, batch path and existing account
        // replacement never acquire a workspace from the pasted record.
        assert!(NewDotAccountReview::prepare(&a, raw).is_err());
        let mut existing = Snapshot::default();
        existing.add_account(a.clone()).unwrap();
        assert!(
            crate::credential_fence::InstallSessionReview::prepare_pasted(
                &existing,
                &Credentials::default(),
                a.id,
                raw
            )
            .is_err()
        );
        let mut explicit = a.clone();
        explicit.set_dot_account_id("other-workspace").unwrap();
        assert!(matches!(
            NewDotAccountReview::prepare_pasted(&explicit, raw),
            Err(Error::Conflict)
        ));
        explicit.set_dot_account_id("workspace-minimal").unwrap();
        assert_eq!(
            NewDotAccountReview::prepare_pasted(&explicit, raw)
                .unwrap()
                .account(),
            &explicit
        );
        for rejected in [
            br#"{"access_token":"fixture","chatgpt_account_id":"workspace-minimal","account_id":"workspace-minimal"}"#.as_slice(),
            br#"{"access_token":"fixture","chatgpt_account_id":"workspace-minimal","refresh_token":"NEVER"}"#,
            br#"{"access_token":"fixture","chatgpt_account_id":"invalid workspace"}"#,
            br#"{"access_token":"fixture","chatgptAccountId":"workspace-minimal"}"#,
            br#"{"access_token":"fixture","account_id":"workspace-minimal"}"#,
        ] {
            assert!(NewDotAccountReview::prepare_pasted(&a, rejected).is_err());
        }
        for alias in [
            br#"{"access_token":"fixture","chatgptAccountId":"workspace-minimal"}"#.as_slice(),
            br#"{"access_token":"fixture","account_id":"workspace-minimal"}"#,
        ] {
            assert_eq!(
                NewDotAccountReview::prepare_pasted(&explicit, alias)
                    .unwrap()
                    .account(),
                &explicit
            );
        }
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut state = Snapshot::default();
        store.save(&state).unwrap();
        let baseline = std::fs::read(store.path()).unwrap();
        let mut credentials = Credentials::default();
        assert!(
            review
                .commit(&store, &mut state, &mut credentials, false)
                .is_err()
        );
        assert_eq!(std::fs::read(store.path()).unwrap(), baseline);
        assert!(state.accounts.is_empty() && credentials.is_empty());
        let approved = NewDotAccountReview::prepare_pasted(&a, raw).unwrap();
        approved
            .commit(&store, &mut state, &mut credentials, true)
            .unwrap();
        assert_eq!(
            state.account(a.id).unwrap().dot_account_id.as_deref(),
            Some("workspace-minimal")
        );
        assert_eq!(
            credentials.get(a.id).unwrap().as_str(),
            "fixture-minimal-token"
        );
        assert!(
            !std::fs::read_to_string(store.path())
                .unwrap()
                .contains("fixture-minimal-token")
        );
    }

    #[test]
    fn pasted_new_account_bearer_retains_only_exact_token_after_approval() {
        let a = account();
        let raw = b" \tBearer fixture-new-raw \r\n";
        assert!(NewDotAccountReview::prepare(&a, raw).is_err());
        let prepared = NewDotAccountReview::prepare_pasted(&a, raw).unwrap();
        assert!(prepared.kind() == NewDotCredentialKind::AccessToken);
        assert_eq!(prepared.account(), &a);
        let mut credentials = Credentials::default();
        prepared.stage(&mut credentials).unwrap();
        assert_eq!(credentials.get(a.id).unwrap().as_str(), "fixture-new-raw");
    }
    #[test]
    fn approval_and_locked_commit_never_persist_secret_or_change_other_account() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut state = Snapshot::default();
        let existing = account();
        let existing_id = existing.id;
        state.add_account(existing).unwrap();
        store.save(&state).unwrap();
        let baseline = std::fs::read(&path).unwrap();
        let mut credentials = Credentials::default();
        credentials
            .set(existing_id, "fixture-existing".into())
            .unwrap();
        let existing_generation = credentials.generation(existing_id);
        let new = account();
        let raw = b"fixture-new-token";
        assert!(
            NewDotAccountReview::prepare(&new, raw)
                .unwrap()
                .commit(&store, &mut state, &mut credentials, false)
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        assert!(!credentials.contains(new.id));
        assert!(
            NewDotAccountReview::prepare(&new, raw)
                .unwrap()
                .commit(
                    &Store::new(path.clone()),
                    &mut state,
                    &mut credentials,
                    true
                )
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        assert!(!credentials.contains(new.id));
        assert_eq!(
            NewDotAccountReview::prepare(&new, raw)
                .unwrap()
                .commit(&store, &mut state, &mut credentials, true)
                .unwrap(),
            new.id
        );
        assert_eq!(state.account(new.id).unwrap(), &new);
        assert_eq!(
            credentials.get(new.id).unwrap().as_str(),
            "fixture-new-token"
        );
        assert_eq!(credentials.generation(existing_id), existing_generation);
        assert!(
            !String::from_utf8(std::fs::read(&path).unwrap())
                .unwrap()
                .contains("fixture-new-token")
        );
        assert_eq!(store.load().unwrap().account(new.id).unwrap(), &new);
        assert!(
            NewDotAccountReview::prepare(&new, raw)
                .unwrap()
                .commit(&store, &mut state, &mut credentials, true)
                .is_err()
        );
    }
}
