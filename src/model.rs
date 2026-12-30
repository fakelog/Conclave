use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;
use zeroize::Zeroizing;

pub const SCHEMA: u32 = 1;
pub const MAX_TEXT: usize = 256 * 1024;
pub type Id = Uuid;

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u64::MAX as u128) as u64
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Dot,
    Hermes,
    GeminiApi,
    OpenAiCompatible,
    GrokApi,
    GrokBot,
    Antigravity,
    GeminiWeb,
    MetaMuse,
    Hark,
    Cue,
    Doubao,
    Qwen,
    Orca,
    DsBot,
}
impl Provider {
    pub const ALL: [Self; 15] = [
        Self::Dot,
        Self::Hermes,
        Self::GeminiApi,
        Self::OpenAiCompatible,
        Self::GrokApi,
        Self::GrokBot,
        Self::Antigravity,
        Self::GeminiWeb,
        Self::MetaMuse,
        Self::Hark,
        Self::Cue,
        Self::Doubao,
        Self::Qwen,
        Self::Orca,
        Self::DsBot,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Dot => "ChatGPT Dot",
            Self::Hermes => "Hermes",
            Self::GeminiApi => "Gemini API",
            Self::OpenAiCompatible => "OpenAI-compatible",
            Self::GrokApi => "Grok API",
            Self::GrokBot => "Grok Bot (native)",
            Self::Antigravity => "Antigravity",
            Self::GeminiWeb => "Gemini Web",
            Self::MetaMuse => "Meta Muse",
            Self::Hark => "Hark",
            Self::Cue => "Cue",
            Self::Doubao => "Doubao",
            Self::Qwen => "Qwen",
            Self::Orca => "Orca",
            Self::DsBot => "DS Bot",
        }
    }
    pub fn supported(self) -> bool {
        matches!(
            self,
            Self::Dot
                | Self::Hermes
                | Self::GeminiApi
                | Self::OpenAiCompatible
                | Self::GrokApi
                | Self::GrokBot
                | Self::Hark
                | Self::DsBot
                | Self::Qwen
                | Self::Doubao
                | Self::Cue
                | Self::Orca
                | Self::Antigravity
                | Self::GeminiWeb
        )
    }
    pub fn asynchronous(self) -> bool {
        matches!(
            self,
            Self::Dot
                | Self::Hark
                | Self::GrokBot
                | Self::DsBot
                | Self::Cue
                | Self::Orca
                | Self::Antigravity
                | Self::GeminiWeb
        )
    }
    pub fn default_url(self) -> &'static str {
        match self {
            Self::Dot => "https://chatgpt.com/backend-api",
            Self::Hermes => "http://127.0.0.1:8642",
            Self::GeminiApi => "https://generativelanguage.googleapis.com/v1beta",
            Self::OpenAiCompatible => "https://api.openai.com/v1",
            Self::GrokApi => "https://api.x.ai/v1",
            Self::GrokBot => "https://api2.cursor.sh",
            Self::Hark => "https://app.hark.com/api",
            Self::DsBot => "http://127.0.0.1:3080",
            Self::Qwen => crate::regional::QWEN_CN,
            Self::Doubao => crate::regional::DOUBAO,
            Self::Cue => "https://api.manus.ai/v2",
            Self::Antigravity => crate::antigravity::API_ORIGIN,
            Self::GeminiWeb => crate::gemini_web::ORIGIN,
            _ => "",
        }
    }
    pub fn default_model(self) -> &'static str {
        match self {
            Self::Hermes => "hermes",
            Self::GeminiApi => "gemini-2.5-flash",
            Self::OpenAiCompatible => "gpt-4.1-mini",
            Self::GrokApi => "grok-4",
            Self::Qwen => "qwen-plus",
            Self::Doubao => "doubao-seed-2-2-turbo-261215",
            _ => "",
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Account {
    pub id: Id,
    pub name: String,
    pub provider: Provider,
    pub base_url: String,
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature_milli: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_instruction: Option<String>,
    /// Dot's exact messaging room. No implicit default profile when pinned.
    #[serde(default)]
    pub remote_room: Option<String>,
    #[serde(default)]
    pub remote_profile: Option<String>,
    /// Optional explicit ChatGPT workspace/account route; non-secret.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dot_account_id: Option<String>,
    #[serde(default)]
    pub hermes_session: Option<String>,
    #[serde(default)]
    pub hark_project: Option<String>,
    #[serde(default)]
    pub grok_agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ds_target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cue_agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cue_task: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orca_bot: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orca_session: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub antigravity_conversation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gemini_web_conversation: Option<String>,
    /// Named local API chat. None is the original default conversation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_session: Option<Id>,
    /// Explicit, credential-free network route; None means direct, never environment proxy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy: Option<String>,
}
impl Account {
    pub fn new(name: &str, provider: Provider, base_url: &str, model: &str) -> Result<Self> {
        let account = Self {
            id: Id::new_v4(),
            name: name.trim().into(),
            provider,
            base_url: base_url.trim().into(),
            model: model.trim().into(),
            temperature_milli: None,
            system_instruction: None,
            remote_room: None,
            remote_profile: None,
            dot_account_id: None,
            hermes_session: None,
            hark_project: None,
            grok_agent: None,
            ds_target: None,
            cue_agent: None,
            cue_task: None,
            orca_bot: None,
            orca_session: None,
            antigravity_conversation: None,
            gemini_web_conversation: None,
            local_session: None,
            proxy: None,
        };
        account.validate()?;
        Ok(account)
    }
    pub fn set_dot_account_id(&mut self, raw: &str) -> Result<()> {
        if self.provider != Provider::Dot {
            return Err(Error::Unsupported);
        }
        let id = (!raw.trim().is_empty()).then(|| raw.trim().to_owned());
        if id
            .as_ref()
            .is_some_and(|s| !crate::dot::valid_id(s) || !s.is_ascii())
        {
            return Err(Error::Invalid("ChatGPT workspace ID"));
        }
        // Existing profile/room histories and scheduled actions cannot be
        // reinterpreted under another remote workspace.
        if (self.remote_room.is_some() || self.remote_profile.is_some())
            && id != self.dot_account_id
        {
            return Err(Error::Conflict);
        }
        self.dot_account_id = id;
        Ok(())
    }
    pub fn set_proxy(&mut self, raw: &str) -> Result<()> {
        if self.provider == Provider::Orca && !raw.trim().is_empty() {
            return Err(Error::Invalid("Orca supports no account HTTP proxy"));
        }
        let route = if raw.trim().is_empty() {
            None
        } else {
            Some(crate::provider::validate_proxy(raw.trim())?.to_string())
        };
        self.proxy = route;
        Ok(())
    }
    pub fn validate(&self) -> Result<()> {
        if self.name.is_empty() || self.name.len() > 100 || self.name.chars().any(char::is_control)
        {
            return Err(Error::Invalid("account name"));
        }
        if self.dot_account_id.as_ref().is_some_and(|id| {
            self.provider != Provider::Dot || !crate::dot::valid_id(id) || !id.is_ascii()
        }) {
            return Err(Error::Invalid("ChatGPT workspace ID"));
        }
        if let Some(proxy) = &self.proxy {
            crate::provider::validate_proxy(proxy)?;
        }
        if self.provider.supported() && self.provider != Provider::Orca {
            crate::provider::validate_endpoint(self.provider, &self.base_url)?;
        }
        if self.provider.supported()
            && !matches!(
                self.provider,
                Provider::Dot
                    | Provider::Hark
                    | Provider::GrokBot
                    | Provider::DsBot
                    | Provider::Cue
                    | Provider::Orca
                    | Provider::Antigravity
                    | Provider::GeminiWeb
            )
            && (self.model.is_empty()
                || self.model.len() > 160
                || self.model.chars().any(char::is_control))
        {
            return Err(Error::Invalid("model"));
        }
        if matches!(self.provider, Provider::Qwen | Provider::Doubao)
            && !crate::regional::valid_model(&self.model)
        {
            return Err(Error::Invalid("regional provider model"));
        }
        if self.local_session.is_some() && !crate::sessions::supported(self.provider) {
            return Err(Error::Invalid("local API session provider"));
        }
        crate::generation::validate(self)?;
        crate::cue::validate_selection(self)?;
        crate::orca::validate(self)?;
        crate::antigravity::verify_selected(self)?;
        crate::gemini_web::validate(self)?;
        if let Some(target) = &self.ds_target {
            if self.provider != Provider::DsBot {
                return Err(Error::Invalid("DS Bot target assigned to another provider"));
            }
            crate::dsbot::parse_target(target)?;
        }
        if let Some(room) = &self.remote_room
            && (room.is_empty() || room.len() > 256 || room.chars().any(char::is_control))
        {
            return Err(Error::Invalid("room id"));
        }
        Ok(())
    }
}

/// Deliberately not Serialize or Debug. Session credentials never enter snapshots.
#[derive(Default, Clone)]
pub struct Credentials(pub(crate) BTreeMap<Id, Zeroizing<String>>, BTreeMap<Id, Id>);
impl Credentials {
    pub fn set(&mut self, id: Id, value: String) -> Result<()> {
        let value = Zeroizing::new(value);
        if value.len() > 16384 || value.chars().any(char::is_control) {
            return Err(Error::Invalid("credential"));
        }
        if value.trim().is_empty() {
            self.remove(id);
        } else {
            let normalized = value.trim();
            if self.0.get(&id).is_none_or(|old| old.as_str() != normalized) {
                self.1.insert(id, Id::new_v4());
                self.0.insert(id, Zeroizing::new(normalized.to_owned()));
            }
        }
        Ok(())
    }
    pub fn get(&self, id: Id) -> Option<Zeroizing<String>> {
        self.0.get(&id).cloned()
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn contains(&self, id: Id) -> bool {
        self.0.contains_key(&id)
    }
    pub fn remove(&mut self, id: Id) {
        self.0.remove(&id);
        self.1.remove(&id);
    }
    pub fn merge(&mut self, other: Self) {
        for (id, value) in other.0 {
            if self.0.get(&id) != Some(&value) {
                self.0.insert(id, value);
                self.1.insert(id, Id::new_v4());
            }
        }
    }
    pub fn retain_accounts(&mut self, ids: &BTreeSet<Id>) {
        self.0.retain(|id, _| ids.contains(id));
        self.1.retain(|id, _| ids.contains(id));
    }
    /// Random session generation, independent of credential contents.
    /// Never reconstruct or persist it in a credential vault.
    pub fn generation(&self, id: Id) -> Option<Id> {
        self.0.get(&id)?;
        self.1.get(&id).copied()
    }
    pub(crate) fn rebase_generations(&mut self, previous: &Self) {
        self.1 = self
            .0
            .iter()
            .map(|(id, value)| {
                let generation = if previous.0.get(id) == Some(value) {
                    previous.generation(*id).unwrap_or_else(Id::new_v4)
                } else {
                    Id::new_v4()
                };
                (*id, generation)
            })
            .collect();
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    User,
    Assistant,
    System,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    Pending,
    Sending,
    Accepted,
    Failed,
    Cancelled,
    Unknown,
}
/// Separate combined reply+generic-file intent. The target digest pins
/// exact historical local evidence; no target text, files or credential
/// bytes are duplicated in the durable journal. Version 1 is one-shot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplyFileIntent {
    version: u8,
    request: Id,
    target: Id,
    remote_target: String,
    target_sha256: String,
}
impl ReplyFileIntent {
    fn target_digest(target: &Message) -> Result<String> {
        let bytes = serde_json::to_vec(&("conclave.dot-reply-file-target.v1", target))
            .map_err(|_| Error::Local)?;
        Ok(ring::digest::digest(&ring::digest::SHA256, &bytes)
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect())
    }
    fn new(request: Id, target: &Message) -> Result<Self> {
        if request.is_nil() || request == target.id || !crate::dot_reply_send::text_target(target) {
            return Err(Error::Conflict);
        }
        let intent = Self {
            version: 1,
            request,
            target: target.id,
            remote_target: target.remote_id.clone().ok_or(Error::Conflict)?,
            target_sha256: Self::target_digest(target)?,
        };
        intent.validate()?;
        Ok(intent)
    }
    fn validate(&self) -> Result<()> {
        if self.version != 1
            || self.request.is_nil()
            || self.target.is_nil()
            || self.request == self.target
            || !crate::dot::valid_id(&self.remote_target)
            || self.target_sha256.len() != 64
            || !self
                .target_sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        {
            return Err(Error::Conflict);
        }
        Ok(())
    }
    pub fn target_id(&self) -> Id {
        self.target
    }
    pub fn remote_target(&self) -> &str {
        &self.remote_target
    }
    pub(crate) fn matches_target(&self, target: &Message) -> bool {
        target.id == self.target
            && target.remote_id.as_deref() == Some(self.remote_target.as_str())
            && crate::dot_reply_send::text_target(target)
            && Self::target_digest(target).is_ok_and(|digest| digest == self.target_sha256)
    }
}
/// Durable metadata for one explicitly approved Dot file batch (generic or sanitized mixed). No source
/// paths, bytes, credentials, upload URLs, or remote file capabilities.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DotFileJournal {
    pub account: Id,
    pub profile: String,
    pub room: String,
    pub workspace: Option<String>,
    pub files: Vec<crate::dot_upload::FileReceipt>,
    pub approval_sha256: String,
    /// Explicit combined reply+generic-files domain; absent for every
    /// legacy and ordinary file journal, preserving their exact bytes/digest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_intent: Option<ReplyFileIntent>,
    /// Explicit BotArk signed generic upload, bound to the outbound UUID.
    /// Absent means the original Beeper room multipart transport.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub botark_signed_request: Option<Id>,
    /// Last observed attempt only; absent for legacy Unknown and interrupted
    /// workers. Not authorization to retry or proof of delivery.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_failure: Option<crate::dot_upload::FileSendDiagnostic>,
}
impl DotFileJournal {
    /// The review digest binds the exact selected account (including route),
    /// prompt and ordered receipt list. It is local authorization metadata,
    /// not a proof of remote identity.
    pub fn new(
        a: &Account,
        prompt: &str,
        files: &[crate::dot_upload::FileReceipt],
    ) -> Result<Self> {
        a.validate()?;
        if a.provider != Provider::Dot || prompt.len() > MAX_TEXT {
            return Err(Error::Invalid("Dot file message"));
        }
        Self::validate_files(files)?;
        let profile = a
            .remote_profile
            .clone()
            .filter(|s| crate::dot::valid_id(s))
            .ok_or(Error::Invalid("select exact Dot profile"))?;
        let room = a
            .remote_room
            .clone()
            .filter(|s| crate::dot::valid_id(s))
            .ok_or(Error::Invalid("select exact Dot room"))?;
        let input = serde_json::to_vec(&("dotpool.dot-file-approval.v1", a, prompt, files))
            .map_err(|_| Error::Local)?;
        let approval_sha256 = ring::digest::digest(&ring::digest::SHA256, &input)
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        Ok(Self {
            account: a.id,
            profile,
            room,
            workspace: a.dot_account_id.clone(),
            files: files.to_vec(),
            approval_sha256,
            reply_intent: None,
            botark_signed_request: None,
            last_failure: None,
        })
    }
    fn reply_digest(
        a: &Account,
        prompt: &str,
        files: &[crate::dot_upload::FileReceipt],
        intent: &ReplyFileIntent,
    ) -> Result<String> {
        let bytes = serde_json::to_vec(&(
            "conclave.dot-reply-file-approval.v1",
            a,
            prompt,
            files,
            intent,
        ))
        .map_err(|_| Error::Local)?;
        Ok(ring::digest::digest(&ring::digest::SHA256, &bytes)
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect())
    }
    fn new_reply(
        a: &Account,
        prompt: &str,
        files: &[crate::dot_upload::FileReceipt],
        request: Id,
        target: &Message,
    ) -> Result<Self> {
        if files.iter().any(|file| file.sanitized_image.is_some()) {
            return Err(Error::Conflict);
        }
        let mut journal = Self::new(a, prompt, files)?;
        let intent = ReplyFileIntent::new(request, target)?;
        journal.approval_sha256 = Self::reply_digest(a, prompt, files, &intent)?;
        journal.reply_intent = Some(intent);
        journal.validate()?;
        Ok(journal)
    }
    fn signed_digest(
        a: &Account,
        prompt: &str,
        files: &[crate::dot_upload::FileReceipt],
        request: Id,
    ) -> Result<String> {
        let bytes = serde_json::to_vec(&(
            "conclave.dot-botark-signed-file-approval.v1",
            a,
            prompt,
            files,
            request,
        ))
        .map_err(|_| Error::Local)?;
        Ok(ring::digest::digest(&ring::digest::SHA256, &bytes)
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect())
    }
    fn new_signed(
        a: &Account,
        prompt: &str,
        files: &[crate::dot_upload::FileReceipt],
        request: Id,
    ) -> Result<Self> {
        let mut journal = Self::new(a, prompt, files)?;
        journal.botark_signed_request = Some(request);
        journal.approval_sha256 = Self::signed_digest(a, prompt, files, request)?;
        journal.validate()?;
        Ok(journal)
    }
    /// Ordinary files keep the original v1 equality; a combined intent
    /// needs its own exact outbound UUID and independently versioned digest.
    pub(crate) fn matches_outbound(&self, a: &Account, message: &Message) -> Result<bool> {
        if let Some(request) = self.botark_signed_request {
            self.validate()?;
            return Ok(message.id == request
                && self == &Self::new_signed(a, &message.text, &self.files, request)?);
        }
        let Some(intent) = self.reply_intent.as_ref() else {
            return self.matches(a, &message.text, &self.files);
        };
        self.validate()?;
        a.validate()?;
        Ok(a.provider == Provider::Dot
            && self.account == a.id
            && a.remote_profile.as_deref() == Some(self.profile.as_str())
            && a.remote_room.as_deref() == Some(self.room.as_str())
            && a.dot_account_id == self.workspace
            && message.id == intent.request
            && message.id != intent.target
            && message.text.len() <= MAX_TEXT
            && self.last_failure.is_none()
            && Self::reply_digest(a, &message.text, &self.files, intent)? == self.approval_sha256)
    }
    fn validate_files(files: &[crate::dot_upload::FileReceipt]) -> Result<()> {
        if files.is_empty() || files.len() > crate::dot_upload::MAX_FILES {
            return Err(Error::Limit);
        }
        let mut names = BTreeSet::new();
        let mut total = 0u64;
        for f in files {
            f.validate()?;
            if !names.insert(&f.name) {
                return Err(Error::Conflict);
            }
            total = total.checked_add(f.bytes).ok_or(Error::Limit)?;
        }
        if total > crate::dot_upload::MAX_BATCH_BYTES {
            return Err(Error::Limit);
        }
        Ok(())
    }
    pub fn validate(&self) -> Result<()> {
        Self::validate_files(&self.files)?;
        if let Some(intent) = &self.reply_intent {
            intent.validate()?;
            if self.files.iter().any(|file| file.sanitized_image.is_some()) {
                return Err(Error::Conflict);
            }
        }
        if self.botark_signed_request.is_some_and(|request| {
            request.is_nil()
                || self.reply_intent.is_some()
                || self.files.iter().any(|f| f.sanitized_image.is_some())
        }) {
            return Err(Error::Conflict);
        }
        if let Some(diagnostic) = &self.last_failure {
            diagnostic.validate(self.files.len())?;
            use crate::dot_upload::FileSendPhase;
            if (self.botark_signed_request.is_none()
                && matches!(
                    diagnostic.phase,
                    FileSendPhase::SignedInitialize
                        | FileSendPhase::SignedStoragePut
                        | FileSendPhase::SignedFinalize
                ))
                || (self.botark_signed_request.is_some()
                    && diagnostic.phase == FileSendPhase::Multipart)
            {
                return Err(Error::Conflict);
            }
        }
        if !crate::dot::valid_id(&self.profile)
            || !crate::dot::valid_id(&self.room)
            || self
                .workspace
                .as_ref()
                .is_some_and(|s| !crate::dot::valid_id(s) || !s.is_ascii())
            || self.approval_sha256.len() != 64
            || !self
                .approval_sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        {
            return Err(Error::Invalid("Dot file journal"));
        }
        Ok(())
    }
    pub fn matches(
        &self,
        account: &Account,
        prompt: &str,
        reviewed_files: &[crate::dot_upload::FileReceipt],
    ) -> Result<bool> {
        Ok(self == &Self::new(account, prompt, reviewed_files)?)
    }
}
/// Local authorization for one exact Dot image/caption/account. The
/// sanitized PNG bytes remain ephemeral; the digest is not remote evidence.
/// Optional on historical Message rows so legacy captioned images still load.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DotImageApproval {
    account: Id,
    profile: String,
    room: String,
    workspace: Option<String>,
    approval_sha256: String,
}
impl DotImageApproval {
    pub fn new(
        a: &Account,
        caption: &str,
        receipt: &crate::attachment::ImageReceipt,
    ) -> Result<Self> {
        a.validate()?;
        receipt.validate()?;
        if a.provider != Provider::Dot || caption.len() > MAX_TEXT {
            return Err(Error::Invalid("Dot image caption"));
        }
        let profile = a
            .remote_profile
            .clone()
            .filter(|s| crate::dot::valid_id(s))
            .ok_or(Error::Invalid("select exact Dot profile"))?;
        let room = a
            .remote_room
            .clone()
            .filter(|s| crate::dot::valid_id(s))
            .ok_or(Error::Invalid("select exact Dot room"))?;
        let raw = serde_json::to_vec(&("conclave.dot-image-approval.v1", a, caption, receipt))
            .map_err(|_| Error::Local)?;
        let approval_sha256 = ring::digest::digest(&ring::digest::SHA256, &raw)
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        Ok(Self {
            account: a.id,
            profile,
            room,
            workspace: a.dot_account_id.clone(),
            approval_sha256,
        })
    }
    pub fn approval_sha256(&self) -> &str {
        &self.approval_sha256
    }
    pub fn validate(&self) -> Result<()> {
        if self.account.is_nil()
            || !crate::dot::valid_id(&self.profile)
            || !crate::dot::valid_id(&self.room)
            || self
                .workspace
                .as_ref()
                .is_some_and(|s| !crate::dot::valid_id(s) || !s.is_ascii())
            || self.approval_sha256.len() != 64
            || !self
                .approval_sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        {
            return Err(Error::Invalid("Dot image approval"));
        }
        Ok(())
    }
    pub fn matches(
        &self,
        a: &Account,
        caption: &str,
        receipt: &crate::attachment::ImageReceipt,
    ) -> Result<bool> {
        Ok(self == &Self::new(a, caption, receipt)?)
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Message {
    pub id: Id,
    pub role: Role,
    pub text: String,
    pub created_at_ms: u64,
    pub delivery: Delivery,
    #[serde(default)]
    pub member: Option<Id>,
    #[serde(default)]
    pub remote_id: Option<String>,
    #[serde(default)]
    pub final_deliverable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<crate::attachment::ImageReceipt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dot_image_approval: Option<DotImageApproval>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dot_attachments: Vec<crate::dot::RemoteAttachment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dot_observation: Option<crate::dot_observation::DotObservationMetadata>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dot_file_upload: Option<DotFileJournal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dot_reply_send: Option<crate::dot_reply_send::ReplySendJournal>,
    /// Local review only: never changes an Unknown provider delivery.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outbox_reviewed_at_ms: Option<u64>,
}
impl Message {
    pub fn new(role: Role, text: String, member: Option<Id>, delivery: Delivery) -> Result<Self> {
        if text.trim().is_empty() || text.len() > MAX_TEXT {
            return Err(Error::Invalid("message"));
        }
        Ok(Self::validated(role, text, member, delivery))
    }
    /// Explicit generic Dot files permit an empty or whitespace-only caption,
    /// kept verbatim and bound by the exact approved manifest digest.
    /// Ordinary text-only construction remains nonempty.
    pub fn new_dot_file(account: &Account, text: String, journal: DotFileJournal) -> Result<Self> {
        if text.len() > MAX_TEXT || !journal.matches(account, &text, &journal.files)? {
            return Err(Error::Conflict);
        }
        let mut message = Self::validated(Role::User, text, None, Delivery::Sending);
        message.dot_file_upload = Some(journal);
        Ok(message)
    }
    /// Combined reply + reviewed generic files. Only the explicit scoped
    /// claim constructor can mint this separate durable journal domain.
    pub(crate) fn new_dot_reply_file(
        account: &Account,
        text: String,
        files: &[crate::dot_upload::FileReceipt],
        target: &Message,
    ) -> Result<Self> {
        if text.len() > MAX_TEXT {
            return Err(Error::Limit);
        }
        let mut message = Self::validated(Role::User, text, None, Delivery::Sending);
        message.dot_file_upload = Some(DotFileJournal::new_reply(
            account,
            &message.text,
            files,
            message.id,
            target,
        )?);
        Ok(message)
    }
    pub(crate) fn new_dot_signed_file(
        account: &Account,
        text: String,
        files: &[crate::dot_upload::FileReceipt],
    ) -> Result<Self> {
        if text.len() > MAX_TEXT {
            return Err(Error::Limit);
        }
        let mut message = Self::validated(Role::User, text, None, Delivery::Sending);
        message.dot_file_upload = Some(DotFileJournal::new_signed(
            account,
            &message.text,
            files,
            message.id,
        )?);
        Ok(message)
    }
    /// One sanitized Dot image with literal optional caption. No fake
    /// text is inserted; its distinct local approval binds caption and route.
    pub fn new_dot_image(
        account: &Account,
        text: String,
        receipt: crate::attachment::ImageReceipt,
    ) -> Result<Self> {
        let approval = DotImageApproval::new(account, &text, &receipt)?;
        let mut m = Self::validated(Role::User, text, None, Delivery::Sending);
        m.image = Some(receipt);
        m.dot_image_approval = Some(approval);
        Ok(m)
    }
    fn validated(role: Role, text: String, member: Option<Id>, delivery: Delivery) -> Self {
        Self {
            id: Id::new_v4(),
            role,
            final_deliverable: role == Role::Assistant && text.trim_start().starts_with("[FINAL]"),
            text,
            created_at_ms: now_ms(),
            delivery,
            member,
            remote_id: None,
            image: None,
            dot_image_approval: None,
            dot_attachments: Vec::new(),
            dot_observation: None,
            dot_file_upload: None,
            dot_reply_send: None,
            outbox_reviewed_at_ms: None,
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Conversation {
    pub account: Id,
    pub messages: Vec<Message>,
}
/// A borrowed display-only row, bound to the snapshot used for eligibility.
/// Private fields prevent creating one for a hidden/archived direct route.
#[derive(Clone, Copy)]
pub struct DirectDisplayAccount<'a> {
    snapshot: &'a Snapshot,
    account: &'a Account,
    pinned: bool,
}
impl<'a> DirectDisplayAccount<'a> {
    pub fn snapshot(self) -> &'a Snapshot {
        self.snapshot
    }
    pub fn account(self) -> &'a Account {
        self.account
    }
    pub fn pinned(self) -> bool {
        self.pinned
    }
}
// Persisted identity maps must never collapse two JSON entries into one.
// Compare deserialized keys, so alternative UUID spellings cannot bypass
// the check. Do not recover by selecting either record.
pub(crate) fn deserialize_unique_map<'de, D, K, V>(
    deserializer: D,
) -> std::result::Result<BTreeMap<K, V>, D::Error>
where
    D: serde::Deserializer<'de>,
    K: Deserialize<'de> + Ord,
    V: Deserialize<'de>,
{
    struct UniqueMapVisitor<K, V>(std::marker::PhantomData<(K, V)>);
    impl<'de, K: Deserialize<'de> + Ord, V: Deserialize<'de>> serde::de::Visitor<'de>
        for UniqueMapVisitor<K, V>
    {
        type Value = BTreeMap<K, V>;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a persisted map with unique keys")
        }

        fn visit_map<M: serde::de::MapAccess<'de>>(
            self,
            mut map: M,
        ) -> std::result::Result<Self::Value, M::Error> {
            let mut records = BTreeMap::new();
            while let Some(key) = map.next_key()? {
                match records.entry(key) {
                    std::collections::btree_map::Entry::Vacant(entry) => {
                        entry.insert(map.next_value()?);
                    }
                    std::collections::btree_map::Entry::Occupied(_) => {
                        return Err(serde::de::Error::custom("duplicate persisted key"));
                    }
                }
            }
            Ok(records)
        }
    }
    deserializer.deserialize_map(UniqueMapVisitor(std::marker::PhantomData))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    pub schema: u32,
    pub accounts: Vec<Account>,
    /// Local reversible lifecycle, deliberately outside the Account identity
    /// used by historical journals, schedules, and group provenance.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) account_lifecycle: Vec<crate::account_lifecycle::LifecycleRecord>,
    /// Local display preference, independent of Account's exact route identity.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pinned_accounts: Vec<Id>,
    /// Optional local display-only sections, not group ownership or routes.
    #[serde(
        default,
        skip_serializing_if = "crate::local_sections::LocalSections::is_default"
    )]
    pub(crate) local_sections: crate::local_sections::LocalSections,
    #[serde(deserialize_with = "deserialize_unique_map")]
    pub conversations: BTreeMap<Id, Conversation>,
    #[serde(default, deserialize_with = "deserialize_unique_map")]
    pub saved_sessions: BTreeMap<String, Conversation>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local_sessions: Vec<crate::sessions::LocalSession>,
    pub rooms: Vec<crate::room::Room>,
    /// Local group display preference; independent of account and room routes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pinned_rooms: Vec<Id>,
    /// Local-only pinned group notes; never part of route or prompt context.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) room_notes: Vec<crate::room_notes::RoomNoteRecord>,
    /// Private local per-bot notes, never route metadata or outbound context.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) account_notes: Vec<crate::account_notes::AccountNoteRecord>,
    /// Private local short facts; never prompt, route, group or export metadata.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) account_facts: Vec<crate::account_facts::AccountFactRecord>,
    /// Local display photos, keyed by exact account ID, never route identity.
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        deserialize_with = "deserialize_unique_map"
    )]
    pub(crate) account_avatars: BTreeMap<Id, crate::account_avatar::AccountAvatarRecord>,

    /// Explicit local Native model/effort preferences, never route or prompt metadata.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) native_model_preferences:
        Vec<crate::native_model_preference::NativeModelPreferenceRecord>,
    #[serde(default)]
    pub mcp_servers: Vec<crate::mcp::Server>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub schedules: Vec<crate::schedule::Schedule>,
    #[serde(default, skip_serializing_if = "crate::slack::State::is_empty")]
    pub slack: crate::slack::State,
    #[serde(
        default,
        skip_serializing_if = "crate::prompts::PromptLibrary::is_empty"
    )]
    pub prompts: crate::prompts::PromptLibrary,
    #[serde(
        default,
        skip_serializing_if = "crate::dot_native_journal::NativeJournal::is_empty"
    )]
    pub native_journal: crate::dot_native_journal::NativeJournal,
    #[serde(
        default,
        skip_serializing_if = "crate::dot_option_send::OptionSendJournal::is_empty"
    )]
    pub(crate) option_send_journal: crate::dot_option_send::OptionSendJournal,
    #[serde(
        default,
        skip_serializing_if = "crate::room_pending_observation::PendingObservationLedger::is_empty"
    )]
    pub group_pending: crate::room_pending_observation::PendingObservationLedger,
    #[serde(
        default,
        skip_serializing_if = "crate::local_settings::LocalSettings::is_default"
    )]
    pub local_settings: crate::local_settings::LocalSettings,
    #[serde(
        default,
        skip_serializing_if = "crate::dot_unsent::UnsentQueue::is_empty"
    )]
    pub dot_unsent: crate::dot_unsent::UnsentQueue,
    #[serde(
        default,
        skip_serializing_if = "crate::dot_tombstone::RemoteTombstones::is_empty"
    )]
    pub(crate) dot_tombstones: crate::dot_tombstone::RemoteTombstones,
}
impl Default for Snapshot {
    fn default() -> Self {
        Self {
            schema: SCHEMA,
            accounts: vec![],
            account_lifecycle: vec![],
            pinned_accounts: vec![],
            local_sections: Default::default(),
            conversations: BTreeMap::new(),
            saved_sessions: BTreeMap::new(),
            local_sessions: vec![],
            rooms: vec![],
            pinned_rooms: vec![],
            room_notes: vec![],
            account_notes: vec![],
            account_facts: vec![],
            account_avatars: BTreeMap::new(),
            native_model_preferences: vec![],
            mcp_servers: vec![],
            schedules: vec![],
            slack: Default::default(),
            prompts: Default::default(),
            native_journal: Default::default(),
            option_send_journal: Default::default(),
            group_pending: Default::default(),
            local_settings: Default::default(),
            dot_unsent: Default::default(),
            dot_tombstones: Default::default(),
        }
    }
}
impl Snapshot {
    pub fn validate(&self) -> Result<()> {
        if self.schema != SCHEMA
            || self.accounts.len() > 512
            || self.rooms.len() > 512
            || self.conversations.len() > 512
            || self.saved_sessions.len() > 2048
        {
            return Err(Error::Limit);
        }
        let mut ids = BTreeSet::new();
        for a in &self.accounts {
            a.validate()?;
            if !ids.insert(a.id) {
                return Err(Error::Conflict);
            }
        }
        if self.pinned_accounts.len() > 512 {
            return Err(Error::Limit);
        }
        let mut pins = BTreeSet::new();
        for &id in &self.pinned_accounts {
            if !ids.contains(&id) || !pins.insert(id) {
                return Err(Error::Conflict);
            }
        }
        self.local_sections.validate(&ids)?;
        for (id, c) in &self.conversations {
            if id != &c.account || !ids.contains(id) || c.messages.len() > 10000 {
                return Err(Error::Conflict);
            }
            validate_messages(&c.messages, &ids)?;
            let a = self.account(c.account)?;
            if c.messages.iter().any(|m| {
                crate::dot_observation::has_verified_created_at(m)
                    && a.remote_room.as_deref().is_none_or(|room| {
                        crate::dot_observation::verified_created_at_ns(m, room).is_none()
                    })
            }) {
                return Err(Error::Conflict);
            }
            if a.provider != Provider::Dot
                && c.messages
                    .iter()
                    .any(|m| m.outbox_reviewed_at_ms.is_some() || m.dot_observation.is_some())
            {
                return Err(Error::Conflict);
            }
            if c.messages.iter().any(|m| {
                m.delivery == Delivery::Sending
                    && m.dot_file_upload
                        .as_ref()
                        .is_some_and(|j| !j.matches_outbound(a, m).unwrap_or(false))
            }) {
                return Err(Error::Conflict);
            }
            if c.messages.iter().any(|m| {
                m.dot_reply_send.as_ref().is_some_and(|j| {
                    !j.route_matches(a)
                        || (m.delivery == Delivery::Sending && !j.matches_outbound(a, m))
                })
            }) {
                return Err(Error::Conflict);
            }
            if c.messages.iter().any(|m| {
                m.dot_image_approval.as_ref().is_some_and(|j| {
                    a.provider != Provider::Dot
                        || j.account != c.account
                        || a.remote_profile.as_deref() != Some(j.profile.as_str())
                        || a.remote_room.as_deref() != Some(j.room.as_str())
                        || a.dot_account_id != j.workspace
                        || (m.delivery == Delivery::Sending
                            && m.image.as_ref().is_none_or(|receipt| {
                                !j.matches(a, &m.text, receipt).unwrap_or(false)
                            }))
                })
            }) {
                return Err(Error::Conflict);
            }
            if c.messages
                .iter()
                .filter_map(|m| m.dot_file_upload.as_ref())
                .any(|j| {
                    a.provider != Provider::Dot
                        || j.account != c.account
                        || Some(j.profile.as_str()) != a.remote_profile.as_deref()
                        || Some(j.room.as_str()) != a.remote_room.as_deref()
                        || j.workspace != a.dot_account_id
                })
            {
                return Err(Error::Conflict);
            }
        }
        for (key, c) in &self.saved_sessions {
            if !key.starts_with(&format!("{}:", c.account))
                || key.len() > 600
                || !ids.contains(&c.account)
                || c.messages.len() > 10000
            {
                return Err(Error::Conflict);
            }
            validate_messages(&c.messages, &ids)?;
            let a = self.account(c.account)?;
            let saved_room = key.strip_prefix(&format!("{}:remote:", c.account));
            if c.messages.iter().any(|m| {
                crate::dot_observation::has_verified_created_at(m)
                    && saved_room.is_none_or(|room| {
                        crate::dot_observation::verified_created_at_ns(m, room).is_none()
                    })
            }) {
                return Err(Error::Conflict);
            }
            if a.provider != Provider::Dot
                && c.messages
                    .iter()
                    .any(|m| m.outbox_reviewed_at_ms.is_some() || m.dot_observation.is_some())
            {
                return Err(Error::Conflict);
            }
            if c.messages.iter().any(|m| {
                m.dot_reply_send.as_ref().is_some_and(|j| {
                    a.provider != Provider::Dot
                        || j.account != c.account
                        || *key != format!("{}:remote:{}", c.account, j.room)
                        || j.workspace != a.dot_account_id
                        || m.delivery == Delivery::Sending
                })
            }) {
                return Err(Error::Conflict);
            }
            if c.messages.iter().any(|m| {
                m.dot_image_approval.as_ref().is_some_and(|j| {
                    a.provider != Provider::Dot
                        || j.account != c.account
                        || *key != format!("{}:remote:{}", c.account, j.room)
                        || j.workspace != a.dot_account_id
                        || m.delivery == Delivery::Sending
                })
            }) {
                return Err(Error::Conflict);
            }
            if c.messages.iter().any(|m| {
                m.delivery == Delivery::Sending
                    && m.dot_file_upload.as_ref().is_some_and(|j| {
                        j.reply_intent.is_some() || j.botark_signed_request.is_some()
                    })
            }) || c
                .messages
                .iter()
                .filter_map(|m| m.dot_file_upload.as_ref())
                .any(|j| {
                    a.provider != Provider::Dot
                        || j.account != c.account
                        || *key != format!("{}:remote:{}", c.account, j.room)
                        || j.workspace != a.dot_account_id
                })
            {
                return Err(Error::Conflict);
            }
        }
        crate::sessions::validate(self)?;
        if self.mcp_servers.len() > 64 {
            return Err(Error::Limit);
        }
        let mut servers = BTreeSet::new();
        for server in &self.mcp_servers {
            server.validate()?;
            if !servers.insert(server.id) {
                return Err(Error::Conflict);
            }
        }
        if self.schedules.len() > crate::schedule::MAX_SCHEDULES {
            return Err(Error::Limit);
        }
        let mut schedule_ids = BTreeSet::new();
        for schedule in &self.schedules {
            schedule.validate()?;
            if !schedule_ids.insert(schedule.id) {
                return Err(Error::Conflict);
            }
        }
        let mut room_ids = BTreeSet::new();
        for room in &self.rooms {
            room.validate(&ids)?;
            crate::room_projected_provenance::validate_for_snapshot(room, self)?;
            if room.messages.iter().any(|m| {
                m.dot_file_upload.is_some()
                    || m.dot_reply_send.is_some()
                    || m.dot_image_approval.is_some()
                    || m.outbox_reviewed_at_ms.is_some()
                    || m.dot_observation.is_some()
            }) {
                return Err(Error::Conflict);
            }
            for (member, delivery) in &room.member_deliveries {
                if !self.messages(*member).iter().any(|m| {
                    m.id == delivery.turn
                        && m.role == Role::User
                        && m.member == Some(*member)
                        && m.delivery == Delivery::Accepted
                        && m.remote_id.as_deref() == Some(delivery.remote_id.as_str())
                }) {
                    return Err(Error::Conflict);
                }
            }
            if !room_ids.insert(room.id) {
                return Err(Error::Conflict);
            }
        }
        if self.pinned_rooms.len() > 512 {
            return Err(Error::Limit);
        }
        let mut room_pins = BTreeSet::new();
        for &id in &self.pinned_rooms {
            if id.is_nil() || !room_ids.contains(&id) || !room_pins.insert(id) {
                return Err(Error::Conflict);
            }
        }
        crate::room_notes::validate_records(&self.room_notes, &room_ids)?;
        crate::account_notes::validate_records(&self.account_notes, &self.accounts)?;
        crate::account_facts::validate_records(&self.account_facts, &self.accounts)?;
        crate::account_avatar::validate_records(&self.account_avatars, &self.accounts)?;
        crate::native_model_preference::validate_records(
            &self.native_model_preferences,
            &self.accounts,
        )?;
        self.slack.validate(&room_ids)?;
        self.prompts.validate()?;
        self.native_journal.validate()?;
        self.option_send_journal.validate_for_snapshot(self)?;
        self.dot_tombstones.validate_for_snapshot(self)?;
        self.group_pending.validate_for_snapshot(self)?;
        self.dot_unsent.validate_for_snapshot(self)?;
        crate::account_lifecycle::validate_for_snapshot(self)?;
        if self
            .native_journal
            .records()
            .iter()
            .any(|r| !ids.contains(&r.account()))
        {
            return Err(Error::Conflict);
        }
        Ok(())
    }
    pub fn merge_group_observation_page(
        &mut self,
        member: Id,
        owner: Id,
        page: crate::dot::HistoryPage,
        observed_ms: u64,
    ) -> Result<crate::room_pending_observation::PendingMerge> {
        let mut next = self.clone();
        let mut pending = std::mem::take(&mut next.group_pending);
        let result = pending.merge_page(&mut next, member, owner, page, observed_ms)?;
        next.group_pending = pending;
        next.validate()?;
        *self = next;
        Ok(result)
    }
    pub fn reconcile_group_observations(&mut self) -> Result<usize> {
        let mut pending = std::mem::take(&mut self.group_pending);
        let result = pending.reconcile_membership(self);
        self.group_pending = pending;
        result
    }
    pub fn add_account(&mut self, a: Account) -> Result<()> {
        a.validate()?;
        if self.accounts.len() >= 512 || self.accounts.iter().any(|x| x.id == a.id) {
            return Err(Error::Conflict);
        }
        if self.accounts.iter().any(|b| {
            crate::room_dispatch_fence::dot_alias(&a, b)
                && (self.is_account_archived(b.id)
                    || self.option_send_journal.active_account(b.id)
                    || !matches!(
                        self.room_owner(b.id),
                        Ok(crate::room_ownership::RoomOwner::Direct)
                    ))
        }) {
            return Err(Error::Conflict);
        }
        self.accounts.push(a);
        Ok(())
    }
    pub fn account(&self, id: Id) -> Result<&Account> {
        self.accounts
            .iter()
            .find(|a| a.id == id)
            .ok_or(Error::NotFound)
    }
    /// Ephemeral, ordered direct-chat presentation rows. This avoids
    /// reconstructing the whole membership map for each account on paint.
    /// Never use a displayed row to authorize a later operation: callbacks
    /// still reacquire active_account/active_account_for from current state.
    pub fn direct_display_roster(&self) -> Vec<DirectDisplayAccount<'_>> {
        let mut seen = BTreeSet::new();
        let mut duplicates = BTreeSet::new();
        let mut blocked: BTreeSet<_> = self
            .rooms
            .iter()
            .flat_map(|r| r.members.iter().copied())
            .collect();
        for account in &self.accounts {
            if !seen.insert(account.id) {
                duplicates.insert(account.id);
            } else if self.is_account_archived(account.id) {
                blocked.insert(account.id);
            }
        }
        // For a direct (not archived/group-owned) account, an exact Dot
        // alias only blocks if the OTHER identity is archived or grouped.
        // Include even malformed/duplicate other accounts just as the
        // singleton fences do; do not require their Account validation.
        let mut profiles = BTreeSet::new();
        let mut rooms = BTreeSet::new();
        for account in &self.accounts {
            if account.provider == Provider::Dot && blocked.contains(&account.id) {
                profiles.extend(account.remote_profile.as_deref());
                rooms.extend(account.remote_room.as_deref());
            }
        }
        let pins: BTreeSet<_> = self.pinned_accounts.iter().copied().collect();
        self.accounts
            .iter()
            .filter(|account| {
                !duplicates.contains(&account.id)
                    && !blocked.contains(&account.id)
                    && (account.provider != Provider::Dot
                        || (!account
                            .remote_profile
                            .as_deref()
                            .is_some_and(|p| profiles.contains(p))
                            && !account
                                .remote_room
                                .as_deref()
                                .is_some_and(|r| rooms.contains(r))))
                    && account.validate().is_ok()
            })
            .map(|account| DirectDisplayAccount {
                snapshot: self,
                account,
                pinned: pins.contains(&account.id),
            })
            .collect()
    }

    /// Whether the exact local account belongs in the pinned direct-bot
    /// grid. Group ownership and ambiguous aliases always hide the tile;
    /// neither changes nor transfers its stored local preference.
    pub fn is_account_pinned(&self, id: Id) -> bool {
        self.pinned_accounts.contains(&id) && self.require_direct_owner(id).is_ok()
    }
    /// Record a user-selected local display preference. It is not a remote
    /// profile pin, a route change, or permission to contact the provider.
    /// The account identity used throughout dispatch/lease guards is untouched.
    pub fn set_account_pinned(&mut self, id: Id, pinned: bool) -> Result<()> {
        self.account(id)?;
        self.require_active_lifecycle(id)?;
        if !pinned {
            self.forget_account_pin(id);
            return Ok(());
        }
        self.require_direct_owner(id)?;
        if self.pinned_accounts.contains(&id) {
            return Ok(());
        }
        if self.pinned_accounts.len() >= 512 {
            return Err(Error::Limit);
        }
        self.pinned_accounts.push(id);
        Ok(())
    }
    /// Exact local ID cleanup to include in a future account-removal
    /// transaction. Does not delete accounts, histories, or credentials.
    pub(crate) fn forget_account_pin(&mut self, id: Id) {
        self.pinned_accounts.retain(|&pinned| pinned != id);
    }
    /// Configuration writes are account-level management, not historical
    /// lookup. An unambiguous group owner is allowed; ambiguous identities
    /// and routes cannot be edited through this low-level helper.
    pub fn account_mut(&mut self, id: Id) -> Result<&mut Account> {
        self.active_account(id, crate::active_route::RouteUse::Management)?;
        if crate::room_dispatch_fence::option_claim_on_route(self, id) {
            return Err(Error::Conflict);
        }
        self.accounts
            .iter_mut()
            .find(|a| a.id == id)
            .ok_or(Error::NotFound)
    }
    /// Preserve a local conversation when selecting a different remote session.
    /// The old and new session identifiers are scoped to one account.
    pub fn switch_remote(&mut self, id: Id, old: Option<&str>, new: &str) -> Result<()> {
        let active = self.active_account(id, crate::active_route::RouteUse::Direct)?;
        if crate::sessions::supported(active.account().provider) {
            return Err(Error::Unsupported);
        }
        if old == Some(new) {
            return Ok(());
        }
        if crate::room_dispatch_fence::option_claim_on_route(self, id) {
            return Err(Error::Conflict);
        }
        if new.is_empty() || new.len() > 256 || self.saved_sessions.len() >= 2048 {
            return Err(Error::Limit);
        }
        let key = |s: &str| format!("{id}:remote:{s}");
        if let Some(previous) = self.conversations.remove(&id) {
            let prior = old.map_or_else(|| format!("{id}:local"), key);
            self.saved_sessions.insert(prior, previous);
        }
        if let Some(saved) = self.saved_sessions.remove(&key(new)) {
            self.conversations.insert(id, saved);
        }
        Ok(())
    }
    pub fn option_send_journal(&self) -> &crate::dot_option_send::OptionSendJournal {
        &self.option_send_journal
    }
    pub fn messages(&self, id: Id) -> &[Message] {
        self.conversations.get(&id).map_or(&[], |c| &c.messages)
    }
    pub fn append(&mut self, id: Id, m: Message) -> Result<Id> {
        self.account(id)?;
        self.require_active_lifecycle(id)?;
        if matches!(m.delivery, Delivery::Pending | Delivery::Sending)
            && crate::room_dispatch_fence::option_claim_on_route(self, id)
        {
            return Err(Error::Conflict);
        }
        let c = self
            .conversations
            .entry(id)
            .or_insert_with(|| Conversation {
                account: id,
                messages: vec![],
            });
        if c.messages.len() >= 10000 || c.messages.iter().any(|n| n.id == m.id) {
            return Err(Error::Limit);
        }
        let mid = m.id;
        c.messages.push(m);
        Ok(mid)
    }
    pub fn transition(&mut self, account: Id, message: Id, next: Delivery) -> Result<()> {
        self.require_active_lifecycle(account)?;
        if next == Delivery::Sending
            && crate::room_dispatch_fence::option_claim_on_route(self, account)
        {
            return Err(Error::Conflict);
        }
        let m = self
            .conversations
            .get_mut(&account)
            .and_then(|c| c.messages.iter_mut().find(|m| m.id == message))
            .ok_or(Error::NotFound)?;
        if m.role != Role::User
            || !matches!(
                (m.delivery, next),
                (Delivery::Pending, Delivery::Sending | Delivery::Cancelled)
                    | (
                        Delivery::Sending,
                        Delivery::Accepted
                            | Delivery::Failed
                            | Delivery::Unknown
                            | Delivery::Cancelled
                    )
            )
        {
            return Err(Error::Conflict);
        }
        m.delivery = next;
        Ok(())
    }
}
pub(crate) fn validate_messages(messages: &[Message], ids: &BTreeSet<Id>) -> Result<()> {
    let mut msg_ids = BTreeSet::new();
    let mut matched_local_ids = BTreeSet::new();
    let mut matched_remote_keys = BTreeSet::new();
    for m in messages {
        // Local file-only rows are accepted only through the typed,
        // nonempty validated manifest below. Never fabricate caption text.
        if (m.text.is_empty() && m.dot_file_upload.is_none() && m.dot_image_approval.is_none())
            || m.text.len() > MAX_TEXT
            || !msg_ids.insert(m.id)
            || m.member.is_some_and(|id| !ids.contains(&id))
            || m.dot_attachments.len() > crate::dot::MAX_ATTACHMENTS
            || (!m.dot_attachments.is_empty()
                && (m.remote_id.is_none()
                    || m.role == Role::System
                    || m.dot_attachments.iter().any(|a| a.validate().is_err())))
            || m.dot_observation.as_ref().is_some_and(|meta| {
                // Transient picker-only wires are consumed before canonical
                // merge. A direct append/save must not erase that provenance
                // through serde(skip) and accidentally persist fake text.
                meta.option_picker_only
                    || meta.validate().is_err()
                    || meta
                        .verified_created_at
                        .as_ref()
                        .is_some_and(|d| !d.matches_display_date(m))
                    || (meta.elicitation.is_some() && m.role != Role::Assistant)
                    || (meta.option_picker.is_some()
                        && (m.role != Role::Assistant
                            || m.member.is_some()
                            || !crate::dot_observation::has_verified_created_at(m)))
                    || m.role == Role::System
                    || m.delivery != Delivery::Accepted
                    || m.remote_id
                        .as_deref()
                        .is_none_or(|id| !crate::dot::valid_id(id))
            })
            || m.outbox_reviewed_at_ms.is_some_and(|at| {
                // Local review time is not a remote timestamp. An exact
                // history read may correct created_at after this review.
                at == 0
                    || m.role != Role::User
                    || m.member.is_some()
                    || m.delivery != Delivery::Unknown
            })
            || m.dot_file_upload.as_ref().is_some_and(|j| {
                j.validate().is_err()
                    || j.reply_intent
                        .as_ref()
                        .is_some_and(|intent| intent.request != m.id || intent.target == m.id)
                    || j.botark_signed_request
                        .is_some_and(|request| request != m.id)
                    || (j.last_failure.is_some() && m.delivery == Delivery::Sending)
                    || !ids.contains(&j.account)
                    || m.role != Role::User
                    || m.member.is_some()
                    || m.image.is_some()
                    || !matches!(
                        m.delivery,
                        Delivery::Sending | Delivery::Accepted | Delivery::Unknown
                    )
                    || (m.delivery == Delivery::Accepted) != m.remote_id.is_some()
                    || m.remote_id
                        .as_ref()
                        .is_some_and(|id| !crate::dot::valid_id(id))
            })
            || m.dot_reply_send.as_ref().is_some_and(|j| {
                j.validate().is_err()
                    || !j.validate_existing_history_match(m)
                    || j.existing_history_match_key().is_some_and(|(id, remote)| {
                        !matched_local_ids.insert(id) || !matched_remote_keys.insert(remote)
                    })
                    || !ids.contains(&j.account)
                    || m.role != Role::User
                    || m.member.is_some()
                    || m.image.is_some()
                    || m.dot_image_approval.is_some()
                    || m.dot_file_upload.is_some()
                    || m.text.trim().is_empty()
                    || !matches!(
                        m.delivery,
                        Delivery::Sending | Delivery::Accepted | Delivery::Unknown
                    )
                    || (m.delivery == Delivery::Accepted) != m.remote_id.is_some()
                    || m.remote_id
                        .as_deref()
                        .is_some_and(|r| !crate::dot::valid_id(r))
            })
            || m.dot_image_approval.as_ref().is_some_and(|j| {
                j.validate().is_err()
                    || !ids.contains(&j.account)
                    || m.role != Role::User
                    || m.member.is_some()
                    || m.dot_file_upload.is_some()
                    || m.image.is_none()
                    || !matches!(
                        m.delivery,
                        Delivery::Sending | Delivery::Accepted | Delivery::Unknown
                    )
                    || (m.delivery == Delivery::Accepted) != m.remote_id.is_some()
                    || m.remote_id
                        .as_deref()
                        .is_some_and(|id| !crate::dot::valid_id(id))
            })
            || m.image
                .as_ref()
                .is_some_and(|i| m.role != Role::User || i.validate().is_err())
        {
            return Err(Error::Conflict);
        }
    }
    Ok(())
}

impl crate::Store {
    /// Ordinary Dot text uses the same durable direct/alias claim fence
    /// as reviewed image/files. Publish only after Store::save succeeds.
    pub fn claim_dot_text_message(
        &self,
        state: &mut Snapshot,
        id: Id,
        message: Message,
    ) -> Result<()> {
        crate::room_dispatch_fence::require_direct_write_idle(state, id)?;
        let account = state
            .active_account(id, crate::active_route::RouteUse::Direct)?
            .account();
        if account.provider != Provider::Dot
            || account.remote_profile.is_none()
            || account.remote_room.is_none()
            || message.id.is_nil()
            || message.role != Role::User
            || message.delivery != Delivery::Sending
            || message.member.is_some()
            || message.remote_id.is_some()
            || message.image.is_some()
            || message.dot_image_approval.is_some()
            || message.dot_file_upload.is_some()
            || message.dot_reply_send.is_some()
            || message.dot_observation.is_some()
            || message.outbox_reviewed_at_ms.is_some()
            || message.final_deliverable
            || !message.dot_attachments.is_empty()
            || message.text.trim().is_empty()
        {
            return Err(Error::Conflict);
        }
        let mut next = state.clone();
        next.append(id, message)?;
        self.save(&next)?;
        *state = next;
        Ok(())
    }
    /// Exact one-shot local Dot image claim. The caller must separately hold
    /// the immutable reviewed PNG; only the receipt and approval persist.
    pub fn claim_dot_image_message(
        &self,
        state: &mut Snapshot,
        id: Id,
        message: Message,
    ) -> Result<()> {
        crate::room_dispatch_fence::require_direct_write_idle(state, id)?;
        let account = state
            .active_account(id, crate::active_route::RouteUse::Direct)?
            .account();
        let receipt = message.image.as_ref().ok_or(Error::Conflict)?;
        let approval = message.dot_image_approval.as_ref().ok_or(Error::Conflict)?;
        if message.delivery != Delivery::Sending
            || message.role != Role::User
            || message.member.is_some()
            || message.remote_id.is_some()
            || message.dot_file_upload.is_some()
            || message.dot_reply_send.is_some()
            || !message.dot_attachments.is_empty()
            || !approval.matches(account, &message.text, receipt)?
        {
            return Err(Error::Conflict);
        }
        let mut next = state.clone();
        next.append(id, message)?;
        self.save(&next)?;
        *state = next;
        Ok(())
    }
    /// An ambiguous upload/message POST is Unknown, never auto-retried.
    pub fn finish_dot_image_message(
        &self,
        state: &mut Snapshot,
        id: Id,
        expected: &Message,
        result: Result<crate::SendOutcome>,
    ) -> Result<crate::SendOutcome> {
        if expected.delivery != Delivery::Sending
            || expected.dot_image_approval.is_none()
            || !state.messages(id).iter().any(|m| m == expected)
        {
            return Err(Error::Conflict);
        }
        let route_current = state
            .active_account(id, crate::active_route::RouteUse::Direct)
            .is_ok_and(|a| {
                expected.dot_image_approval.as_ref().is_some_and(|j| {
                    expected.image.as_ref().is_some_and(|receipt| {
                        j.matches(a.account(), &expected.text, receipt)
                            .unwrap_or(false)
                    })
                })
            });
        let result = match result {
            Ok(_) if !route_current => Err(Error::Conflict),
            Ok(crate::SendOutcome::Accepted {
                remote_id: Some(remote),
            }) if crate::dot::valid_id(&remote)
                && !state
                    .messages(id)
                    .iter()
                    .any(|m| m.remote_id.as_deref() == Some(remote.as_str())) =>
            {
                Ok(crate::SendOutcome::Accepted {
                    remote_id: Some(remote),
                })
            }
            Ok(_) => Err(Error::Protocol),
            Err(e) => Err(e),
        };
        let mut next = state.clone();
        next.transition(
            id,
            expected.id,
            if result.is_ok() {
                Delivery::Accepted
            } else {
                Delivery::Unknown
            },
        )?;
        if let Ok(crate::SendOutcome::Accepted { remote_id }) = &result {
            next.conversations
                .get_mut(&id)
                .and_then(|c| c.messages.iter_mut().find(|m| m.id == expected.id))
                .ok_or(Error::Conflict)?
                .remote_id = remote_id.clone();
        }
        self.save(&next)?;
        *state = next;
        result
    }
    /// Persist one exact Sending journal before the caller is allowed to
    /// dispatch the consumed approval. No files or provider calls occur here.
    pub fn claim_dot_file_message(
        &self,
        state: &mut Snapshot,
        id: Id,
        message: Message,
    ) -> Result<()> {
        crate::room_dispatch_fence::require_direct_write_idle(state, id)?;
        let account = state
            .active_account(id, crate::active_route::RouteUse::Direct)?
            .account();
        let journal = message.dot_file_upload.as_ref().ok_or(Error::Conflict)?;
        if message.delivery != Delivery::Sending
            || message.role != Role::User
            || message.remote_id.is_some()
            || !message.dot_attachments.is_empty()
            || !journal.matches(account, &message.text, &journal.files)?
        {
            return Err(Error::Conflict);
        }
        let mut next = state.clone();
        next.append(id, message)?;
        self.save(&next)?;
        *state = next;
        Ok(())
    }
    pub(crate) fn claim_dot_signed_file_message(
        &self,
        state: &mut Snapshot,
        id: Id,
        message: Message,
    ) -> Result<()> {
        crate::room_dispatch_fence::require_direct_write_idle(state, id)?;
        let account = state
            .active_account(id, crate::active_route::RouteUse::Direct)?
            .account();
        let journal = message.dot_file_upload.as_ref().ok_or(Error::Conflict)?;
        if message.delivery != Delivery::Sending
            || message.role != Role::User
            || message.remote_id.is_some()
            || !message.dot_attachments.is_empty()
            || journal.botark_signed_request != Some(message.id)
            || journal.reply_intent.is_some()
            || !journal.matches_outbound(account, &message)?
        {
            return Err(Error::Conflict);
        }
        let mut next = state.clone();
        next.append(id, message)?;
        self.save(&next)?;
        *state = next;
        Ok(())
    }
    pub(crate) fn claim_dot_reply_file_message(
        &self,
        state: &mut Snapshot,
        id: Id,
        message: Message,
        target: &Message,
    ) -> Result<()> {
        crate::room_dispatch_fence::require_direct_write_idle(state, id)?;
        let account = state
            .active_account(id, crate::active_route::RouteUse::Direct)?
            .account();
        let journal = message.dot_file_upload.as_ref().ok_or(Error::Conflict)?;
        let intent = journal.reply_intent.as_ref().ok_or(Error::Conflict)?;
        if message.delivery != Delivery::Sending
            || message.role != Role::User
            || message.member.is_some()
            || message.remote_id.is_some()
            || message.image.is_some()
            || message.dot_image_approval.is_some()
            || message.dot_reply_send.is_some()
            || message.dot_observation.is_some()
            || message.outbox_reviewed_at_ms.is_some()
            || message.final_deliverable
            || !message.dot_attachments.is_empty()
            || !journal.matches_outbound(account, &message)?
            || !intent.matches_target(target)
            || crate::dot_reply_send::exact_target(state, account, target.id)? != target
        {
            return Err(Error::Conflict);
        }
        let mut next = state.clone();
        next.append(id, message)?;
        self.save(&next)?;
        *state = next;
        Ok(())
    }
    /// Correlate only the original pending journal. Every unconfirmed network
    /// result becomes Unknown, never automatically retried. If persistence
    /// fails, the durable Sending row recovers as Unknown after restart.
    pub fn finish_dot_file_message(
        &self,
        state: &mut Snapshot,
        id: Id,
        expected: &Message,
        result: Result<crate::SendOutcome>,
    ) -> Result<crate::SendOutcome> {
        if expected
            .dot_file_upload
            .as_ref()
            .is_some_and(|j| j.reply_intent.is_some() || j.botark_signed_request.is_some())
        {
            return Err(Error::Conflict);
        }
        self.finish_dot_file_message_inner(state, id, expected, result, None)
    }
    pub fn finish_dot_file_report(
        &self,
        state: &mut Snapshot,
        id: Id,
        expected: &Message,
        report: crate::dot_upload::FileSendReport,
    ) -> Result<crate::SendOutcome> {
        if !report.matches(expected)
            || expected
                .dot_file_upload
                .as_ref()
                .is_some_and(|j| j.reply_intent.is_some() || j.botark_signed_request.is_some())
        {
            return Err(Error::Conflict);
        }
        let (result, diagnostic) = report.split();
        self.finish_dot_file_message_inner(state, id, expected, result, diagnostic)
    }
    pub(crate) fn finish_dot_file_message_inner(
        &self,
        state: &mut Snapshot,
        id: Id,
        expected: &Message,
        result: Result<crate::SendOutcome>,
        diagnostic: Option<crate::dot_upload::FileSendDiagnostic>,
    ) -> Result<crate::SendOutcome> {
        if expected.delivery != Delivery::Sending
            || expected.dot_file_upload.is_none()
            || !state.messages(id).iter().any(|m| m == expected)
        {
            return Err(Error::Conflict);
        }
        let route_current = state
            .active_account(id, crate::active_route::RouteUse::Direct)
            .is_ok_and(|active| {
                expected.dot_file_upload.as_ref().is_some_and(|journal| {
                    journal
                        .matches_outbound(active.account(), expected)
                        .unwrap_or(false)
                })
            });
        let result = match result {
            Ok(_) if !route_current => Err(Error::Conflict),
            Ok(crate::SendOutcome::Accepted {
                remote_id: Some(remote),
            }) if crate::dot::valid_id(&remote)
                && !state
                    .messages(id)
                    .iter()
                    .any(|m| m.remote_id.as_deref() == Some(remote.as_str())) =>
            {
                Ok(crate::SendOutcome::Accepted {
                    remote_id: Some(remote),
                })
            }
            Ok(_) => Err(Error::Protocol),
            Err(e) => Err(e),
        };
        let mut next = state.clone();
        next.transition(
            id,
            expected.id,
            if result.is_ok() {
                Delivery::Accepted
            } else {
                Delivery::Unknown
            },
        )?;
        if let Ok(crate::SendOutcome::Accepted { remote_id }) = &result {
            next.conversations
                .get_mut(&id)
                .and_then(|c| c.messages.iter_mut().find(|m| m.id == expected.id))
                .ok_or(Error::Conflict)?
                .remote_id = remote_id.clone();
        }
        if let Some(diagnostic) = diagnostic {
            if result.is_ok() {
                return Err(Error::Conflict);
            }
            let journal = next
                .conversations
                .get_mut(&id)
                .and_then(|c| c.messages.iter_mut().find(|m| m.id == expected.id))
                .and_then(|m| m.dot_file_upload.as_mut())
                .ok_or(Error::Conflict)?;
            diagnostic.validate(journal.files.len())?;
            journal.last_failure = Some(diagnostic);
        }
        self.save(&next)?;
        *state = next;
        result
    }
}

impl Snapshot {
    /// A group pin is only a local display preference, including archived
    /// empty groups. It never changes membership or transfers an account pin.
    pub fn is_room_pinned(&self, id: Id) -> bool {
        !id.is_nil()
            && self.pinned_rooms.contains(&id)
            && self.rooms.iter().filter(|room| room.id == id).count() == 1
    }

    /// Compare the exact painted prior value before changing a local pin.
    /// An old action cannot silently toggle the newer preference.
    pub fn set_room_pinned(&mut self, id: Id, expected: bool, desired: bool) -> Result<()> {
        if id.is_nil() {
            return Err(Error::Invalid("group pin ID"));
        }
        let mut rooms = self.rooms.iter().filter(|room| room.id == id);
        if rooms.next().is_none() {
            return Err(Error::NotFound);
        }
        if rooms.next().is_some() {
            return Err(Error::Conflict);
        }
        let count = self
            .pinned_rooms
            .iter()
            .filter(|pinned| **pinned == id)
            .count();
        if count > 1 || (count == 1) != expected {
            return Err(Error::Conflict);
        }
        if desired == expected {
            return Ok(());
        }
        if desired {
            if self.pinned_rooms.len() >= 512 {
                return Err(Error::Limit);
            }
            self.pinned_rooms.push(id);
        } else {
            self.pinned_rooms.retain(|pinned| *pinned != id);
        }
        Ok(())
    }
}

#[cfg(test)]
mod account_pin_tests {
    use super::*;
    use crate::{RoomMode, Store};
    use serde_json::json;

    fn account(state: &mut Snapshot, name: &str) -> Id {
        let account = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        let id = account.id;
        state.add_account(account).unwrap();
        id
    }

    #[test]
    fn legacy_snapshot_defaults_to_unpinned_and_does_not_infer_remote_pins() {
        let mut state = Snapshot::default();
        let id = account(&mut state, "Bot");
        state.account_mut(id).unwrap().remote_profile = Some("remote-profile".into());
        state.account_mut(id).unwrap().remote_room = Some("remote-room".into());
        let json = serde_json::to_value(&state).unwrap();
        assert!(json.get("pinned_accounts").is_none());
        let mut restored: Snapshot = serde_json::from_value(json).unwrap();
        restored.validate().unwrap();
        assert!(!restored.is_account_pinned(id));
        let original = restored.account(id).unwrap().clone();
        restored.set_account_pinned(id, true).unwrap();
        restored.set_account_pinned(id, true).unwrap();
        assert_eq!(restored.account(id).unwrap(), &original);
        assert_eq!(restored.pinned_accounts, vec![id]);
        assert!(restored.is_account_pinned(id));
        restored.set_account_pinned(id, false).unwrap();
        assert!(
            serde_json::to_value(&restored)
                .unwrap()
                .get("pinned_accounts")
                .is_none()
        );
    }

    #[test]
    fn pins_follow_exact_local_identity_across_rename_and_same_named_accounts() {
        let mut state = Snapshot::default();
        let id = account(&mut state, "Bot");
        let same_name = account(&mut state, "Bot");
        state.set_account_pinned(id, true).unwrap();
        state.account_mut(id).unwrap().name = "Renamed".into();
        assert!(state.is_account_pinned(id));
        assert!(!state.is_account_pinned(same_name));
        let absent = Id::new_v4();
        assert!(!state.is_account_pinned(absent));
        assert!(matches!(
            state.set_account_pinned(absent, true),
            Err(Error::NotFound)
        ));
        assert!(matches!(
            state.set_account_pinned(absent, false),
            Err(Error::NotFound)
        ));
        state.validate().unwrap();
    }

    #[test]
    fn group_ownership_hides_local_pin_without_transferring_it() {
        let mut state = Snapshot::default();
        let direct = account(&mut state, "Pinned");
        let other = account(&mut state, "Not pinned");
        state.set_account_pinned(direct, true).unwrap();
        let group = state
            .create_owned_room("Group", vec![direct, other], RoomMode::Manual)
            .unwrap();
        assert!(!state.is_account_pinned(direct));
        assert!(!state.is_account_pinned(other));
        assert!(!state.is_account_pinned(group));
        assert!(matches!(
            state.set_account_pinned(other, true),
            Err(Error::Conflict)
        ));
        assert_eq!(state.pinned_accounts, vec![direct]);
        state.validate().unwrap();
        let serialized = serde_json::to_string(&state).unwrap();
        let mut reopened: Snapshot = serde_json::from_str(&serialized).unwrap();
        assert!(!reopened.is_account_pinned(direct));
        reopened.remove_owned_member(group, direct).unwrap();
        assert!(reopened.is_account_pinned(direct));
        assert!(!reopened.is_account_pinned(other));
        reopened.validate().unwrap();
    }

    #[test]
    fn dangling_duplicate_and_oversize_pins_fail_snapshot_validation() {
        let mut state = Snapshot::default();
        let id = account(&mut state, "Pinned");
        let raw = serde_json::to_value(&state).unwrap();
        for invalid in [json!([Id::new_v4()]), json!([id, id])] {
            let mut candidate = raw.clone();
            candidate["pinned_accounts"] = invalid;
            let decoded: Snapshot = serde_json::from_value(candidate).unwrap();
            assert!(matches!(decoded.validate(), Err(Error::Conflict)));
        }
        let mut candidate = raw;
        candidate["pinned_accounts"] = json!(vec![id; 513]);
        let decoded: Snapshot = serde_json::from_value(candidate).unwrap();
        assert!(matches!(decoded.validate(), Err(Error::Limit)));
    }

    #[test]
    fn exact_delete_cleanup_removes_pin_without_inheriting_on_recreation() {
        let mut state = Snapshot::default();
        let id = account(&mut state, "Pinned");
        let other = account(&mut state, "Other");
        state.set_account_pinned(id, true).unwrap();
        state.set_account_pinned(other, true).unwrap();
        // No account-removal workflow exists yet. Simulate a local metadata
        // deletion transaction: dangling pins must never silently persist.
        state.accounts.retain(|a| a.id != id);
        assert!(matches!(state.validate(), Err(Error::Conflict)));
        state.forget_account_pin(id);
        state.validate().unwrap();
        let recreated = account(&mut state, "Pinned");
        assert_ne!(recreated, id);
        assert!(!state.is_account_pinned(recreated));
        assert!(state.is_account_pinned(other));
    }

    #[test]
    fn durable_pin_save_is_atomic_and_reopens_exact_preference() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut state = store.load().unwrap();
        let id = account(&mut state, "Pinned");
        store.save(&state).unwrap();
        let baseline = serde_json::to_value(&state).unwrap();
        store.save_account_pin(&mut state, id, true).unwrap();
        assert!(state.is_account_pinned(id));
        let mut value = serde_json::to_value(store.load().unwrap()).unwrap();
        assert_eq!(
            value.as_object_mut().unwrap().remove("pinned_accounts"),
            Some(json!([id]))
        );
        assert_eq!(value, baseline);
        drop(store);
        let unlocked = Store::new(path.clone());
        assert!(matches!(
            unlocked.save_account_pin(&mut state, id, false),
            Err(Error::WorkspaceLocked)
        ));
        assert!(state.is_account_pinned(id));
        let store = Store::new(path).lock().unwrap();
        let mut reopened = store.load().unwrap();
        assert!(reopened.is_account_pinned(id));
        store.save_account_pin(&mut reopened, id, false).unwrap();
        assert!(!store.load().unwrap().is_account_pinned(id));
    }
}

#[cfg(test)]
mod direct_display_roster_tests {
    use super::*;
    use crate::{Room, RoomMode, active_route::RouteUse};

    fn account(name: &str) -> Account {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(format!("profile-{name}"));
        a.remote_room = Some(format!("room-{name}"));
        a
    }

    fn lifecycle(state: &mut Snapshot, id: Id, revision: Id, value: &str) {
        state.account_lifecycle.push(
            serde_json::from_value(serde_json::json!({
                "account": id,
                "revision": revision,
                "state": value,
            }))
            .unwrap(),
        );
    }

    fn oracle(state: &Snapshot) -> Vec<(Id, bool)> {
        state
            .accounts
            .iter()
            .filter(|a| state.active_account_for(a, RouteUse::Direct).is_ok())
            .map(|a| (a.id, state.is_account_pinned(a.id)))
            .collect()
    }

    fn compare(state: &Snapshot) -> Vec<(Id, bool)> {
        let actual = state
            .direct_display_roster()
            .into_iter()
            .map(|row| {
                assert!(std::ptr::eq(row.snapshot(), state));
                (row.account().id, row.pinned())
            })
            .collect::<Vec<_>>();
        assert_eq!(actual, oracle(state));
        actual
    }

    #[test]
    fn direct_display_roster_matches_gate_for_aliases_lifecycle_and_invalid_records() {
        let mut state = Snapshot::default();
        let (a, mut b, c, d, e, f, g, h) = (
            account("a"),
            account("b"),
            account("c"),
            account("d"),
            account("e"),
            account("f"),
            account("g"),
            account("h"),
        );
        b.remote_profile = a.remote_profile.clone();
        state.accounts = vec![
            a.clone(),
            b.clone(),
            c.clone(),
            d.clone(),
            e.clone(),
            f.clone(),
            g.clone(),
            h.clone(),
        ];
        state.pinned_accounts.extend([a.id, b.id, c.id, d.id, g.id]);
        state.validate().unwrap();
        // Separate direct aliases remain visible, existing exact direct-owned
        // pins remain in stable account order.
        assert_eq!(compare(&state).len(), 8);
        // Grouped alias is hidden from all direct surfaces including pinned.
        let mut grouped = state.clone();
        grouped
            .rooms
            .push(Room::new("group", vec![a.id], RoomMode::Manual).unwrap());
        grouped.validate().unwrap();
        assert_eq!(compare(&grouped).len(), 6);
        // Malformed repeated same-group membership or second group cannot
        // resurrect a grouped account or its alias.
        grouped.rooms[0].members.push(a.id);
        compare(&grouped);
        grouped
            .rooms
            .push(Room::new("duplicate group", vec![a.id], RoomMode::Manual).unwrap());
        compare(&grouped);
        // Archive and restored revisions, with intentionally malformed
        // lifecycle records. Alias matching remains exact profile OR room.
        let mut archived = state.clone();
        lifecycle(&mut archived, c.id, Id::new_v4(), "archived");
        lifecycle(&mut archived, d.id, Id::new_v4(), "active");
        archived.validate().unwrap();
        assert_eq!(compare(&archived).len(), 7);
        archived.accounts[4].remote_room = c.remote_room.clone();
        archived.accounts[4].dot_account_id = Some("other-workspace".into());
        assert_eq!(compare(&archived).len(), 6);
        lifecycle(&mut archived, d.id, Id::new_v4(), "active");
        lifecycle(&mut archived, f.id, Id::nil(), "active");
        archived.accounts[6].remote_profile = f.remote_profile.clone();
        archived.accounts[7].name.clear();
        assert_eq!(compare(&archived), vec![(a.id, true), (b.id, true)]);
        // Duplicate IDs excluded as candidate but still participate as
        // OTHER aliases when they have a blocking membership/lifecycle.
        let mut duplicate = state.clone();
        let mut dup = c.clone();
        dup.remote_profile = a.remote_profile.clone();
        duplicate.accounts.push(dup);
        assert_eq!(compare(&duplicate).len(), 7);
        duplicate
            .rooms
            .push(Room::new("group", vec![c.id, Id::new_v4()], RoomMode::Manual).unwrap());
        assert_eq!(compare(&duplicate).len(), 5);
        // Non-Dot account with overlapping profile is not a Dot alias.
        let mut non_dot = state;
        non_dot.accounts[1].provider = Provider::MetaMuse;
        non_dot
            .rooms
            .push(Room::new("group", vec![a.id], RoomMode::Manual).unwrap());
        assert_eq!(compare(&non_dot).len(), 7);
    }

    #[test]
    fn direct_display_roster_valid_limit_fixture_includes_exact_pin_order() {
        let mut state = Snapshot::default();
        for n in 0..512 {
            let a = account(&format!("bot-{n}"));
            if n < 256 {
                state
                    .rooms
                    .push(Room::new(&format!("group-{n}"), vec![a.id], RoomMode::Manual).unwrap());
            }
            if n % 3 == 0 {
                // Retained hidden preferences can also stay pinned.
                state.pinned_accounts.push(a.id);
            }
            if (256..320).contains(&n) {
                lifecycle(&mut state, a.id, Id::new_v4(), "archived");
            }
            state.accounts.push(a);
        }
        state.validate().unwrap();
        let expected = compare(&state);
        assert_eq!(expected.len(), 192);
        assert_eq!(expected.first().unwrap().0, state.accounts[320].id);
        assert_eq!(expected.last().unwrap().0, state.accounts[511].id);
        assert_eq!(expected.iter().filter(|(_, p)| *p).count(), 64);
    }
}
