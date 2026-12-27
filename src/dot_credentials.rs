//! Explicit, local import of a single manually supplied Dot credential record.
//! Access-token and workspace field names are adapted from BotArk's MIT-licensed
//! `src/main/dot/dotAuth.ts` (`DotStoredAccount` and `pickRecord`). Unlike that
//! importer, this intentionally accepts only an unambiguous minimal record. It
//! does not look up browser data, decode JWT claims, use refresh credentials,
//! infer a workspace/proxy, make network requests, or save secrets to snapshots.
//! The caller owns the UI approval and must fence active/live account operations
//! before applying the import.
use crate::{Account, Credentials, Error, Provider, Result};
use serde::{Deserialize, Deserializer, de};
use std::{
    fmt,
    fs::File,
    io::Read,
    path::{Component, Path},
};
use zeroize::Zeroizing;

/// The maximum size of user-provided JSON, before parsing (64 KiB).
pub const MAX_DOT_CREDENTIAL_JSON: usize = 64 * 1024;
const MAX_DOT_ACCESS_TOKEN: usize = 16384;

// Deserialize straight into zeroizing storage; never use a Debug/Serialize
// derived secret record or a serde_json::Value tree for the access token.
struct Secret(Zeroizing<String>);

impl<'de> Deserialize<'de> for Secret {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct SecretVisitor;
        impl<'de> de::Visitor<'de> for SecretVisitor {
            type Value = Secret;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("an access-token string")
            }

            fn visit_str<E: de::Error>(self, value: &str) -> std::result::Result<Secret, E> {
                Ok(Secret(Zeroizing::new(value.to_owned())))
            }

            fn visit_string<E: de::Error>(self, value: String) -> std::result::Result<Secret, E> {
                Ok(Secret(Zeroizing::new(value)))
            }
        }
        deserializer.deserialize_string(SecretVisitor)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ManualRecord {
    #[serde(rename = "accessToken", alias = "access_token")]
    access_token: Secret,
    #[serde(
        default,
        rename = "chatgptAccountId",
        alias = "chatgpt_account_id",
        alias = "account_id"
    )]
    workspace_id: Option<String>,
}

/// A non-cloneable, one-use import preview, pinned to an exact local account.
/// Nothing about it proves an access token is current or valid on the server.
pub struct CredentialImport {
    account: Account,
    access_token: Zeroizing<String>,
}

impl fmt::Debug for CredentialImport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CredentialImport { access_token: [REDACTED], .. }")
    }
}

impl CredentialImport {
    /// Parse a manually pasted, single top-level JSON object; the caller retains
    /// ownership of the original buffer and should clear/zeroize it after use.
    /// Supported keys: accessToken (or access_token), and optional
    /// chatgptAccountId (or chatgpt_account_id/account_id). Other fields,
    /// duplicate aliases, collections and nested credential bundles are rejected.
    pub fn prepare(account: &Account, json: &[u8]) -> Result<Self> {
        validate_account(account)?;
        if json.len() > MAX_DOT_CREDENTIAL_JSON {
            return Err(Error::Limit);
        }
        let record: ManualRecord =
            serde_json::from_slice(json).map_err(|_| Error::Invalid("Dot credential JSON"))?;
        let Secret(access_token) = record.access_token;
        validate_access_token(&access_token)?;

        if let Some(workspace) = record.workspace_id.as_deref()
            && (!workspace.is_ascii() || !crate::dot::valid_id(workspace))
        {
            return Err(Error::Invalid("Dot credential workspace ID"));
        }
        // No implicit selection or mutation of the workspace route. If one
        // is explicitly configured, the record must name exactly that workspace
        // (and omission is only accepted for a default/None workspace).
        if record.workspace_id.as_deref() != account.dot_account_id.as_deref() {
            return Err(Error::Conflict);
        }

        Ok(Self {
            account: account.clone(),
            access_token,
        })
    }

    /// A single manually supplied raw access token, pinned to the explicit
    /// account. This verifies only the bearer syntax, never the provider.
    pub fn prepare_access_token(account: &Account, raw: &[u8]) -> Result<Self> {
        validate_account(account)?;
        if raw.len() > MAX_DOT_ACCESS_TOKEN {
            return Err(Error::Limit);
        }
        let token = std::str::from_utf8(raw).map_err(|_| Error::Invalid("Dot access token"))?;
        validate_access_token(token)?;
        Ok(Self {
            account: account.clone(),
            access_token: Zeroizing::new(token.to_owned()),
        })
    }

    /// A bounded manually supplied input (e.g. explicit stdin). The caller
    /// must present/import the selected target account for explicit approval.
    /// Allocated JSON/token buffers owned by this module are zeroizing; parser
    /// internals and caller-owned input are not guaranteed to be erased.
    pub fn prepare_reader(account: &Account, reader: impl Read) -> Result<Self> {
        validate_account(account)?;
        let mut bytes = Zeroizing::new(Vec::with_capacity(MAX_DOT_CREDENTIAL_JSON + 1));
        reader
            .take((MAX_DOT_CREDENTIAL_JSON + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|_| Error::Local)?;
        Self::prepare(account, &bytes)
    }

    /// Read an explicitly selected, absolute regular file. A file approval
    /// is distinct from approval to install the credential. No discovery,
    /// default paths, recursive access, symlink following, or device readers.
    pub fn prepare_file(
        account: &Account,
        path: &Path,
        explicit_file_approval: bool,
    ) -> Result<Self> {
        validate_account(account)?;
        if !explicit_file_approval {
            return Err(Error::Conflict);
        }
        if !path.is_absolute()
            || path
                .components()
                .any(|part| matches!(part, Component::ParentDir))
        {
            return Err(Error::Invalid("absolute Dot credential file path required"));
        }
        let file = open_regular_file(path)?;
        if file.metadata().map_err(|_| Error::Local)?.len() > MAX_DOT_CREDENTIAL_JSON as u64 {
            return Err(Error::Limit);
        }
        Self::prepare_reader(account, file)
    }

    /// Non-secret target data for the confirmation UI. Only the account
    /// name, ID, workspace and configured route need to be shown.
    pub fn target(&self) -> &Account {
        &self.account
    }

    /// Install only after review, with the exact account unchanged. The access
    /// token is moved directly into the session credential map, never persisted.
    /// Existing session credentials for this account are intentionally replaced
    /// by this explicit action, and their zeroizing storage is dropped.
    pub fn install(
        self,
        current: &Account,
        credentials: &mut Credentials,
        explicit_import_approval: bool,
    ) -> Result<()> {
        let mut secret = self.into_session_secret(current, explicit_import_approval)?;
        credentials.set(current.id, std::mem::take(&mut *secret))
    }

    /// Optional CLI path: use the approved secret for one explicitly requested
    /// operation, without writing credentials into the account snapshot.
    pub fn into_session_secret(
        self,
        current: &Account,
        explicit_import_approval: bool,
    ) -> Result<Zeroizing<String>> {
        if !explicit_import_approval || current != &self.account {
            return Err(Error::Conflict);
        }
        validate_account(current)?;
        Ok(self.access_token)
    }
}

fn validate_account(account: &Account) -> Result<()> {
    if account.provider != Provider::Dot {
        return Err(Error::Unsupported);
    }
    // The existing account/endpoint validators cover the fixed Dot HTTPS
    // origin, workspace ID and explicitly selected credential-free proxy.
    account.validate()?;
    Ok(())
}

fn validate_access_token(token: &str) -> Result<()> {
    // Dot uses Bearer access tokens. Check syntax, not JWT claims/signature
    // or server validity. Reject whitespace, controls, extra header fields
    // and refresh token-shaped input; never attempt conversion/refresh.
    if token.is_empty() || token.len() > MAX_DOT_ACCESS_TOKEN || token.starts_with("rt_") {
        return Err(Error::Invalid("Dot access token"));
    }
    let core = token.trim_end_matches('=');
    if core.is_empty()
        || !core.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~' | b'+' | b'/')
        })
    {
        return Err(Error::Invalid("Dot access token"));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn open_regular_file(path: &Path) -> Result<File> {
    // Same pinned-read pattern as workspace.rs: directory-descriptor walk
    // from / without following symlinks, then nonblocking open and regular
    // file validation (avoids hangs from FIFOs and prevents symlink races).
    use rustix::fs::{Mode, OFlags, open, openat};
    let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut parent = open("/", flags, Mode::empty()).map_err(|_| Error::Local)?;
    let mut names = path
        .components()
        .filter_map(|part| match part {
            Component::Normal(name) => Some(name),
            _ => None,
        })
        .peekable();
    while let Some(name) = names.next() {
        if names.peek().is_some() {
            parent = openat(&parent, name, flags, Mode::empty()).map_err(|_| Error::Local)?;
        } else {
            let fd = openat(
                &parent,
                name,
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
                Mode::empty(),
            )
            .map_err(|_| Error::Local)?;
            let file = File::from(fd);
            if !file.metadata().map_err(|_| Error::Local)?.is_file() {
                return Err(Error::Invalid("not a regular credential file"));
            }
            return Ok(file);
        }
    }
    Err(Error::Invalid("not a regular credential file"))
}

#[cfg(not(target_os = "linux"))]
fn open_regular_file(path: &Path) -> Result<File> {
    // Portable profile only claims explicit user-selected files, not
    // adversarial concurrent ancestor replacement resistance.
    if !std::fs::symlink_metadata(path)
        .map_err(|_| Error::Local)?
        .is_file()
    {
        return Err(Error::Invalid("not a regular credential file"));
    }
    let file = File::open(path).map_err(|_| Error::Local)?;
    if !file.metadata().map_err(|_| Error::Local)?.is_file() {
        return Err(Error::Invalid("not a regular credential file"));
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn dot() -> Account {
        Account::new(
            "Local fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap()
    }

    #[test]
    fn explicit_single_record_and_redacted_preview() {
        let mut account = dot();
        account.set_dot_account_id("fixture-workspace").unwrap();
        let mut credentials = Credentials::default();
        credentials.set(account.id, "old-fixture".into()).unwrap();
        let json = br#"{"accessToken":"fixture-token","chatgptAccountId":"fixture-workspace"}"#;
        let preview = CredentialImport::prepare(&account, json).unwrap();
        assert_eq!(preview.target(), &account);
        assert!(!format!("{preview:?}").contains("fixture-token"));
        assert!(!format!("{preview:?}").contains("fixture-workspace"));
        assert!(preview.install(&account, &mut credentials, false).is_err());
        assert_eq!(credentials.get(account.id).unwrap().as_str(), "old-fixture");
        CredentialImport::prepare(&account, json)
            .unwrap()
            .install(&account, &mut credentials, true)
            .unwrap();
        assert_eq!(
            credentials.get(account.id).unwrap().as_str(),
            "fixture-token"
        );

        let alias = br#"{"access_token":"another-fixture","account_id":"fixture-workspace"}"#;
        let imported = CredentialImport::prepare(&account, alias)
            .unwrap()
            .into_session_secret(&account, true)
            .unwrap();
        assert_eq!(imported.as_str(), "another-fixture");

        let default_account = dot();
        assert!(
            CredentialImport::prepare(&default_account, br#"{"accessToken":"fixture-token"}"#)
                .is_ok()
        );
    }

    #[test]
    fn invalid_or_ambiguous_fields_are_rejected_without_echo() {
        let account = dot();
        const MARKER: &str = "never-echo-secret";
        let samples: &[&[u8]] = &[
            br#"{"refreshToken":"never-echo-secret"}"#,
            br#"{"accessToken":"never-echo-secret","refreshToken":"refresh-fixture"}"#,
            br#"{"accessToken":"never-echo-secret","access_token":"another"}"#,
            br#"{"accessToken":"never-echo-secret","proxy_url":"https://example.invalid"}"#,
            br#"{"accessToken":"never-echo-secret","activeDotId":"other"}"#,
            br#"{"accessToken":"never-echo-secret","chatgptAccountId":"x","account_id":"x"}"#,
            br#"{"tokens":{"accessToken":"never-echo-secret"}}"#,
            br#"[{"accessToken":"never-echo-secret"}]"#,
            br#"{"accounts":[{"accessToken":"never-echo-secret"}]}"#,
            br#"{"accessToken":"never-echo-secret", "never-echo-secret":true}"#,
            br#"{"accessToken":"never-echo-secret"} true"#,
            br#"{"accessToken":"never-echo-secret\nInjected"}"#,
            br#"{"accessToken":"never-echo-secret:x"}"#,
            br#"{"accessToken":" never-echo-secret"}"#,
            br#"{"accessToken":"rt_never-echo-secret"}"#,
            br#"{"accessToken":null}"#,
            br#"{"accessToken":""}"#,
            br#"{"accessToken":123}"#,
        ];
        for sample in samples {
            let error = CredentialImport::prepare(&account, sample).unwrap_err();
            assert!(!format!("{error} {error:?}").contains(MARKER));
        }
        let oversize = format!(
            "{{\"accessToken\":\"{}\"}}",
            "a".repeat(MAX_DOT_ACCESS_TOKEN + 1)
        );
        assert!(CredentialImport::prepare(&account, oversize.as_bytes()).is_err());
        assert!(matches!(
            CredentialImport::prepare(&account, &vec![b' '; MAX_DOT_CREDENTIAL_JSON + 1]),
            Err(Error::Limit)
        ));
    }

    #[test]
    fn route_provider_and_stale_target_are_exact() {
        let json = br#"{"accessToken":"fixture-token"}"#;
        let mut account = dot();
        account.set_dot_account_id("fixture-workspace").unwrap();
        assert!(CredentialImport::prepare(&account, json).is_err());
        assert!(
            CredentialImport::prepare(
                &account,
                br#"{"accessToken":"fixture-token","chatgpt_account_id":"other"}"#
            )
            .is_err()
        );
        assert!(
            CredentialImport::prepare(
                &dot(),
                br#"{"accessToken":"fixture-token","account_id":"other"}"#
            )
            .is_err()
        );

        let account = dot();
        let mut other = account.clone();
        other.base_url = "https://example.invalid/backend-api".into();
        assert!(CredentialImport::prepare(&other, json).is_err());
        other.provider = Provider::Hermes;
        assert!(matches!(
            CredentialImport::prepare(&other, json),
            Err(Error::Unsupported)
        ));

        let mut credentials = Credentials::default();
        let mut changed = account.clone();
        changed.proxy = Some("http://127.0.0.1:3128/".into());
        assert!(
            CredentialImport::prepare(&account, json)
                .unwrap()
                .install(&changed, &mut credentials, true)
                .is_err()
        );
        assert!(credentials.is_empty());
        changed = account.clone();
        changed.remote_profile = Some("different".into());
        assert!(
            CredentialImport::prepare(&account, json)
                .unwrap()
                .install(&changed, &mut credentials, true)
                .is_err()
        );
        assert!(credentials.is_empty());
        changed = dot();
        assert!(
            CredentialImport::prepare(&account, json)
                .unwrap()
                .install(&changed, &mut credentials, true)
                .is_err()
        );
        assert!(credentials.is_empty());
    }

    #[test]
    fn bounded_reader_and_explicit_file() {
        let account = dot();
        assert!(matches!(
            CredentialImport::prepare_reader(
                &account,
                Cursor::new(vec![b' '; MAX_DOT_CREDENTIAL_JSON + 1])
            ),
            Err(Error::Limit)
        ));
        let dir = tempfile::tempdir().unwrap();
        // Canonicalize just the fixture dir to obtain its actual absolute path.
        let absolute = dir.path().canonicalize().unwrap();
        let file = absolute.join("credential.json");
        std::fs::write(&file, br#"{"accessToken":"file-fixture"}"#).unwrap();
        assert!(CredentialImport::prepare_file(&account, &file, false).is_err());
        let secret = CredentialImport::prepare_file(&account, &file, true)
            .unwrap()
            .into_session_secret(&account, true)
            .unwrap();
        assert_eq!(secret.as_str(), "file-fixture");
        assert!(
            CredentialImport::prepare_file(&account, Path::new("credential.json"), true).is_err()
        );
        assert!(CredentialImport::prepare_file(&account, &absolute, true).is_err());
        let large = absolute.join("large.json");
        std::fs::write(&large, vec![b' '; MAX_DOT_CREDENTIAL_JSON + 1]).unwrap();
        assert!(matches!(
            CredentialImport::prepare_file(&account, &large, true),
            Err(Error::Limit)
        ));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn file_and_ancestor_symlinks_are_rejected() {
        let account = dot();
        let dir = tempfile::tempdir().unwrap();
        let absolute = dir.path().canonicalize().unwrap();
        let folder = absolute.join("real");
        std::fs::create_dir(&folder).unwrap();
        let file = folder.join("credential.json");
        std::fs::write(&file, br#"{"accessToken":"fixture-token"}"#).unwrap();
        let link = absolute.join("link.json");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert!(CredentialImport::prepare_file(&account, &link, true).is_err());
        let dir_link = absolute.join("linked-directory");
        std::os::unix::fs::symlink(&folder, &dir_link).unwrap();
        assert!(
            CredentialImport::prepare_file(&account, &dir_link.join("credential.json"), true)
                .is_err()
        );
    }
}
