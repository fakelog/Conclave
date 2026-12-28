//! Optional, explicitly unlocked encrypted local credential vault.
//! No OS keychain migration, browser profile access or background login.
//! Format: fixed magic/version, random 16-byte salt + 24-byte XChaCha nonce,
//! authenticated ciphertext. Password, derived keys and plaintext are ephemeral.
use crate::{Credentials, Error, Id, Result};
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use std::{
    collections::BTreeMap,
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
