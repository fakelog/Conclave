//! Explicit, local import of a single manually supplied Dot credential record.
//! Access-token and workspace field names are adapted from BotArk's MIT-licensed
//! `src/main/dot/dotAuth.ts` (`DotStoredAccount` and `pickRecord`). Unlike that
//! importer, the minimal record stays strict. A separate pasted-session parser
//! supports only an explicit workspace, discards unrelated metadata, and
//! checks token identity hints for conflicts without using them as proof.
//! Neither parser looks up browser data, uses refresh credentials, infers a
//! workspace/proxy, makes network requests, or saves secrets to snapshots.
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

// Session record metadata is never placed in a serde_json::Value or a
// retained user/account model. A bounded visitor discards scalar values and
// nested metadata while rejecting duplicate keys and credential/routing
// aliases. Hash keys only for local duplicate detection; never export them.
const MAX_METADATA_FIELDS: usize = 128;
const MAX_METADATA_DEPTH: usize = 8;
type KeySet = std::collections::BTreeSet<[u8; 32]>;

fn unique_key<E: de::Error>(seen: &mut KeySet, key: &str) -> std::result::Result<(), E> {
    if key.is_empty()
        || key.len() > 128
        || !key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        || seen.len() >= MAX_METADATA_FIELDS
    {
        return Err(E::custom("invalid session metadata key"));
    }
    let hash: [u8; 32] = ring::digest::digest(&ring::digest::SHA256, key.as_bytes())
        .as_ref()
        .try_into()
        .map_err(|_| E::custom("invalid metadata key"))?;
    if !seen.insert(hash) {
        return Err(E::custom("duplicate session metadata key"));
    }
    Ok(())
}

fn normalized_key(key: &str) -> String {
    key.bytes()
        .filter(|b| b.is_ascii_alphanumeric())
        .map(|b| b.to_ascii_lowercase() as char)
        .collect()
}
fn metadata_key<E: de::Error>(key: &str) -> std::result::Result<(), E> {
    let normalized = Zeroizing::new(normalized_key(key));
    if [
        "token",
        "credential",
        "secret",
        "password",
        "cookie",
        "authorization",
        "apikey",
        "bearer",
    ]
    .iter()
    .any(|name| normalized.contains(*name))
        || matches!(
            normalized.as_str(),
            "account"
                | "accounts"
                | "accountid"
                | "chatgptaccountid"
                | "workspace"
                | "workspaces"
                | "workspaceid"
                | "proxy"
                | "proxyurl"
                | "session"
                | "sessions"
        )
    {
        return Err(E::custom("unsupported session metadata key"));
    }
    Ok(())
}

struct DiscardedValue {
    depth: usize,
}
impl<'de> de::DeserializeSeed<'de> for DiscardedValue {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> std::result::Result<(), D::Error> {
        if self.depth > MAX_METADATA_DEPTH {
            return Err(de::Error::custom("session metadata depth"));
        }
        deserializer.deserialize_any(self)
    }
}
impl<'de> de::Visitor<'de> for DiscardedValue {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("bounded session metadata")
    }
    fn visit_bool<E: de::Error>(self, _: bool) -> std::result::Result<(), E> {
        Ok(())
    }
    fn visit_i64<E: de::Error>(self, _: i64) -> std::result::Result<(), E> {
        Ok(())
    }
    fn visit_u64<E: de::Error>(self, _: u64) -> std::result::Result<(), E> {
        Ok(())
    }
    fn visit_f64<E: de::Error>(self, _: f64) -> std::result::Result<(), E> {
        Ok(())
    }
    fn visit_str<E: de::Error>(self, _: &str) -> std::result::Result<(), E> {
        Ok(())
    }
    fn visit_string<E: de::Error>(self, value: String) -> std::result::Result<(), E> {
        drop(Zeroizing::new(value));
        Ok(())
    }
    fn visit_unit<E: de::Error>(self) -> std::result::Result<(), E> {
        Ok(())
    }
    fn visit_none<E: de::Error>(self) -> std::result::Result<(), E> {
        Ok(())
    }
    fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> std::result::Result<(), A::Error> {
        let mut count = 0usize;
        while seq
            .next_element_seed(DiscardedValue {
                depth: self.depth + 1,
            })?
            .is_some()
        {
            count += 1;
            if count > MAX_METADATA_FIELDS {
                return Err(de::Error::custom("session metadata list limit"));
            }
        }
        Ok(())
    }
    fn visit_map<A: de::MapAccess<'de>>(self, map: A) -> std::result::Result<(), A::Error> {
        discard_metadata_map(map, self.depth)
    }
}
fn discard_metadata_map<'de, A: de::MapAccess<'de>>(
    mut map: A,
    depth: usize,
) -> std::result::Result<(), A::Error> {
    let mut seen = KeySet::new();
    while let Some(key) = map.next_key::<String>()? {
        let key = Zeroizing::new(key);
        unique_key(&mut seen, &key)?;
        metadata_key(&key)?;
        map.next_value_seed(DiscardedValue { depth: depth + 1 })?;
    }
    Ok(())
}
struct SessionAccount {
    id: Secret,
}
impl<'de> Deserialize<'de> for SessionAccount {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct AccountVisitor;
        impl<'de> de::Visitor<'de> for AccountVisitor {
            type Value = SessionAccount;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("single session account object")
            }
            fn visit_map<A: de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<Self::Value, A::Error> {
                let mut id = None;
                let mut seen = KeySet::new();
                while let Some(key) = map.next_key::<String>()? {
                    let key = Zeroizing::new(key);
                    unique_key(&mut seen, &key)?;
                    match key.as_str() {
                        "id" => id = Some(map.next_value::<Secret>()?),
                        "planType" => {
                            map.next_value_seed(DiscardedValue { depth: 1 })?;
                        }
                        _ => {
                            if normalized_key(&key) == "id" || normalized_key(&key) == "plantype" {
                                return Err(de::Error::custom("ambiguous session account field"));
                            }
                            metadata_key(&key)?;
                            map.next_value_seed(DiscardedValue { depth: 1 })?;
                        }
                    }
                }
                Ok(SessionAccount {
                    id: id.ok_or_else(|| de::Error::custom("session account id required"))?,
                })
            }
        }
        deserializer.deserialize_map(AccountVisitor)
    }
}

/// Single pasted session: retain only the exact accessToken and account.id.
/// Other ordinary metadata is streamed into the bounded discard visitor;
/// credential/routing keys and duplicates remain errors at every depth.
struct PastedSessionRecord {
    access_token: Secret,
    account: SessionAccount,
}
impl<'de> Deserialize<'de> for PastedSessionRecord {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct SessionVisitor;
        impl<'de> de::Visitor<'de> for SessionVisitor {
            type Value = PastedSessionRecord;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("single session object")
            }
            fn visit_map<A: de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<Self::Value, A::Error> {
                let mut access_token = None;
                let mut account = None;
                let mut seen = KeySet::new();
                while let Some(key) = map.next_key::<String>()? {
                    let key = Zeroizing::new(key);
                    unique_key(&mut seen, &key)?;
                    match key.as_str() {
                        "accessToken" => access_token = Some(map.next_value::<Secret>()?),
                        "account" => account = Some(map.next_value::<SessionAccount>()?),
                        _ => {
                            metadata_key(&key)?;
                            map.next_value_seed(DiscardedValue { depth: 1 })?;
                        }
                    }
                }
                Ok(PastedSessionRecord {
                    access_token: access_token
                        .ok_or_else(|| de::Error::custom("session access token required"))?,
                    account: account
                        .ok_or_else(|| de::Error::custom("session account required"))?,
                })
            }
        }
        deserializer.deserialize_map(SessionVisitor)
    }
}

/// Classify a bounded JSON object's *top-level* account marker only.
/// All values are discarded here; the selected strict parser runs once next.
/// Duplicate/malformed objects never reach a different parser.
pub(crate) fn json_is_session_record(json: &[u8]) -> Result<bool> {
    Ok(credential_json_shape(json)?.session)
}

#[derive(Default)]
struct CredentialJsonShape {
    session: bool,
    canonical_workspace: bool,
}
// Classify only serde_json's public error category. Never render its error
// message: it may quote a user-supplied field name or value.
fn redacted_json_error(error: serde_json::Error, schema: &'static str) -> Error {
    use serde_json::error::Category;
    match error.classify() {
        Category::Data => Error::Invalid(schema),
        Category::Syntax | Category::Eof | Category::Io => Error::Invalid("malformed Dot JSON"),
    }
}

fn credential_json_shape(json: &[u8]) -> Result<CredentialJsonShape> {
    if json.len() > MAX_DOT_CREDENTIAL_JSON {
        return Err(Error::Limit);
    }
    struct Shape;
    impl<'de> de::Visitor<'de> for Shape {
        type Value = CredentialJsonShape;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("single credential object")
        }
        fn visit_map<A: de::MapAccess<'de>>(
            self,
            mut map: A,
        ) -> std::result::Result<CredentialJsonShape, A::Error> {
            let mut seen = KeySet::new();
            let mut shape = CredentialJsonShape::default();
            while let Some(key) = map.next_key::<String>()? {
                let key = Zeroizing::new(key);
                unique_key(&mut seen, &key)?;
                shape.session |= key.as_str() == "account";
                shape.canonical_workspace |= key.as_str() == "chatgpt_account_id";
                map.next_value::<de::IgnoredAny>()?;
            }
            Ok(shape)
        }
    }
    let mut deserializer = serde_json::Deserializer::from_slice(json);
    let shape = deserializer
        .deserialize_map(Shape)
        .map_err(|error| redacted_json_error(error, "Dot credential JSON"))?;
    deserializer
        .end()
        .map_err(|error| redacted_json_error(error, "Dot credential JSON"))?;
    Ok(shape)
}

/// Preserve the meaning of explicit clipboard text before a single-line
/// masked UI input can silently strip tabs or map line breaks to spaces.
/// This is not credential approval or an import. The original strict
/// destination/parser checks still run on explicit Review.
pub fn normalize_single_line_dot_credential_paste(
    raw: &str,
    whole_field: bool,
) -> Result<Zeroizing<String>> {
    if raw.len() > MAX_DOT_CREDENTIAL_JSON {
        return Err(Error::Limit);
    }
    if !raw.contains(['\r', '\n', '\t']) {
        return Ok(Zeroizing::new(raw.to_owned()));
    }
    if !whole_field {
        return Err(Error::Invalid(
            "replace entire credential before multiline paste",
        ));
    }
    let trimmed = raw.trim_matches(|c: char| c.is_ascii_whitespace());
    if trimmed.starts_with('{') {
        // Only normalize whitespace in an already valid, bounded object.
        // Literal tabs/newlines inside JSON strings are invalid in the
        // original and must not become valid by the input's transformation.
        json_is_session_record(raw.as_bytes())?;
        return Ok(Zeroizing::new(raw.replace(['\r', '\n', '\t'], " ")));
    }
    if trimmed.contains(['\r', '\n', '\t']) {
        return Err(Error::Invalid(
            "embedded whitespace in raw credential paste",
        ));
    }
    // Outer ASCII whitespace alone is harmless in the pasted raw envelope.
    Ok(Zeroizing::new(trimmed.to_owned()))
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
        Self::prepare_minimal_candidate(account, json, false)
    }

    /// A new unbound local account may review an explicitly supplied
    /// workspace in a minimal JSON record, just as with session JSON.
    /// No existing account, workspace or credential map is mutated.
    pub(crate) fn prepare_new_minimal_candidate(account: &Account, json: &[u8]) -> Result<Self> {
        if account.remote_profile.is_some()
            || account.remote_room.is_some()
            || account.local_session.is_some()
        {
            return Err(Error::Conflict);
        }
        Self::prepare_minimal_candidate(account, json, true)
    }

    fn prepare_minimal_candidate(
        account: &Account,
        json: &[u8],
        allow_new_candidate: bool,
    ) -> Result<Self> {
        validate_account(account)?;
        if json.len() > MAX_DOT_CREDENTIAL_JSON {
            return Err(Error::Limit);
        }
        if json.iter().copied().find(|b| !b.is_ascii_whitespace()) != Some(b'{') {
            return Err(Error::Invalid("Dot credential JSON"));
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
        // An existing or explicitly configured route must match exactly.
        // Only the separate new-account review may show an explicit JSON
        // workspace as a candidate; never infer a route from a JWT hint.
        let mut candidate = account.clone();
        match (
            account.dot_account_id.as_deref(),
            record.workspace_id.as_deref(),
        ) {
            (current, requested) if current == requested => {}
            (None, Some(requested)) if allow_new_candidate => {
                // Preserve existing aliases for explicitly configured
                // workspaces only. The new candidate is grounded in the
                // exact canonical key used by BotArk's tested import.
                if !credential_json_shape(json)?.canonical_workspace {
                    return Err(Error::Conflict);
                }
                candidate.set_dot_account_id(requested)?
            }
            _ => return Err(Error::Conflict),
        }
        crate::dot_room_proof::check_account_hint(&candidate, &access_token)?;

        Ok(Self {
            account: candidate,
            access_token,
        })
    }

    /// Separate, explicitly pasted ChatGPT session JSON. No reader/file
    /// convenience or automatic probing. The workspace must already be
    /// configured and match the single account.id exactly. User and account
    /// metadata, expiry strings and plans never enter this preview.
    pub fn prepare_session_record(account: &Account, json: &[u8]) -> Result<Self> {
        validate_account(account)?;
        if account.dot_account_id.is_none() {
            return Err(Error::Invalid(
                "select matching workspace before session JSON import",
            ));
        }
        Self::prepare_session_candidate(account, json, false)
    }

    /// Only a new, unbound local account can present account.id from a pasted
    /// session as a candidate destination. The caller owns a separate explicit
    /// creation review; the borrowed account and live state are not modified.
    pub(crate) fn prepare_new_session_candidate(account: &Account, json: &[u8]) -> Result<Self> {
        validate_account(account)?;
        if account.remote_profile.is_some()
            || account.remote_room.is_some()
            || account.local_session.is_some()
        {
            return Err(Error::Conflict);
        }
        Self::prepare_session_candidate(account, json, true)
    }

    fn prepare_session_candidate(
        account: &Account,
        json: &[u8],
        allow_new_candidate: bool,
    ) -> Result<Self> {
        if json.len() > MAX_DOT_CREDENTIAL_JSON {
            return Err(Error::Limit);
        }
        if json.iter().copied().find(|b| !b.is_ascii_whitespace()) != Some(b'{') {
            return Err(Error::Invalid("Dot session JSON"));
        }
        let record: PastedSessionRecord = serde_json::from_slice(json)
            .map_err(|error| redacted_json_error(error, "Dot session JSON"))?;
        let Secret(access_token) = record.access_token;
        let Secret(workspace) = record.account.id;
        validate_access_token(&access_token)?;
        if !workspace.is_ascii() || !crate::dot::valid_id(&workspace) {
            return Err(Error::Invalid("Dot credential workspace ID"));
        }
        let mut candidate = account.clone();
        match candidate.dot_account_id.as_deref() {
            Some(configured) if configured == workspace.as_str() => {}
            None if allow_new_candidate => candidate.set_dot_account_id(&workspace)?,
            _ => return Err(Error::Conflict),
        }
        // Unverified JWT hints may reject a known conflict, never establish
        // identity or choose a route. Candidate metadata is not live state.
        crate::dot_room_proof::check_account_hint(&candidate, &access_token)?;
        Ok(Self {
            account: candidate,
            access_token,
        })
    }

    /// A single manually supplied raw access token, pinned to the explicit
    /// account. Check bearer syntax and reject conflicting unverified local
    /// identity hints; never verify provider authentication or infer a route.
    pub fn prepare_access_token(account: &Account, raw: &[u8]) -> Result<Self> {
        validate_account(account)?;
        if raw.len() > MAX_DOT_ACCESS_TOKEN {
            return Err(Error::Limit);
        }
        let token = std::str::from_utf8(raw).map_err(|_| Error::Invalid("Dot access token"))?;
        validate_access_token(token)?;
        crate::dot_room_proof::check_account_hint(account, token)?;
        Ok(Self {
            account: account.clone(),
            access_token: Zeroizing::new(token.to_owned()),
        })
    }

    /// Only an explicit, single-field paste may have a harmless outer
    /// whitespace / one Bearer envelope. Borrow the exact slice, never search
    /// arbitrary text for tokens or normalize JSON credential values.
    pub(crate) fn prepare_pasted_access_token(account: &Account, raw: &[u8]) -> Result<Self> {
        // Bound the original input before trimming, allowing only a small
        // envelope above the original individual access-token limit.
        if raw.len() > MAX_DOT_ACCESS_TOKEN + 256 {
            return Err(Error::Limit);
        }
        let raw = raw.trim_ascii();
        let token = if raw
            .get(..7)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"Bearer "))
        {
            &raw[7..]
        } else {
            raw
        };
        // A bare scheme, including after a second scheme, is not a token.
        if token.eq_ignore_ascii_case(b"Bearer") {
            return Err(Error::Invalid("Dot access token"));
        }
        Self::prepare_access_token(account, token)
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
    #[test]
    fn pasted_session_only_exact_workspace_and_discarded_metadata() {
        let mut account = dot();
        account.set_dot_account_id("workspace-fixture").unwrap();
        let raw=br#"{
          "accessToken":"opaque-fixture-access",
          "user":{"id":"unrelated-user","email":"synthetic@example.invalid","name":"PRIVATE_METADATA","extra":{"record":true,"list":[1,null,{"label":"other"}]}},
          "account":{"id":"workspace-fixture","planType":"PRIVATE_PLAN","hasPaidSubscription":true},
          "expires":"2099-01-01T00:00:00Z","authProvider":"fixture","isNewUser":false
        }"#;
        assert!(CredentialImport::prepare(&account, raw).is_err());
        assert!(CredentialImport::prepare_reader(&account, Cursor::new(raw)).is_err());
        let preview = CredentialImport::prepare_session_record(&account, raw).unwrap();
        assert_eq!(preview.target(), &account);
        let debug = format!("{preview:?}");
        for marker in [
            "opaque-fixture-access",
            "PRIVATE_METADATA",
            "PRIVATE_PLAN",
            "synthetic@example.invalid",
            "workspace-fixture",
        ] {
            assert!(!debug.contains(marker));
        }
        let mut current = Credentials::default();
        current.set(account.id, "existing-fixture".into()).unwrap();
        assert!(preview.install(&account, &mut current, false).is_err());
        assert_eq!(
            current.get(account.id).unwrap().as_str(),
            "existing-fixture"
        );
        CredentialImport::prepare_session_record(&account, raw)
            .unwrap()
            .install(&account, &mut current, true)
            .unwrap();
        assert_eq!(
            current.get(account.id).unwrap().as_str(),
            "opaque-fixture-access"
        );
        assert!(current.generation(account.id).is_some());
        let err = CredentialImport::prepare_session_record(&dot(), raw).unwrap_err();
        assert!(matches!(
            err,
            Error::Invalid("select matching workspace before session JSON import")
        ));
        let mut other = dot();
        other.set_dot_account_id("other-workspace").unwrap();
        assert!(matches!(
            CredentialImport::prepare_session_record(&other, raw),
            Err(Error::Conflict)
        ));
        // Minimal manual import remains separate, including the default route.
        assert!(
            CredentialImport::prepare(&dot(), br#"{"accessToken":"opaque-fixture-access"}"#)
                .is_ok()
        );
        assert!(
            CredentialImport::prepare(
                &account,
                br#"["opaque-fixture-access","workspace-fixture"]"#
            )
            .is_err()
        );
    }

    #[test]
    fn pasted_session_streams_unrelated_metadata_without_relaxing_identity() {
        let mut account = dot();
        account.set_dot_account_id("workspace-fixture").unwrap();
        let valid = br#"{
            "accessToken":"opaque-fixture-access",
            "user":null, "expires":123, "isNewUser":"recorded",
            "account":{"id":"workspace-fixture","planType":null,"extra":[1,false]},
            "newMetadata":{"details":[null,{"label":"PRIVATE_FIXTURE"}]},
            "other":true
        }"#;
        let preview = CredentialImport::prepare_session_record(&account, valid).unwrap();
        assert_eq!(preview.target(), &account);
        assert!(!format!("{preview:?}").contains("PRIVATE_FIXTURE"));
        let new_account =
            crate::dot_account_create::NewDotAccountReview::prepare_pasted(&dot(), valid).unwrap();
        assert_eq!(
            new_account.account().dot_account_id.as_deref(),
            Some("workspace-fixture")
        );
        let mut snapshot = crate::Snapshot::default();
        snapshot.add_account(account.clone()).unwrap();
        assert!(
            crate::credential_fence::InstallSessionReview::prepare_pasted(
                &snapshot,
                &Credentials::default(),
                account.id,
                valid
            )
            .is_ok()
        );
        let mut different = dot();
        different.set_dot_account_id("different-workspace").unwrap();
        assert!(matches!(
            CredentialImport::prepare_session_record(&different, valid),
            Err(Error::Conflict)
        ));
        for rejected in [
            br#"{"account":{"id":"workspace-fixture"}}"#.as_slice(),
            br#"{"accessToken":"opaque-fixture","account":{"id":"workspace-fixture"},"Access_Token":null}"#,
            br#"{"accessToken":"opaque-fixture","account":{"id":"workspace-fixture"},"ACCOUNT":null}"#,
            br#"{"accessToken":"opaque-fixture","account":{"id":"workspace-fixture"},"metadata":{"nested":{"cookie":"PRIVATE_FIXTURE"}}}"#,
            br#"{"accessToken":"opaque-fixture","account":{"id":"workspace-fixture"},"metadata":{"workspace_id":"other"}}"#,
            br#"{"accessToken":"opaque-fixture","account":{"id":"workspace-fixture"},"metadata":{"name":1,"name":2}}"#,
        ] {
            assert!(CredentialImport::prepare_session_record(&account, rejected).is_err());
        }
    }

    #[test]
    fn pasted_session_diagnostics_classify_without_echoing_user_data() {
        let mut account = dot();
        account.set_dot_account_id("workspace-fixture").unwrap();
        let malformed = br#"{"accessToken":"PRIVATE_FIXTURE","account":{"#;
        assert!(matches!(
            CredentialImport::prepare_session_record(&account, malformed),
            Err(Error::Invalid("malformed Dot JSON"))
        ));
        assert!(matches!(
            json_is_session_record(malformed),
            Err(Error::Invalid("malformed Dot JSON"))
        ));
        let rejected: &[&[u8]] = &[
            br#"{"accessToken":"PRIVATE_FIXTURE","account":{}}"#,
            br#"{"accessToken":"PRIVATE_FIXTURE","account":{"id":10}}"#,
            br#"{"accessToken":"PRIVATE_FIXTURE","account":{"id":"workspace-fixture"},"refreshToken":"PRIVATE_FIXTURE"}"#,
        ];
        for raw in rejected {
            let err = CredentialImport::prepare_session_record(&account, raw).unwrap_err();
            assert!(matches!(err, Error::Invalid("Dot session JSON")));
            let redacted = format!("{err} {err:?}");
            assert!(!redacted.contains("PRIVATE_FIXTURE") && !redacted.contains("PRIVATE_FIELD"));
        }
        let duplicate = br#"{"accessToken":"PRIVATE_FIXTURE","accessToken":"OTHER_PRIVATE"}"#;
        let err = json_is_session_record(duplicate).unwrap_err();
        assert!(matches!(err, Error::Invalid("Dot credential JSON")));
        assert!(!format!("{err} {err:?}").contains("PRIVATE"));
    }

    #[test]
    fn pasted_session_rejects_ambiguous_schema_and_secrets_recursively() {
        let mut account = dot();
        account.set_dot_account_id("workspace-fixture").unwrap();
        let bad:&[&[u8]]=&[
            br#"["opaque-fixture",{"id":"workspace-fixture"}]"#,
            br#"[{"accessToken":"opaque-fixture","account":{"id":"workspace-fixture"}}]"#,
            br#"{"access_token":"opaque-fixture","account":{"id":"workspace-fixture"}}"#,
            br#"{"accessToken":"opaque-fixture","access_token":"other","account":{"id":"workspace-fixture"}}"#,
            br#"{"accessToken":"opaque-fixture","accessToken":"other","account":{"id":"workspace-fixture"}}"#,
            br#"{"accessToken":"opaque-fixture","account":{"id":"workspace-fixture"},"account":{"id":"workspace-fixture"}}"#,
            br#"{"accessToken":"opaque-fixture","account":[{"id":"workspace-fixture"}]}"#,
            br#"{"accessToken":"opaque-fixture","accounts":[{"id":"workspace-fixture"}]}"#,
            br#"{"accessToken":"opaque-fixture","account":{"id":"workspace-fixture","id":"workspace-fixture"}}"#,
            br#"{"accessToken":"opaque-fixture","account":{"id":"workspace-fixture","ID":"workspace-fixture"}}"#,
            br#"{"accessToken":"opaque-fixture","account":{"id":"workspace-fixture"},"chatgptAccountId":"workspace-fixture"}"#,
            br#"{"accessToken":"opaque-fixture","user":{"id":"workspace-fixture"}}"#,
            br#"{"accessToken":"opaque-fixture","account":{"id":123}}"#,
            br#"{"accessToken":"opaque-fixture","account":{"id":"workspace-fixture"},"user":{"name":"x","name":"y"}}"#,
            br#"{"accessToken":"opaque-fixture","account":{"id":"workspace-fixture"},"user":{"details":{"x":1,"x":1}}}"#,
            br#"{"accessToken":"opaque-fixture","account":{"id":"workspace-fixture"},"user":{"list":[{"name":"x","name":"x"}]}}"#,
            br#"{"accessToken":"opaque-fixture","account":{"id":"workspace-fixture"},"refreshToken":"PRIVATE_SECRET"}"#,
            br#"{"accessToken":"opaque-fixture","account":{"id":"workspace-fixture"},"sessionToken":null}"#,
            br#"{"accessToken":"opaque-fixture","account":{"id":"workspace-fixture","refresh_token":"PRIVATE_SECRET"}}"#,
            br#"{"accessToken":"opaque-fixture","account":{"id":"workspace-fixture"},"user":{"extra":{"Refresh-Token":"PRIVATE_SECRET"}}}"#,
            br#"{"accessToken":"opaque-fixture","account":{"id":"workspace-fixture"},"user":{"extra":{"accounts":[]}}}"#,
            br#"{"accessToken":"opaque-fixture","account":{"id":"workspace-fixture"},"user":{"other":{"accountId":"other"}}}"#,
            br#"{"accessToken":"opaque-fixture","account":{"id":"workspace-fixture"},"user":{"other":{"proxy_url":"PRIVATE_SECRET"}}}"#,
            br#"{"accessToken":"rt_PRIVATE_SECRET","account":{"id":"workspace-fixture"}}"#,
            br#"{"accessToken":"opaque-fixture","account":{"id":"workspace-fixture"}} true"#,
        ];
        for (index, raw) in bad.iter().enumerate() {
            let error = CredentialImport::prepare_session_record(&account, raw)
                .expect_err(&format!("bad fixture {index}"));
            let text = format!("{error} {error:?}");
            assert!(
                !text.contains("PRIVATE_SECRET")
                    && !text.contains("opaque-fixture")
                    && !text.contains("workspace-fixture")
            );
        }
        assert!(matches!(
            CredentialImport::prepare_session_record(
                &account,
                &vec![b' '; MAX_DOT_CREDENTIAL_JSON + 1]
            ),
            Err(Error::Limit)
        ));
        let too_deep = format!(
            r#"{{"accessToken":"opaque-fixture","account":{{"id":"workspace-fixture"}},"user":{{"nested":{}0{}}}}}"#,
            "[".repeat(MAX_METADATA_DEPTH + 1),
            "]".repeat(MAX_METADATA_DEPTH + 1)
        );
        assert!(CredentialImport::prepare_session_record(&account, too_deep.as_bytes()).is_err());
        let too_many = (0..=MAX_METADATA_FIELDS)
            .map(|i| format!(r#""field{i}":0"#))
            .collect::<Vec<_>>()
            .join(",");
        let many = format!(
            r#"{{"accessToken":"opaque-fixture","account":{{"id":"workspace-fixture"}},"user":{{{too_many}}}}}"#
        );
        assert!(CredentialImport::prepare_session_record(&account, many.as_bytes()).is_err());
    }

    #[test]
    fn raw_and_minimal_workspace_hints_reject_conflict_without_route_inference() {
        use crate::{
            Snapshot, credential_fence::InstallSessionReview,
            dot_account_create::NewDotAccountReview,
        };
        use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
        let mut account = dot();
        account.set_dot_account_id("workspace-fixture").unwrap();
        let mut state = Snapshot::default();
        state.add_account(account.clone()).unwrap();
        let mut current = Credentials::default();
        current.set(account.id, "fixture-existing".into()).unwrap();
        let generation = current.generation(account.id);
        let token = |payload: &str| {
            format!(
                "{}.{}.fixture",
                URL_SAFE_NO_PAD.encode("{}"),
                URL_SAFE_NO_PAD.encode(payload)
            )
        };
        let record = |token: &str| {
            serde_json::to_vec(
                &serde_json::json!({"accessToken":token,"chatgptAccountId":"workspace-fixture"}),
            )
            .unwrap()
        };
        for raw in [
            token(r#"{"https://api.openai.com/auth":{"chatgpt_account_id":"workspace-fixture"}}"#),
            token("{}"),
            "opaque-fixture".into(),
        ] {
            let json = record(&raw);
            assert!(CredentialImport::prepare_access_token(&account, raw.as_bytes()).is_ok());
            assert!(CredentialImport::prepare(&account, &json).is_ok());
            assert!(NewDotAccountReview::prepare(&account, raw.as_bytes()).is_ok());
            assert!(NewDotAccountReview::prepare(&account, &json).is_ok());
            assert!(
                InstallSessionReview::prepare(&state, &current, account.id, raw.as_bytes(), false)
                    .is_ok()
            );
            assert!(
                InstallSessionReview::prepare(&state, &current, account.id, &json, true).is_ok()
            );
        }
        let mismatch =
            token(r#"{"https://api.openai.com/auth":{"chatgpt_account_id":"different"}}"#);
        let duplicate = token(
            r#"{"https://api.openai.com/auth":{"chatgpt_account_id":"workspace-fixture","chatgpt_account_id":"different"}}"#,
        );
        let malformed = token(r#"{"https://api.openai.com/auth":{"chatgpt_account_id":17}}"#);
        for raw in [&mismatch, &duplicate, &malformed] {
            let json = record(raw);
            assert!(CredentialImport::prepare_access_token(&account, raw.as_bytes()).is_err());
            let enveloped = format!("Bearer {raw}");
            assert!(
                CredentialImport::prepare_pasted_access_token(&account, enveloped.as_bytes())
                    .is_err()
            );
            assert!(CredentialImport::prepare(&account, &json).is_err());
            assert!(NewDotAccountReview::prepare(&account, raw.as_bytes()).is_err());
            assert!(NewDotAccountReview::prepare(&account, &json).is_err());
            assert!(
                InstallSessionReview::prepare(&state, &current, account.id, raw.as_bytes(), false)
                    .is_err()
            );
            assert!(
                InstallSessionReview::prepare(&state, &current, account.id, &json, true).is_err()
            );
        }
        assert!(matches!(
            CredentialImport::prepare_access_token(&account, mismatch.as_bytes()),
            Err(Error::Conflict)
        ));
        assert!(matches!(
            CredentialImport::prepare(&account, &record(&mismatch)),
            Err(Error::Conflict)
        ));
        // Default/unselected workspace remains unknown even when a local
        // unsigned payload names an account. It is never selected from a hint.
        let default = dot();
        let default_record =
            serde_json::to_vec(&serde_json::json!({"accessToken":mismatch})).unwrap();
        assert_eq!(
            CredentialImport::prepare_access_token(&default, mismatch.as_bytes())
                .unwrap()
                .target(),
            &default
        );
        assert_eq!(
            CredentialImport::prepare(&default, &default_record)
                .unwrap()
                .target(),
            &default
        );
        assert_eq!(current.generation(account.id), generation);
        assert_eq!(
            current.get(account.id).unwrap().as_str(),
            "fixture-existing"
        );
    }

    #[test]
    fn session_workspace_claim_conflict_only_never_selects_or_authenticates() {
        use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
        let mut account = dot();
        account.set_dot_account_id("workspace-fixture").unwrap();
        let token = |payload: &str| {
            format!(
                "{}.{}.",
                URL_SAFE_NO_PAD.encode("{}"),
                URL_SAFE_NO_PAD.encode(payload)
            )
        };
        let record = |token: &str| {
            serde_json::to_vec(
                &serde_json::json!({"accessToken":token,"account":{"id":"workspace-fixture"}}),
            )
            .unwrap()
        };
        for raw in [
            token(r#"{"https://api.openai.com/auth":{"chatgpt_account_id":"workspace-fixture"}}"#),
            token("{}"),
            "opaque-fixture".into(),
        ] {
            assert!(CredentialImport::prepare_session_record(&account, &record(&raw)).is_ok());
        }
        let mismatch =
            token(r#"{"https://api.openai.com/auth":{"chatgpt_account_id":"different"}}"#);
        assert!(matches!(
            CredentialImport::prepare_session_record(&account, &record(&mismatch)),
            Err(Error::Conflict)
        ));
        let duplicate = token(
            r#"{"https://api.openai.com/auth":{"chatgpt_account_id":"workspace-fixture","chatgpt_account_id":"different"}}"#,
        );
        assert!(CredentialImport::prepare_session_record(&account, &record(&duplicate)).is_err());
        assert!(
            CredentialImport::prepare_session_record(
                &dot(),
                &record(&token(
                    r#"{"https://api.openai.com/auth":{"chatgpt_account_id":"workspace-fixture"}}"#
                ))
            )
            .is_err()
        );
    }
    #[test]
    fn pasted_raw_bearer_envelope_is_exact_and_manual_only() {
        let account = dot();
        for raw in [
            b"fixture-token".as_slice(),
            b"  fixture-token\r\n",
            b"Bearer fixture-token",
            b"\t bEaReR fixture-token \r\n",
        ] {
            let import = CredentialImport::prepare_pasted_access_token(&account, raw).unwrap();
            let mut credentials = Credentials::default();
            import.install(&account, &mut credentials, true).unwrap();
            assert_eq!(
                credentials.get(account.id).unwrap().as_str(),
                "fixture-token"
            );
        }
        for rejected in [
            b"Bearer".as_slice(),
            b"Bearer ",
            b"Bearer Bearer",
            b"Bearer Bearer fixture-token",
            b"Bearer  fixture-token",
            b"Bearer\tfixture-token",
            b"Bearer fixture-token second-token",
            b"Bearer fixture-token\r\nCookie: x",
            b"Authorization: Bearer fixture-token",
            b"Cookie: fixture-token",
            b"Bearer rt_fixture",
            b"rt_fixture",
            b"first-token\nsecond-token",
            b"Bearer \"fixture-token\"",
            br#"Bearer {"accessToken":"fixture-token"}"#,
            b"fixture-token\0",
        ] {
            assert!(CredentialImport::prepare_pasted_access_token(&account, rejected).is_err());
        }
        assert!(matches!(
            CredentialImport::prepare_pasted_access_token(
                &account,
                &vec![b' '; MAX_DOT_ACCESS_TOKEN + 257]
            ),
            Err(Error::Limit)
        ));
        // No relaxation of the strict parser or JSON token field.
        assert!(CredentialImport::prepare_access_token(&account, b"Bearer fixture-token").is_err());
        assert!(CredentialImport::prepare_access_token(&account, b" fixture-token ").is_err());
        assert!(
            CredentialImport::prepare(&account, br#"{"accessToken":"Bearer fixture-token"}"#)
                .is_err()
        );
    }
    #[test]
    fn masked_single_line_clipboard_preserves_original_raw_and_json_meaning() {
        let account = dot();
        let normal =
            normalize_single_line_dot_credential_paste(" \tBearer fixture-token\r\n", true)
                .unwrap();
        assert_eq!(normal.as_str(), "Bearer fixture-token");
        assert!(CredentialImport::prepare_pasted_access_token(&account, normal.as_bytes()).is_ok());
        let json = "{\n\t\"accessToken\": \"fixture-token\"\n}";
        let normal = normalize_single_line_dot_credential_paste(json, true).unwrap();
        assert!(!normal.contains(['\r', '\n', '\t']));
        assert!(CredentialImport::prepare(&account, normal.as_bytes()).is_ok());
        for invalid in [
            "Bearer\nfixture-token",
            "fixture-\ttoken",
            "{\"accessToken\":\"fixture-\ttoken\"}",
            "{\"accessToken\":\"fixture-\ntoken\"}",
            "{\n\"accessToken\":\"fixture-token\",\"accessToken\":\"other\"}",
        ] {
            assert!(normalize_single_line_dot_credential_paste(invalid, true).is_err());
        }
        assert!(normalize_single_line_dot_credential_paste("fixture-token\n", false).is_err());
        assert_eq!(
            normalize_single_line_dot_credential_paste("part", false)
                .unwrap()
                .as_str(),
            "part"
        );
        assert!(matches!(
            normalize_single_line_dot_credential_paste(
                &" ".repeat(MAX_DOT_CREDENTIAL_JSON + 1),
                true
            ),
            Err(Error::Limit)
        ));
    }
}
