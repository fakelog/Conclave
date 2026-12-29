//! Optional, explicitly unlocked encrypted local credential vault.
//! No OS keychain migration, browser profile access or background login.
//! Format: fixed magic/version, random 16-byte salt + 24-byte XChaCha nonce,
//! authenticated ciphertext. Password, derived keys and plaintext are ephemeral.
use crate::{Credentials, Error, Id, Result, Store};
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;
use zeroize::Zeroizing;
const MAGIC: &[u8; 8] = b"DPOOLV01";
const HEADER: usize = 48;
const MAX_VAULT: usize = 9 * 1024 * 1024;

pub struct Vault {
    path: PathBuf,
}
impl Vault {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }
    pub fn exists(&self) -> bool {
        self.path.is_file()
    }
    /// A directory may contain independently locked workspace files that
    /// share the existing sibling vault. Hold the vault's own cooperative
    /// sidecar lock across authenticated read/merge/write, not just rename.
    /// Retain existing records whose IDs are absent from this workspace:
    /// absence is not consent to purge an encrypted credential.
    pub fn save_session(
        &self,
        password: &str,
        mut current: Credentials,
        account_ids: &BTreeSet<Id>,
    ) -> Result<()> {
        let lease = Store::new(self.path.clone()).lock()?;
        let vault = Self::new(lease.path().to_owned());
        let mut merged = match fs::symlink_metadata(&vault.path) {
            Ok(meta) if meta.is_file() => vault.open(password)?,
            Ok(_) => return Err(Error::Local),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Credentials::default(),
            Err(_) => return Err(Error::Local),
        };
        // Never introduce orphaned session values; do not silently delete
        // any previously stored record (including an older workspace).
        current.retain_accounts(account_ids);
        merged.merge(current);
        vault.save(password, &merged)
    }
    /// Only the selected workspace's exact account IDs become available to
    /// the session; other encrypted records stay local and untouched.
    pub fn open_session(&self, password: &str, account_ids: &BTreeSet<Id>) -> Result<Credentials> {
        let lease = Store::new(self.path.clone()).lock()?;
        let vault = Self::new(lease.path().to_owned());
        let mut loaded = vault.open(password)?;
        loaded.retain_accounts(account_ids);
        Ok(loaded)
    }
    pub(crate) fn key(password: &str, salt: &[u8]) -> Result<Zeroizing<[u8; 32]>> {
        if password.chars().count() < 12 || password.len() > 1024 {
            return Err(Error::Invalid(
                "vault passphrase must contain at least 12 characters",
            ));
        }
        let mut key = Zeroizing::new([0u8; 32]);
        let params = Params::new(65536, 3, 1, Some(32)).map_err(|_| Error::Local)?;
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
            .hash_password_into(password.as_bytes(), salt, &mut *key)
            .map_err(|_| Error::Local)?;
        Ok(key)
    }
    pub fn save(&self, password: &str, credentials: &Credentials) -> Result<()> {
        if credentials.len() > 512 {
            return Err(Error::Limit);
        }
        let input: BTreeMap<Id, &str> = credentials
            .0
            .iter()
            .map(|(id, s)| (*id, s.as_str()))
            .collect();
        let plain = Zeroizing::new(serde_json::to_vec(&input).map_err(|_| Error::Local)?);
        if plain.len() > MAX_VAULT - HEADER - 16 {
            return Err(Error::Limit);
        }
        let mut header = [0u8; HEADER];
        header[..8].copy_from_slice(MAGIC);
        getrandom::fill(&mut header[8..]).map_err(|_| Error::Local)?;
        let key = Self::key(password, &header[8..24])?;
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
        let mut bytes = header.to_vec();
        bytes.extend_from_slice(&encrypted);
        atomic_write(&self.path, &bytes)
    }
    pub fn open(&self, password: &str) -> Result<Credentials> {
        let meta = fs::symlink_metadata(&self.path).map_err(|_| Error::Local)?;
        if !meta.is_file() || meta.len() as usize > MAX_VAULT || meta.len() < (HEADER + 16) as u64 {
            return Err(Error::Local);
        }
        let f = fs::File::open(&self.path).map_err(|_| Error::Local)?;
        let mut bytes = Vec::new();
        f.take((MAX_VAULT + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|_| Error::Local)?;
        if bytes.len() > MAX_VAULT || bytes.len() < HEADER + 16 || &bytes[..8] != MAGIC {
            return Err(Error::Local);
        }
        let key = Self::key(password, &bytes[8..24])?;
        let cipher = XChaCha20Poly1305::new((&*key).into());
        let plain = Zeroizing::new(
            cipher
                .decrypt(
                    XNonce::from_slice(&bytes[24..48]),
                    Payload {
                        msg: &bytes[48..],
                        aad: &bytes[..48],
                    },
                )
                .map_err(|_| Error::Invalid("wrong vault passphrase or damaged vault"))?,
        );
        let map: BTreeMap<Id, String> = serde_json::from_slice(&plain).map_err(|_| Error::Local)?;
        if map.len() > 512 {
            return Err(Error::Limit);
        }
        let mut credentials = Credentials::default();
        for (id, value) in map {
            credentials.set(id, value)?;
        }
        Ok(credentials)
    }
}
fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent).map_err(|_| Error::Local)?;
    let tmp = parent.join(format!(".vault-{}.tmp", Uuid::new_v4()));
    let result = (|| {
        let mut opts = OpenOptions::new();
        opts.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp).map_err(|_| Error::Local)?;
        f.write_all(bytes)
            .and_then(|_| f.sync_all())
            .map_err(|_| Error::Local)?;
        drop(f);
        fs::rename(&tmp, path).map_err(|_| Error::Local)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn encryption_roundtrip_wrong_password_and_tampering() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("vault.bin");
        let v = Vault::new(file.clone());
        let mut c = Credentials::default();
        let id = Uuid::new_v4();
        c.set(id, "dummy-test-value".into()).unwrap();
        v.save("an example vault passphrase", &c).unwrap();
        let first = fs::read(&file).unwrap();
        assert!(
            !first
                .windows("dummy-test-value".len())
                .any(|b| b == b"dummy-test-value")
        );
        assert_eq!(
            v.open("an example vault passphrase")
                .unwrap()
                .get(id)
                .unwrap()
                .as_str(),
            "dummy-test-value"
        );
        assert!(v.open("different passphrase").is_err());
        v.save("an example vault passphrase", &c).unwrap();
        let mut b = fs::read(&file).unwrap();
        assert_ne!(first, b);
        let n = b.len();
        b[n - 1] ^= 1;
        fs::write(&file, b).unwrap();
        assert!(v.open("an example vault passphrase").is_err());
    }
}

#[cfg(test)]
mod workspace_session_tests {
    use super::*;
    use crate::{Account, Provider, Snapshot};

    const PASS: &str = "synthetic-local-vault-passphrase";

    fn workspace(path: PathBuf, name: &str) -> (Store, Id, Credentials) {
        let store = Store::new(path).lock().unwrap();
        let mut state = Snapshot::default();
        let account = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        let id = account.id;
        state.add_account(account).unwrap();
        store.save(&state).unwrap();
        let mut keys = Credentials::default();
        keys.set(id, format!("synthetic-workspace-{name}")).unwrap();
        (store, id, keys)
    }

    #[test]
    fn independent_workspace_saves_preserve_encrypted_records_and_unlock_scope() {
        let dir = tempfile::tempdir().unwrap();
        let (a_store, a, a_keys) = workspace(dir.path().join("workspace.json"), "A");
        let (b_store, b, mut b_keys) = workspace(dir.path().join("second.json"), "B");
        let path = a_store.path().with_file_name("credentials.vault");
        assert_eq!(path, b_store.path().with_file_name("credentials.vault"));
        let a_vault = Vault::new(path.clone());
        let b_vault = Vault::new(b_store.path().with_file_name("credentials.vault"));
        let a_ids = BTreeSet::from([a]);
        let b_ids = BTreeSet::from([b]);
        // Two valid workspace stores hold simultaneous locks. Each save
        // authenticates and modifies the same historical file, without
        // renaming/migrating it or silently pruning unrelated entries.
        a_vault.save_session(PASS, a_keys.clone(), &a_ids).unwrap();
        let before = fs::read(&path).unwrap();
        assert!(a_vault.open_session(PASS, &b_ids).unwrap().is_empty());
        let orphan = Id::new_v4();
        b_keys
            .set(orphan, "synthetic-unowned-value".into())
            .unwrap();
        b_vault.save_session(PASS, b_keys.clone(), &b_ids).unwrap();
        assert_ne!(fs::read(&path).unwrap(), before);
        let assert_local = |vault: &Vault, ids: &BTreeSet<Id>, id: Id, value: &str| {
            let local = vault.open_session(PASS, ids).unwrap();
            assert_eq!(local.len(), 1);
            assert_eq!(local.get(id).unwrap().as_str(), value);
        };
        assert_local(&a_vault, &a_ids, a, "synthetic-workspace-A");
        assert_local(&b_vault, &b_ids, b, "synthetic-workspace-B");
        assert!(!a_vault.open(PASS).unwrap().contains(orphan));
        // Simulate another explicit local save after a local account was
        // removed from this workspace: absence cannot select a vault purge.
        a_vault
            .save_session(PASS, Credentials::default(), &BTreeSet::new())
            .unwrap();
        assert!(
            a_vault
                .open_session(PASS, &BTreeSet::new())
                .unwrap()
                .is_empty()
        );
        assert_local(&a_vault, &a_ids, a, "synthetic-workspace-A");
        let mut updated = a_keys;
        updated
            .set(a, "synthetic-workspace-A-updated".into())
            .unwrap();
        a_vault.save_session(PASS, updated, &a_ids).unwrap();
        assert_local(&a_vault, &a_ids, a, "synthetic-workspace-A-updated");
        assert_local(&b_vault, &b_ids, b, "synthetic-workspace-B");
        assert_eq!(a_store.load().unwrap().accounts[0].id, a);
        assert_eq!(b_store.load().unwrap().accounts[0].id, b);
    }

    #[test]
    fn vault_session_lock_contention_and_wrong_password_leave_bytes_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let (store, id, keys) = workspace(dir.path().join("workspace.json"), "A");
        let path = store.path().with_file_name("credentials.vault");
        let vault = Vault::new(path.clone());
        let ids = BTreeSet::from([id]);
        vault.save_session(PASS, keys.clone(), &ids).unwrap();
        let before = fs::read(&path).unwrap();
        let held = Store::new(path.clone()).lock().unwrap();
        assert!(matches!(
            vault.save_session(PASS, keys.clone(), &ids),
            Err(Error::WorkspaceLocked)
        ));
        assert!(matches!(
            vault.open_session(PASS, &ids),
            Err(Error::WorkspaceLocked)
        ));
        assert_eq!(fs::read(&path).unwrap(), before);
        drop(held);
        assert!(
            vault
                .save_session("synthetic-wrong-vault-passphrase", keys.clone(), &ids)
                .is_err()
        );
        assert!(
            vault
                .open_session("synthetic-wrong-vault-passphrase", &ids)
                .is_err()
        );
        assert_eq!(fs::read(&path).unwrap(), before);
        // The ordinary workspace lease remains held and distinct.
        assert!(matches!(
            Store::new(store.path().to_owned()).lock(),
            Err(Error::WorkspaceLocked)
        ));
        vault.save_session(PASS, keys, &ids).unwrap();
        assert_eq!(vault.open_session(PASS, &ids).unwrap().len(), 1);
    }

    #[test]
    fn merged_vault_cap_fails_without_pruning_or_replacement() {
        let dir = tempfile::tempdir().unwrap();
        let (store, id, keys) = workspace(dir.path().join("workspace.json"), "new");
        let path = store.path().with_file_name("credentials.vault");
        let vault = Vault::new(path.clone());
        let mut old = Credentials::default();
        let mut old_ids = BTreeSet::new();
        for i in 0..512 {
            let old_id = Id::new_v4();
            old_ids.insert(old_id);
            old.set(old_id, format!("synthetic-other-{i}")).unwrap();
        }
        vault.save(PASS, &old).unwrap();
        let before = fs::read(&path).unwrap();
        assert!(matches!(
            vault.save_session(PASS, keys, &BTreeSet::from([id])),
            Err(Error::Limit)
        ));
        assert_eq!(fs::read(&path).unwrap(), before);
        assert_eq!(vault.open_session(PASS, &old_ids).unwrap().len(), 512);
        assert!(
            vault
                .open_session(PASS, &BTreeSet::from([id]))
                .unwrap()
                .is_empty()
        );
    }

    #[cfg(unix)]
    #[test]
    fn vault_session_rejects_symlink_existing_vault_or_lock() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let (store, id, keys) = workspace(dir.path().join("workspace.json"), "A");
        let path = store.path().with_file_name("credentials.vault");
        let target = dir.path().join("existing.vault");
        Vault::new(target.clone()).save(PASS, &keys).unwrap();
        let bytes = fs::read(&target).unwrap();
        symlink(&target, &path).unwrap();
        let vault = Vault::new(path.clone());
        let ids = BTreeSet::from([id]);
        assert!(vault.save_session(PASS, keys.clone(), &ids).is_err());
        assert!(vault.open_session(PASS, &ids).is_err());
        assert!(
            fs::symlink_metadata(&path)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(fs::read(&target).unwrap(), bytes);
        fs::remove_file(&path).unwrap();
        let sidecar = dir.path().join("credentials.vault.dotpool-lock");
        symlink(&target, &sidecar).unwrap();
        assert!(vault.save_session(PASS, keys, &ids).is_err());
        assert!(vault.open_session(PASS, &ids).is_err());
        assert!(!path.exists());
        assert!(
            fs::symlink_metadata(sidecar)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(fs::read(target).unwrap(), bytes);
    }
}
