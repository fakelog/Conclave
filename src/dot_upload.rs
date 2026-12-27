//! Explicit generic Dot file upload, adapted from BotArk MIT
//! uploadDotRoomAttachment (dotClient.ts). Files are raw, not sanitized; the
//! caller must review their exact bytes/recipient/name before authorizing.
//! No network requests are made by preparation or approval.
use crate::provider::{path, validate_endpoint, validate_proxy};
use crate::{Account, Delivery, Error, Id, MAX_TEXT, Message, Provider, Result, Role, SendOutcome};
use reqwest::blocking::{Body, Client, Response};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    io::{Cursor, Read},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use url::Url;
use zeroize::Zeroizing;

pub const MAX_FILES: usize = 8;
pub const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_BATCH_BYTES: u64 = 32 * 1024 * 1024;
const MAX_RESPONSE: u64 = 1024 * 1024;

/// The display name is independently chosen and reviewed by the user. Never
/// derive it from, or send, an arbitrary local source path.
pub struct FileSelection<'a> {
    pub path: &'a Path,
    pub name: &'a str,
    pub mime_type: &'a str,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileReceipt {
    pub name: String,
    pub mime_type: String,
    pub bytes: u64,
    pub sha256: String,
}
impl FileReceipt {
    pub fn validate(&self) -> Result<()> {
        if !valid_name(&self.name)
            || !valid_mime(&self.mime_type)
            || self.bytes == 0
            || self.bytes > MAX_FILE_BYTES
            || self.sha256.len() != 64
            || !self
                .sha256
                .bytes()
                .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
        {
            return Err(Error::Invalid("Dot file metadata"));
        }
        Ok(())
    }
}
fn valid_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 200
        && s.trim() == s
        && !s.starts_with('.')
        && !s.ends_with('.')
        && !s.chars().any(|c| {
            c.is_control()
                || matches!(
                    c,
                    '/' | '\\'
                        | ':'
                        | '\u{202e}'
                        | '\u{202d}'
                        | '\u{2066}'
                        | '\u{2067}'
                        | '\u{2068}'
                        | '\u{2069}'
                )
        })
}
fn valid_mime(s: &str) -> bool {
    let Some((kind, subtype)) = s.split_once('/') else {
        return false;
    };
    matches!(kind, "application" | "text" | "video" | "audio")
        && !subtype.is_empty()
        && s.len() <= 127
        && subtype.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'+' | b'-' | b'_')
        })
}
fn target(a: &Account) -> Result<&str> {
    a.validate()?;
    if a.provider != Provider::Dot {
        return Err(Error::Unsupported);
    }
    let profile = a
        .remote_profile
        .as_deref()
        .filter(|s| crate::dot::valid_id(s))
        .ok_or(Error::Invalid("select exact Dot profile"))?;
    let room = a
        .remote_room
        .as_deref()
        .filter(|s| crate::dot::valid_id(s))
        .ok_or(Error::Invalid("select exact Dot room"))?;
    let _ = profile;
    Ok(room)
}
fn hash(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
pub struct PreparedFiles {
    account: Account,
    receipts: Vec<FileReceipt>,
    contents: Vec<Zeroizing<Vec<u8>>>,
}
pub struct ApprovedFiles {
    prepared: PreparedFiles,
    message: Message,
}
impl PreparedFiles {
    pub fn open(
        scope: &crate::workspace::Scope,
        account: &Account,
        selected: &[FileSelection<'_>],
        explicit_read_approval: bool,
    ) -> Result<Self> {
        target(account)?;
        if !explicit_read_approval {
            return Err(Error::Conflict);
        }
        if selected.is_empty() || selected.len() > MAX_FILES {
            return Err(Error::Limit);
        }
        let mut names = BTreeSet::new();
        for selection in selected {
            if !valid_name(selection.name)
                || !valid_mime(selection.mime_type)
                || !names.insert(selection.name)
            {
                return Err(Error::Invalid("Dot file selection"));
            }
        }
        let mut out = Self {
            account: account.clone(),
            receipts: Vec::new(),
            contents: Vec::new(),
        };
        let mut remaining = MAX_BATCH_BYTES;
        for selection in selected {
            let bytes = Zeroizing::new(scope.read_bytes(
                selection.path,
                true,
                MAX_FILE_BYTES.min(remaining),
            )?);
            if bytes.is_empty() {
                return Err(Error::Invalid("empty Dot file"));
            }
            // Supported image payloads continue through the separate, sanitized
            // image workflow; no generic binary bypass of that workflow.
            if image::guess_format(bytes.as_slice()).is_ok() {
                return Err(Error::Invalid("use image preparation for images"));
            }
            let bytes_len = bytes.len() as u64;
            remaining = remaining.checked_sub(bytes_len).ok_or(Error::Limit)?;
            let receipt = FileReceipt {
                name: selection.name.into(),
                mime_type: selection.mime_type.into(),
                bytes: bytes_len,
                sha256: hash(bytes.as_slice()),
            };
            receipt.validate()?;
            out.receipts.push(receipt);
            out.contents.push(bytes);
        }
        Ok(out)
    }
    pub fn target(&self) -> &Account {
        &self.account
    }
    pub fn receipts(&self) -> &[FileReceipt] {
        &self.receipts
    }
    /// Consume one reviewed batch, pinned to the exact journaled user turn.
    pub fn approve(
        self,
        account: &Account,
        latest: &Message,
        reviewed_receipts: &[FileReceipt],
        explicit_send_approval: bool,
    ) -> Result<ApprovedFiles> {
        target(account)?;
        if !explicit_send_approval
            || account != &self.account
            || reviewed_receipts != self.receipts
            || latest.role != Role::User
            || latest.delivery != Delivery::Sending
            || latest.text.trim().is_empty()
            || latest.text.len() > MAX_TEXT
            || latest.image.is_some()
            || !latest.dot_attachments.is_empty()
            || latest.dot_file_upload.as_ref().is_none_or(|j| {
                !j.matches(account, &latest.text, reviewed_receipts)
                    .unwrap_or(false)
            })
        {
            return Err(Error::Conflict);
        }
        Ok(ApprovedFiles {
            prepared: self,
            message: latest.clone(),
        })
    }
}
impl ApprovedFiles {
    pub fn send(
        self,
        account: &Account,
        latest: &Message,
        secret: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<SendOutcome> {
        let root = validate_endpoint(account.provider, &account.base_url)?;
        self.send_inner(
            account,
            latest,
            secret,
            cancel,
            root,
            StoragePolicy::Production,
        )
    }
    fn send_inner(
        self,
        account: &Account,
        latest: &Message,
        secret: Option<&str>,
        cancel: &AtomicBool,
        root: Url,
        policy: StoragePolicy,
    ) -> Result<SendOutcome> {
        let room = target(account)?;
        if account != &self.prepared.account || latest != &self.message {
            return Err(Error::Conflict);
        }
        let key = crate::Adapter::cred(account, secret)?;
        cancelled(cancel)?;
        let client = client(account)?;
        let mut ids = BTreeSet::new();
        let mut attachments = Vec::new();
        let initialize = path(&root, &["files"])?;
        let send = path(&root, &["messaging", "rooms", room, "messages"])?;
        for (receipt, bytes) in self
            .prepared
            .receipts
            .into_iter()
            .zip(self.prepared.contents)
        {
            cancelled(cancel)?;
            let response = post(
                &client,
                account,
                key,
                initialize.clone(),
                json!({
                    "file_name": receipt.name,
                    "file_size": receipt.bytes,
                    "use_case": "my_files",
                    // Explicit UTC rather than discovering locale or timezone.
                    "timezone_offset_min": 0
                }),
            )?;
            let id = response
                .get("file_id")
                .and_then(Value::as_str)
                .filter(|s| valid_file_id(s))
                .ok_or(Error::Protocol)?
                .to_owned();
            if !ids.insert(id.clone()) {
                return Err(Error::Protocol);
            }
            let upload = response
                .get("upload_url")
                .and_then(Value::as_str)
                .ok_or(Error::Protocol)?;
            let (upload_url, azure) = signed_url(upload, &policy)?;
            cancelled(cancel)?;
            // Separate bare storage request: never use authenticated Dot API
            // request helper for this URL. No auth, account ID, Origin, Referer
            // or cookie, and no redirect / retry.
            let mut put = client
                .put(upload_url)
                .header("Content-Type", receipt.mime_type.as_str())
                .body(Body::sized(Cursor::new(bytes), receipt.bytes));
            if azure {
                put = put.header("x-ms-blob-type", "BlockBlob");
            }
            checked(put.send())?;
            cancelled(cancel)?;
            // BotArk tolerated failure here; fail closed because incomplete
            // file registration must not become a text-only/partial send.
            let finalize = path(&root, &["files", &id, "uploaded"])?;
            post(&client, account, key, finalize, json!({}))?;
            attachments.push(json!({"attachment_id": Id::new_v4().to_string(), "type":"file", "file_id": id,
                "file":{"id":id,"name":receipt.name,"mime_type":receipt.mime_type,"size":receipt.bytes}}));
        }
        cancelled(cancel)?;
        let rid = latest.id.to_string();
        let result = post(
            &client,
            account,
            key,
            send,
            json!({"content":{"text": latest.text,"attachments":attachments},"request_id":rid,"idempotency_token":rid}),
        )?;
        let remote = accepted_message(&result, room, &rid)?;
        Ok(SendOutcome::Accepted {
            remote_id: Some(remote),
        })
    }
}
fn cancelled(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}
fn valid_file_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 256
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}
fn client(a: &Account) -> Result<Client> {
    let mut builder = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(120))
        .user_agent(concat!("Conclave/", env!("CARGO_PKG_VERSION")));
    if let Some(proxy) = &a.proxy {
        builder = builder.proxy(
            reqwest::Proxy::all(validate_proxy(proxy)?.as_str())
                .map_err(|_| Error::Invalid("proxy configuration"))?,
        );
    }
    builder.build().map_err(|_| Error::Transport)
}
fn checked(result: std::result::Result<Response, reqwest::Error>) -> Result<Response> {
    let r = result.map_err(|_| Error::Transport)?;
    if !r.status().is_success() {
        return Err(Error::Http(r.status().as_u16()));
    }
    Ok(r)
}
fn post(client: &Client, account: &Account, secret: &str, url: Url, body: Value) -> Result<Value> {
    let mut req = client
        .post(url)
        .bearer_auth(secret)
        .header("Accept", "application/json")
        .header("Origin", "https://chatgpt.com")
        .header("Referer", "https://chatgpt.com/dots")
        .json(&body);
    if let Some(workspace) = &account.dot_account_id {
        req = req.header("chatgpt-account-id", workspace);
    }
    let r = checked(req.send())?;
    if r.content_length().is_some_and(|n| n > MAX_RESPONSE) {
        return Err(Error::Limit);
    }
    let mut bytes = Zeroizing::new(Vec::new());
    r.take(MAX_RESPONSE + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::Transport)?;
    if bytes.len() as u64 > MAX_RESPONSE {
        return Err(Error::Limit);
    }
    if bytes.is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_slice(&bytes).map_err(|_| Error::Protocol)
}
enum StoragePolicy {
    Production,
    #[cfg(test)]
    Fixture(Url),
}
fn signed_url(raw: &str, policy: &StoragePolicy) -> Result<(Url, bool)> {
    if raw.is_empty()
        || raw.len() > 8192
        || raw
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return Err(Error::Protocol);
    }
    let u = Url::parse(raw).map_err(|_| Error::Protocol)?;
    if !u.username().is_empty()
        || u.password().is_some()
        || u.fragment().is_some()
        || u.query().is_none_or(str::is_empty)
        || u.path() == "/"
    {
        return Err(Error::Protocol);
    }
    #[cfg(test)]
    if let StoragePolicy::Fixture(origin) = policy {
        if u.origin() == origin.origin() {
            return Ok((u, true));
        }
        return Err(Error::Protocol);
    }
    let _ = policy;
    if u.scheme() != "https" || u.port_or_known_default() != Some(443) {
        return Err(Error::Protocol);
    }
    let host = u.host_str().ok_or(Error::Protocol)?;
    let single_label = |s: &str| {
        !s.is_empty()
            && s.len() <= 63
            && !s.starts_with('-')
            && !s.ends_with('-')
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    let azure = host == "files.oaiusercontent.com"
        || host
            .strip_suffix(".blob.core.windows.net")
            .is_some_and(single_label)
        || host
            .strip_suffix(".oaiusercontent.com")
            .is_some_and(|s| s.starts_with("sdmnt") && single_label(s));
    if !azure {
        return Err(Error::Protocol);
    }
    Ok((u, true))
}
fn accepted_message(v: &Value, room: &str, rid: &str) -> Result<String> {
    if v.get("room_id").is_some_and(|s| s.as_str() != Some(room))
        || ["request_id", "idempotency_token"]
            .iter()
            .any(|k| v.get(k).is_some_and(|s| s.as_str() != Some(rid)))
        || v.get("role").is_some_and(|s| s.as_str() != Some("user"))
        || v.get("account_user_id")
            .and_then(Value::as_str)
            .is_some_and(|s| s.starts_with("calpico-member-"))
        || v.get("author")
            .and_then(Value::as_str)
            .is_some_and(|s| matches!(s, "bot" | "assistant" | "aeon"))
    {
        return Err(Error::Protocol);
    }
    let value = v
        .get("id")
        .or_else(|| v.get("message_id"))
        .ok_or(Error::Protocol)?;
    let id = value
        .as_str()
        .map(str::to_owned)
        .or_else(|| value.as_u64().map(|n| n.to_string()))
        .ok_or(Error::Protocol)?;
    if !crate::dot::valid_id(&id) {
        return Err(Error::Protocol);
    }
    Ok(id)
}
#[cfg(test)]
#[path = "dot_upload_tests.rs"]
mod tests;
