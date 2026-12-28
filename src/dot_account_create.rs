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
}
impl NewDotCredentialKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::AccessToken => "Raw access-token syntax",
            Self::MinimalJson => "Single access-token JSON record",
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
    pub fn prepare(account: &Account, raw: &[u8]) -> Result<Self> {
        if account.provider != Provider::Dot
            || account.remote_profile.is_some()
            || account.remote_room.is_some()
            || account.local_session.is_some()
        {
            return Err(Error::Conflict);
        }
        // A JSON record is never silently retried as a raw bearer. The full
        // session shape, arrays, refresh tokens and unsupported extras remain
        // rejected; an explicit configured workspace must match the record.
        let (import, kind) = if raw.iter().copied().find(|b| !b.is_ascii_whitespace()) == Some(b'{')
        {
            (
                CredentialImport::prepare(account, raw)?,
                NewDotCredentialKind::MinimalJson,
            )
        } else {
            (
                CredentialImport::prepare_access_token(account, raw)?,
                NewDotCredentialKind::AccessToken,
            )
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
