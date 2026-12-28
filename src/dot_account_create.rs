//! Reviewed creation of one new, unbound local Dot account. No login,
//! refresh, remote verification, credential persistence or provider I/O.
use crate::{
    Account, Credentials, Error, Id, Provider, Result, Snapshot, Store,
    dot_credentials::CredentialImport,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NewDotCredentialKind {
    AccessToken,
    MinimalJson,
    SessionJson,
}
impl NewDotCredentialKind {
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
    /// The New bot form explicitly selects one parser. Full session JSON
    /// requires the already configured workspace to match account.id exactly.
    pub fn prepare_kind(account: &Account, raw: &[u8], kind: NewDotCredentialKind) -> Result<Self> {
        if account.provider != Provider::Dot
            || account.remote_profile.is_some()
            || account.remote_room.is_some()
            || account.local_session.is_some()
        {
            return Err(Error::Conflict);
        }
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
