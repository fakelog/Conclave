//! Separate explicit encrypted local memory-editor draft. Uses exactly the
//! credential vault's audited Argon2id KDF and XChaCha20-Poly1305 AEAD with
//! distinct magic/AAD; never touches credentials.vault or sends/merges data.
use super::*;
use crate::Credentials;
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use serde::{Deserialize, Serialize};
use std::{
    io::Read as _,
    path::{Component, PathBuf},
};

const MAGIC: &[u8; 8] = b"DPMEMV01";
const HEADER: usize = 48; // distinct version, 16-byte random salt, 24-byte random nonce
const MAX_METADATA_BYTES: usize = 128 * 1024;
const MAX_SEALED_BYTES: usize = HEADER + 16 + 4 + MAX_METADATA_BYTES + MAX_LOCAL_DRAFT_BYTES;

fn draft_path(path: &Path) -> Result<&str> {
    let raw = path
        .to_str()
        .ok_or(Error::Invalid("UTF-8 sealed draft path"))?;
    if !path.is_absolute()
        || path.extension().and_then(|v|v.to_str())!=Some("cdraft")
        || raw.len()>4096
        || raw.chars().any(|c|c.is_control()||matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        || path.components().any(|c|matches!(c,Component::ParentDir|Component::CurDir|Component::Prefix(_))){
        return Err(Error::Invalid("absolute .cdraft path required"));
    }
    Ok(raw)
}
fn credential_digest(credentials: &Credentials, id: Id) -> Result<[u8; 32]> {
    let secret = credentials.get(id).ok_or(Error::MissingCredential)?;
    ring::digest::digest(&ring::digest::SHA256, secret.as_bytes())
        .as_ref()
        .try_into()
        .map_err(|_| Error::Local)
}
fn edited_valid(text: &str) -> bool {
    !text.trim().is_empty() && text.len() <= MAX_LOCAL_DRAFT_BYTES && !text.contains('\0')
}
struct CredentialScope {
    account: Account,
    generation: Id,
    digest: [u8; 32],
}
impl CredentialScope {
    fn capture(state: &Snapshot, credentials: &Credentials, id: Id) -> Result<Self> {
        let account = local_account(state, id)?.clone();
        let generation = credentials.generation(id).ok_or(Error::MissingCredential)?;
        let digest = credential_digest(credentials, id)?;
        Ok(Self {
            account,
            generation,
            digest,
        })
    }
    fn matches(&self, state: &Snapshot, credentials: &Credentials, id: Id) -> bool {
        id == self.account.id
            && local_account(state, id).ok() == Some(&self.account)
            && credentials.generation(id) == Some(self.generation)
            && credential_digest(credentials, id).ok() == Some(self.digest)
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Metadata {
    account: Account,
    source: PathBuf,
    source_bytes: usize,
    source_sha256: String,
    source_approval_sha256: String,
    // Only inside the authenticated ciphertext, never persisted in the
    // credential vault or exposed in diagnostics. Generation is session-only
    // and deliberately not persisted so the same credential can resume.
    credential_digest: [u8; 32],
    edited_bytes: usize,
    edited_sha256: String,
}
impl Metadata {
    fn source_summary(&self) -> LocalMemorySourceSummary {
        LocalMemorySourceSummary {
            account_id: self.account.id,
            source: self.source.clone(),
            bytes: self.source_bytes,
            source_sha256: self.source_sha256.clone(),
            approval_sha256: self.source_approval_sha256.clone(),
        }
    }
}

pub struct MemoryDraftSealForm<'a> {
    pub origin: &'a LocalMemoryDraftOrigin,
    pub edited: &'a str,
    pub destination: &'a Path,
}
struct SealScope {
    id: Id,
    credential: CredentialScope,
    source: LocalMemorySourceSummary,
    edited_sha256: String,
    edited_bytes: usize,
    output: crate::export::PinnedOutput,
}
impl SealScope {
    fn matches(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        form: &MemoryDraftSealForm<'_>,
    ) -> bool {
        self.credential
            .matches(state, credentials, self.source.account_id)
            && form.origin.summary == self.source
            && form.origin.matches(state, self.source.account_id)
            && form.destination == self.output.path()
            && edited_valid(form.edited)
            && form.edited.len() == self.edited_bytes
            && digest(form.edited.as_bytes()) == self.edited_sha256
    }
}
pub struct MemoryDraftSealReview {
    scope: SealScope,
    edited: Zeroizing<String>,
}
pub struct SealedMemoryDraftArtifact {
    scope: SealScope,
    ciphertext: Vec<u8>,
}
impl MemoryDraftSealReview {
    pub fn prepare(
        state: &Snapshot,
        credentials: &Credentials,
        form: &MemoryDraftSealForm<'_>,
    ) -> Result<Self> {
        let id = form.origin.summary.account_id;
        form.origin.check_source(state, id)?;
        if !edited_valid(form.edited) {
            return Err(Error::Invalid("nonempty bounded local memory draft"));
        }
        draft_path(form.destination)?;
        let output = crate::export::PinnedOutput::prepare(form.destination)?;
        let credential = CredentialScope::capture(state, credentials, id)?;
        Ok(Self {
            scope: SealScope {
                id: Id::new_v4(),
                credential,
                source: form.origin.summary.clone(),
                edited_sha256: digest(form.edited.as_bytes()),
                edited_bytes: form.edited.len(),
                output,
            },
            edited: Zeroizing::new(form.edited.to_owned()),
        })
    }
    pub fn review_id(&self) -> Id {
        self.scope.id
    }
    pub fn destination(&self) -> &Path {
        self.scope.output.path()
    }
    pub fn edited_bytes(&self) -> usize {
        self.scope.edited_bytes
    }
    pub fn matches(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        form: &MemoryDraftSealForm<'_>,
    ) -> bool {
        self.scope.matches(state, credentials, form)
    }
    // CPU-heavy local-only KDF. Nothing is written until the owner commits
    // the exact live editor revision, source and pinned output afterwards.
    pub fn encrypt(self, password: &str) -> Result<SealedMemoryDraftArtifact> {
        let m = Metadata {
            account: self.scope.credential.account.clone(),
            source: self.scope.source.source.clone(),
            source_bytes: self.scope.source.bytes,
            source_sha256: self.scope.source.source_sha256.clone(),
            source_approval_sha256: self.scope.source.approval_sha256.clone(),
            credential_digest: self.scope.credential.digest,
            edited_bytes: self.scope.edited_bytes,
            edited_sha256: self.scope.edited_sha256.clone(),
        };
        let metadata = Zeroizing::new(serde_json::to_vec(&m).map_err(|_| Error::Local)?);
        if metadata.len() > MAX_METADATA_BYTES {
            return Err(Error::Limit);
        }
        // Bounded metadata and separate literal UTF-8 bytes, rather than
        // serializing secret text into a second escaped JSON string.
        let mut plain = Zeroizing::new(Vec::with_capacity(4 + metadata.len() + self.edited.len()));
        plain.extend_from_slice(&(metadata.len() as u32).to_be_bytes());
        plain.extend_from_slice(&metadata);
        plain.extend_from_slice(self.edited.as_bytes());
        let mut header = [0u8; HEADER];
        header[..8].copy_from_slice(MAGIC);
        getrandom::fill(&mut header[8..]).map_err(|_| Error::Local)?;
        let key = crate::vault::Vault::key(password, &header[8..24])?;
        let cipher = XChaCha20Poly1305::new((&*key).into());
        let encrypted = cipher
            .encrypt(
                XNonce::from_slice(&header[24..]),
                Payload {
                    msg: &plain,
                    aad: &header,
                },
            )
            .map_err(|_| Error::Local)?;
        let mut ciphertext = header.to_vec();
        ciphertext.extend_from_slice(&encrypted);
        if ciphertext.len() > MAX_SEALED_BYTES {
            return Err(Error::Limit);
        }
        Ok(SealedMemoryDraftArtifact {
            scope: self.scope,
            ciphertext,
        })
    }
}
impl SealedMemoryDraftArtifact {
    pub fn review_id(&self) -> Id {
        self.scope.id
    }
    pub fn commit(
        self,
        state: &Snapshot,
        credentials: &Credentials,
        form: &MemoryDraftSealForm<'_>,
        approved: Id,
    ) -> Result<()> {
        if approved != self.scope.id || !self.scope.matches(state, credentials, form) {
            return Err(Error::Conflict);
        }
        form.origin
            .check_source(state, self.scope.source.account_id)?;
        self.scope.output.write(&self.ciphertext, MAX_SEALED_BYTES)
    }
}
fn read_ciphertext(path: &Path) -> Result<Vec<u8>> {
    draft_path(path)?;
    let file = crate::workspace::read_pinned(path)?;
    let metadata = file.metadata().map_err(|_| Error::Local)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err(Error::Invalid(
                "sealed draft requires owner-only permissions",
            ));
        }
    }
    if metadata.len() > MAX_SEALED_BYTES as u64 || metadata.len() < (HEADER + 16 + 4) as u64 {
        return Err(Error::Invalid("sealed memory draft size"));
    }
    let mut bytes = Vec::new();
    file.take(MAX_SEALED_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::Local)?;
    if bytes.len() > MAX_SEALED_BYTES || bytes.len() < HEADER + 16 + 4 || &bytes[..8] != MAGIC {
        return Err(Error::Invalid("sealed memory draft format"));
    }
    Ok(bytes)
}
pub struct MemoryDraftUnlockPlan {
    id: Id,
    credential: CredentialScope,
    path: PathBuf,
    ciphertext_sha256: String,
    ciphertext: Vec<u8>,
}
pub struct UnlockedMemoryDraftReview {
    id: Id,
    credential: CredentialScope,
    path: PathBuf,
    ciphertext_sha256: String,
    source: LocalMemorySourceSummary,
    edited: Zeroizing<String>,
}
impl MemoryDraftUnlockPlan {
    pub fn prepare(
        state: &Snapshot,
        credentials: &Credentials,
        id: Id,
        path: &Path,
    ) -> Result<Self> {
        let credential = CredentialScope::capture(state, credentials, id)?;
        let ciphertext = read_ciphertext(path)?;
        Ok(Self {
            id: Id::new_v4(),
            credential,
            path: path.to_owned(),
            ciphertext_sha256: digest(&ciphertext),
            ciphertext,
        })
    }
    pub fn review_id(&self) -> Id {
        self.id
    }
    pub fn matches(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        id: Id,
        path: &Path,
    ) -> bool {
        path == self.path && self.credential.matches(state, credentials, id)
    }
    // Decrypt into ephemeral review only: this does NOT open an editor.
    pub fn unlock(self, password: &str) -> Result<UnlockedMemoryDraftReview> {
        let key = crate::vault::Vault::key(password, &self.ciphertext[8..24])?;
        let cipher = XChaCha20Poly1305::new((&*key).into());
        let plain = Zeroizing::new(
            cipher
                .decrypt(
                    XNonce::from_slice(&self.ciphertext[24..HEADER]),
                    Payload {
                        msg: &self.ciphertext[HEADER..],
                        aad: &self.ciphertext[..HEADER],
                    },
                )
                .map_err(|_| Error::Invalid("wrong draft passphrase or damaged sealed draft"))?,
        );
        let len = u32::from_be_bytes(
            plain
                .get(..4)
                .ok_or(Error::Protocol)?
                .try_into()
                .map_err(|_| Error::Protocol)?,
        ) as usize;
        if len == 0 || len > MAX_METADATA_BYTES || plain.len() < 4 + len {
            return Err(Error::Protocol);
        }
        let m: Metadata =
            serde_json::from_slice(&plain[4..4 + len]).map_err(|_| Error::Protocol)?;
        let text = std::str::from_utf8(&plain[4 + len..]).map_err(|_| Error::Protocol)?;
        if m.account != self.credential.account
            || m.credential_digest != self.credential.digest
            || !edited_valid(text)
            || m.edited_bytes != text.len()
            || m.edited_sha256 != digest(text.as_bytes())
        {
            return Err(Error::Conflict);
        }
        local_source_path(&m.source)?;
        if m.source_bytes > MAX_LOCAL_DRAFT_BYTES {
            return Err(Error::Limit);
        }
        Ok(UnlockedMemoryDraftReview {
            id: self.id,
            credential: self.credential,
            path: self.path,
            ciphertext_sha256: self.ciphertext_sha256,
            source: m.source_summary(),
            edited: Zeroizing::new(text.to_owned()),
        })
    }
}
impl UnlockedMemoryDraftReview {
    pub fn review_id(&self) -> Id {
        self.id
    }
    pub fn source(&self) -> &LocalMemorySourceSummary {
        &self.source
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn preview(&self) -> &str {
        &self.edited
    }
    pub fn matches(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        id: Id,
        path: &Path,
    ) -> bool {
        path == self.path && self.credential.matches(state, credentials, id)
    }
    /// Explicit review confirmation, exact ciphertext/source/credential
    /// revision. Only returns local editor content, never sends or inserts.
    pub fn restore(
        self,
        state: &Snapshot,
        credentials: &Credentials,
        id: Id,
        path: &Path,
        approved: Id,
    ) -> Result<(LocalMemoryDraftOrigin, Zeroizing<String>)> {
        if approved != self.id
            || !self.matches(state, credentials, id, path)
            || digest(&read_ciphertext(path)?) != self.ciphertext_sha256
        {
            return Err(Error::Conflict);
        }
        let source = LocalMemorySourceReview::prepare(state, id, &self.source.source)?;
        if source.summary() != &self.source {
            return Err(Error::Conflict);
        }
        let (origin, old) =
            source.open(state, id, &self.source.source, &self.source.approval_sha256)?;
        drop(old);
        Ok((origin, self.edited))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const PASSWORD: &str = "example local draft passphrase";
    const TOKEN: &str = "synthetic-token-never-persisted";
    const EDITED: &str = "Private edited memory\n保留原样\n{{clipboard}}";

    struct Fixture {
        _dir: tempfile::TempDir,
        store: crate::Store,
        state: Snapshot,
        credentials: Credentials,
        id: Id,
        origin: LocalMemoryDraftOrigin,
        source: PathBuf,
        sealed: PathBuf,
    }
    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let store = crate::Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut state = Snapshot::default();
        let mut a = Account::new(
            "Synthetic Dot",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        a.set_dot_account_id("fixture-workspace").unwrap();
        a.remote_profile = Some("fixture-profile".into());
        a.remote_room = Some("fixture-room".into());
        let id = a.id;
        state.add_account(a).unwrap();
        let source = dir.path().join("source.md");
        FastMemoryPlan::new(&state, id)
            .unwrap()
            .render(["Private source memory"].into_iter(), 100, None, None)
            .unwrap()
            .save_new(&source)
            .unwrap();
        let review = LocalMemorySourceReview::prepare(&state, id, &source).unwrap();
        let approval = review.summary().approval_sha256.clone();
        let (origin, _) = review.open(&state, id, &source, &approval).unwrap();
        let mut credentials = Credentials::default();
        credentials.set(id, TOKEN.into()).unwrap();
        store.save(&state).unwrap();
        let sealed = dir.path().join("memory.cdraft");
        Fixture {
            _dir: dir,
            store,
            state,
            credentials,
            id,
            origin,
            source,
            sealed,
        }
    }
    impl Fixture {
        fn form(&self) -> MemoryDraftSealForm<'_> {
            MemoryDraftSealForm {
                origin: &self.origin,
                edited: EDITED,
                destination: &self.sealed,
            }
        }
        fn seal(&self) {
            let review =
                MemoryDraftSealReview::prepare(&self.state, &self.credentials, &self.form())
                    .unwrap();
            let approved = review.review_id();
            let artifact = review.encrypt(PASSWORD).unwrap();
            assert!(!self.sealed.exists());
            artifact
                .commit(&self.state, &self.credentials, &self.form(), approved)
                .unwrap();
        }
    }

    #[test]
    fn sealed_memory_roundtrip_after_restart_is_exact_private_and_distinct_from_vault() {
        let f = fixture();
        let before = std::fs::read(f.store.path()).unwrap();
        f.seal();
        let bytes = std::fs::read(&f.sealed).unwrap();
        assert_eq!(&bytes[..8], MAGIC);
        for secret in [
            TOKEN,
            EDITED,
            "Private source memory",
            "fixture-room",
            "fixture-profile",
        ] {
            assert!(!bytes.windows(secret.len()).any(|p| p == secret.as_bytes()));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&f.sealed).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        assert!(
            crate::vault::Vault::new(f.sealed.clone())
                .open(PASSWORD)
                .is_err()
        );
        assert!(MemoryDraftSealReview::prepare(&f.state, &f.credentials, &f.form()).is_err());
        let mut restarted = Credentials::default();
        restarted.set(f.id, TOKEN.into()).unwrap();
        assert_ne!(restarted.generation(f.id), f.credentials.generation(f.id));
        let plan = MemoryDraftUnlockPlan::prepare(&f.state, &restarted, f.id, &f.sealed).unwrap();
        let review = plan.unlock(PASSWORD).unwrap();
        assert_eq!(review.preview(), EDITED);
        let approved = review.review_id();
        let (origin, text) = review
            .restore(&f.state, &restarted, f.id, &f.sealed, approved)
            .unwrap();
        assert_eq!(text.as_str(), EDITED);
        assert_eq!(
            origin.summary().source_sha256,
            f.origin.summary().source_sha256
        );
        assert_eq!(std::fs::read(f.store.path()).unwrap(), before);
        assert_eq!(std::fs::read(&f.sealed).unwrap(), bytes);
        assert!(f.state.messages(f.id).is_empty());
    }

    #[test]
    fn sealed_memory_wrong_passphrase_tamper_route_and_credential_mismatch() {
        let f = fixture();
        f.seal();
        let bytes = std::fs::read(&f.sealed).unwrap();
        let prepare = |state: &Snapshot, credentials: &Credentials| {
            MemoryDraftUnlockPlan::prepare(state, credentials, f.id, &f.sealed).unwrap()
        };
        assert!(
            prepare(&f.state, &f.credentials)
                .unlock("wrong draft password")
                .is_err()
        );
        let mut wrong = Credentials::default();
        wrong.set(f.id, "another synthetic token".into()).unwrap();
        assert!(prepare(&f.state, &wrong).unlock(PASSWORD).is_err());
        let mut changed = f.state.clone();
        changed.account_mut(f.id).unwrap().remote_room = Some("different-room".into());
        assert!(prepare(&changed, &f.credentials).unlock(PASSWORD).is_err());
        let review = prepare(&f.state, &f.credentials).unlock(PASSWORD).unwrap();
        let id = review.review_id();
        let mut damaged = bytes;
        let n = damaged.len();
        damaged[n - 1] ^= 1;
        std::fs::write(&f.sealed, &damaged).unwrap();
        assert!(
            review
                .restore(&f.state, &f.credentials, f.id, &f.sealed, id)
                .is_err()
        );
        assert!(prepare(&f.state, &f.credentials).unlock(PASSWORD).is_err());
    }

    #[test]
    fn sealed_memory_stale_review_source_editor_and_session_generation_never_write() {
        let mut f = fixture();
        let review = MemoryDraftSealReview::prepare(&f.state, &f.credentials, &f.form()).unwrap();
        let id = review.review_id();
        let artifact = review.encrypt(PASSWORD).unwrap();
        let changed = MemoryDraftSealForm {
            origin: &f.origin,
            edited: "Changed editor draft",
            destination: &f.sealed,
        };
        assert!(
            artifact
                .commit(&f.state, &f.credentials, &changed, id)
                .is_err()
        );
        assert!(!f.sealed.exists());
        let review = MemoryDraftSealReview::prepare(&f.state, &f.credentials, &f.form()).unwrap();
        let artifact = review.encrypt(PASSWORD).unwrap();
        let id = artifact.review_id();
        f.credentials
            .set(f.id, "rotated synthetic token".into())
            .unwrap();
        f.credentials.set(f.id, TOKEN.into()).unwrap();
        assert!(
            artifact
                .commit(&f.state, &f.credentials, &f.form(), id)
                .is_err()
        );
        assert!(!f.sealed.exists());

        let review = MemoryDraftSealReview::prepare(&f.state, &f.credentials, &f.form()).unwrap();
        let id = review.review_id();
        let artifact = review.encrypt(PASSWORD).unwrap();
        let before = std::fs::read(&f.source).unwrap();
        std::fs::write(&f.source, b"Changed source bytes").unwrap();
        assert!(
            artifact
                .commit(&f.state, &f.credentials, &f.form(), id)
                .is_err()
        );
        assert!(!f.sealed.exists());
        std::fs::write(&f.source, &before).unwrap();
        f.seal();
        let plan =
            MemoryDraftUnlockPlan::prepare(&f.state, &f.credentials, f.id, &f.sealed).unwrap();
        let unlocked = plan.unlock(PASSWORD).unwrap();
        let id = unlocked.review_id();
        std::fs::write(&f.source, b"Changed source revision").unwrap();
        assert!(
            unlocked
                .restore(&f.state, &f.credentials, f.id, &f.sealed, id)
                .is_err()
        );
        std::fs::write(&f.source, &before).unwrap();
        let plan =
            MemoryDraftUnlockPlan::prepare(&f.state, &f.credentials, f.id, &f.sealed).unwrap();
        let unlocked = plan.unlock(PASSWORD).unwrap();
        let id = unlocked.review_id();
        f.credentials.set(f.id, "rotated".into()).unwrap();
        f.credentials.set(f.id, TOKEN.into()).unwrap();
        assert!(
            unlocked
                .restore(&f.state, &f.credentials, f.id, &f.sealed, id)
                .is_err()
        );
    }
}
