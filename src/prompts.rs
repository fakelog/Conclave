//! Local plain-text prompt library adapted from BotArk MIT:
//! src/shared/promptTemplates.ts and src/main/promptTemplates/promptTemplateStore.ts.
//! No network or clipboard access. Placeholder syntax is literal in this
//! initial subset; insertion only prepares a user-reviewable draft.
use crate::{Error, Id, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const MAX_TEMPLATES: usize = 200;
pub const MAX_BODY_BYTES: usize = 16 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PromptDraft {
    pub title: String,
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<String>,
}

fn unsafe_label(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}
fn label(s: &str, max: usize) -> bool {
    !s.is_empty() && s == s.trim() && s.chars().count() <= max && !s.chars().any(unsafe_label)
}
fn trigger(s: &str) -> bool {
    label(s, 64)
        && s == s.to_lowercase()
        && s.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
}
fn optional_label(value: Option<String>) -> Option<String> {
    value.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}
impl PromptDraft {
    pub fn new(
        title: &str,
        body: &str,
        description: Option<String>,
        category: Option<String>,
        alias: Option<String>,
    ) -> Result<Self> {
        let draft = Self {
            title: title.trim().into(),
            body: body.into(),
            description: optional_label(description),
            category: optional_label(category),
            trigger: optional_label(alias)
                .map(|s| s.trim_start_matches('/').to_lowercase())
                .filter(|s| !s.is_empty()),
        };
        draft.validate()?;
        Ok(draft)
    }
    pub fn validate(&self) -> Result<()> {
        if !label(&self.title, 120)
            || self.body.trim().is_empty()
            || self.body.len() > MAX_BODY_BYTES
            || self.body.contains('\0')
            || self.description.as_ref().is_some_and(|s| !label(s, 500))
            || self.category.as_ref().is_some_and(|s| !label(s, 60))
            || self.trigger.as_ref().is_some_and(|s| !trigger(s))
        {
            return Err(Error::Invalid("prompt template"));
        }
        Ok(())
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PromptTemplate {
    pub id: Id,
    pub draft: PromptDraft,
    pub pinned: bool,
    pub usage_count: u64,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PromptLibrary {
    templates: Vec<PromptTemplate>,
}
impl PromptLibrary {
    pub fn is_empty(&self) -> bool {
        self.templates.is_empty()
    }
    pub fn validate(&self) -> Result<()> {
        if self.templates.len() > MAX_TEMPLATES {
            return Err(Error::Limit);
        }
        let mut ids = BTreeSet::new();
        let mut aliases = BTreeSet::new();
        for t in &self.templates {
            t.draft.validate()?;
            if t.id.is_nil()
                || t.updated_at_ms < t.created_at_ms
                || !ids.insert(t.id)
                || t.draft.trigger.as_ref().is_some_and(|s| !aliases.insert(s))
            {
                return Err(Error::Conflict);
            }
        }
        Ok(())
    }
    pub fn get(&self, id: Id) -> Result<&PromptTemplate> {
        self.templates
            .iter()
            .find(|t| t.id == id)
            .ok_or(Error::NotFound)
    }
    /// Prepare an editable new template, following BotArk's duplicate suffix
    /// convention. No template or usage metadata is changed until create.
    pub fn duplicate_draft(&self, expected: &PromptTemplate) -> Result<PromptDraft> {
        if self.get(expected.id)? != expected {
            return Err(Error::Conflict);
        }
        if self.templates.len() >= MAX_TEMPLATES {
            return Err(Error::Limit);
        }
        let mut draft = expected.draft.clone();
        const TITLE_SUFFIX: &str = " (copy)";
        let title: String = draft
            .title
            .chars()
            .take(120 - TITLE_SUFFIX.chars().count())
            .collect();
        draft.title = format!("{}{TITLE_SUFFIX}", title.trim_end());
        if let Some(source) = &draft.trigger {
            let taken: BTreeSet<_> = self
                .templates
                .iter()
                .filter_map(|t| t.draft.trigger.as_deref())
                .collect();
            draft.trigger = (1..=999).find_map(|n| {
                let suffix = if n == 1 {
                    "-copy".to_owned()
                } else {
                    format!("-copy-{n}")
                };
                let stem: String = source.chars().take(64 - suffix.chars().count()).collect();
                let candidate = format!("{stem}{suffix}");
                (!taken.contains(candidate.as_str())).then_some(candidate)
            });
            if draft.trigger.is_none() {
                return Err(Error::Limit);
            }
        }
        draft.validate()?;
        Ok(draft)
    }
    pub fn create(&mut self, draft: PromptDraft, now: u64) -> Result<Id> {
        draft.validate()?;
        if self.templates.len() >= MAX_TEMPLATES {
            return Err(Error::Limit);
        }
        self.check_alias(&draft, None)?;
        let id = Id::new_v4();
        self.templates.push(PromptTemplate {
            id,
            draft,
            pinned: false,
            usage_count: 0,
            created_at_ms: now,
            updated_at_ms: now,
        });
        Ok(id)
    }
    fn check_alias(&self, draft: &PromptDraft, except: Option<Id>) -> Result<()> {
        if draft.trigger.is_some()
            && self
                .templates
                .iter()
                .any(|t| Some(t.id) != except && t.draft.trigger == draft.trigger)
        {
            return Err(Error::Conflict);
        }
        Ok(())
    }
    pub fn update(&mut self, id: Id, draft: PromptDraft, now: u64) -> Result<()> {
        draft.validate()?;
        self.check_alias(&draft, Some(id))?;
        let t = self
            .templates
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or(Error::NotFound)?;
        t.draft = draft;
        t.updated_at_ms = t.updated_at_ms.max(now);
        Ok(())
    }
    pub fn pin(&mut self, id: Id, pinned: bool, now: u64) -> Result<()> {
        let t = self
            .templates
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or(Error::NotFound)?;
        t.pinned = pinned;
        t.updated_at_ms = t.updated_at_ms.max(now);
        Ok(())
    }
    pub fn delete(&mut self, id: Id) -> Result<()> {
        let i = self
            .templates
            .iter()
            .position(|t| t.id == id)
            .ok_or(Error::NotFound)?;
        self.templates.remove(i);
        Ok(())
    }
    /// Rank exact alias, alias prefix, and bounded substring matches, followed
    /// by pinned templates and usage count. No regex or external search.
    pub fn search(&self, query: &str) -> Result<Vec<&PromptTemplate>> {
        if query.len() > 512 {
            return Err(Error::Limit);
        }
        let q = query.trim().trim_start_matches('/').to_lowercase();
        let mut results = Vec::new();
        for t in &self.templates {
            let d = &t.draft;
            let alias = d.trigger.as_deref().unwrap_or_default();
            let score = if q.is_empty() {
                1
            } else if alias == q {
                4
            } else if alias.starts_with(&q) {
                3
            } else if d.title.to_lowercase().contains(&q)
                || d.description
                    .as_deref()
                    .unwrap_or_default()
                    .to_lowercase()
                    .contains(&q)
                || d.category
                    .as_deref()
                    .unwrap_or_default()
                    .to_lowercase()
                    .contains(&q)
                || alias.contains(&q)
                || d.body
                    .chars()
                    .take(2048)
                    .collect::<String>()
                    .to_lowercase()
                    .contains(&q)
            {
                2
            } else {
                0
            };
            if score > 0 {
                results.push((score, t));
            }
        }
        results.sort_by(|(a, x), (b, y)| {
            b.cmp(a)
                .then(y.pinned.cmp(&x.pinned))
                .then(y.usage_count.cmp(&x.usage_count))
                .then(x.draft.title.cmp(&y.draft.title))
                .then(x.id.cmp(&y.id))
        });
        Ok(results.into_iter().map(|(_, t)| t).collect())
    }
    /// Record an explicit local template selection after the caller has
    /// validated its exact draft replacement. Never edits the template text,
    /// reads external context, or authorizes a send.
    pub fn record_reviewed_selection(&mut self, expected: &PromptTemplate) -> Result<()> {
        let t = self
            .templates
            .iter_mut()
            .find(|t| t.id == expected.id)
            .ok_or(Error::NotFound)?;
        if t != expected {
            return Err(Error::Conflict);
        }
        t.usage_count = t.usage_count.checked_add(1).ok_or(Error::Limit)?;
        Ok(())
    }
    /// Explicit draft insertion only. Never overwrite a draft and never
    /// expand a token with clipboard, account, date or credential data.
    pub fn copy_into_empty_draft(&mut self, id: Id, current: &str) -> Result<String> {
        if !current.is_empty() {
            return Err(Error::Conflict);
        }
        let t = self
            .templates
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or(Error::NotFound)?;
        let next = t.usage_count.checked_add(1).ok_or(Error::Limit)?;
        let body = t.draft.body.clone();
        t.usage_count = next;
        Ok(body)
    }
}

// BotArk v1 JSON export/import, adapted from MIT promptStore.ts
// exportPromptTemplatesJson / parseImportedPromptTemplates and
// promptTemplateStore.ts importMany. No provider/clipboard/context access.
mod transfer {
    use super::*;
    use crate::{Snapshot, Store, export::PinnedOutput};
    use serde::{Deserialize, Serialize};
    use std::{
        io::Read,
        path::{Component, Path, PathBuf},
        sync::OnceLock,
    };

    pub const MAX_PROMPT_JSON_BYTES: usize = 4 * 1024 * 1024;
    const MAX_JS_INTEGER: u64 = (1 << 53) - 1;

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct IncomingDocument {
        version: u8,
        templates: BoundedTemplates,
    }
    struct BoundedTemplates(Vec<IncomingTemplate>);
    impl<'de> Deserialize<'de> for BoundedTemplates {
        fn deserialize<D: serde::Deserializer<'de>>(
            deserializer: D,
        ) -> std::result::Result<Self, D::Error> {
            struct Visitor;
            impl<'de> serde::de::Visitor<'de> for Visitor {
                type Value = BoundedTemplates;
                fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    formatter.write_str("array of at most 200 prompt templates")
                }
                fn visit_seq<A: serde::de::SeqAccess<'de>>(
                    self,
                    mut seq: A,
                ) -> std::result::Result<Self::Value, A::Error> {
                    let mut rows = Vec::new();
                    while rows.len() < MAX_TEMPLATES {
                        match seq.next_element()? {
                            Some(row) => rows.push(row),
                            None => return Ok(BoundedTemplates(rows)),
                        }
                    }
                    if seq.next_element::<serde::de::IgnoredAny>()?.is_some() {
                        return Err(serde::de::Error::custom("too many prompt templates"));
                    }
                    Ok(BoundedTemplates(rows))
                }
            }
            deserializer.deserialize_seq(Visitor)
        }
    }
    fn json_error(error: serde_json::Error) -> Error {
        // Constant count-bound error only; never include untrusted JSON in
        // the user-visible error or diagnostic.
        if error.to_string().starts_with("too many prompt templates") {
            Error::Limit
        } else {
            Error::Invalid("prompt JSON")
        }
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct IncomingTemplate {
        id: Option<String>,
        title: String,
        body: Option<String>,
        content: Option<String>,
        description: Option<String>,
        trigger: Option<String>,
        category: Option<String>,
        // Accepted source metadata for BotArk compatibility. This is not
        // restored: upstream importMany creates new local, unpinned drafts.
        pinned: Option<bool>,
        usage_count: Option<u64>,
        built_in: Option<bool>,
        created_at: Option<u64>,
        updated_at: Option<u64>,
    }
    #[derive(Serialize)]
    struct OutgoingDocument<'a> {
        version: u8,
        templates: Vec<OutgoingTemplate<'a>>,
    }
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct OutgoingTemplate<'a> {
        id: Id,
        title: &'a str,
        body: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        description: Option<&'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        trigger: Option<&'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        category: Option<&'a str>,
        pinned: bool,
        usage_count: u64,
        created_at: u64,
        updated_at: u64,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize)]
    pub struct PromptImportSummary {
        pub source: PathBuf,
        pub bytes: usize,
        pub source_sha256: String,
        pub library_sha256: String,
        pub approval_sha256: String,
        pub additions: usize,
        /// Strict all-or-nothing policy never silently skips conflicts.
        pub skipped: usize,
        pub existing_count: usize,
    }
    #[derive(Debug, Clone, PartialEq, Eq, Serialize)]
    pub struct PromptExportSummary {
        pub destination: PathBuf,
        pub bytes: usize,
        pub template_count: usize,
        pub library_sha256: String,
        pub export_sha256: String,
        pub approval_sha256: String,
    }
    /// Exact local import draft, not a restore. Source IDs, usages, pins and
    /// timestamps are not installed; explicit confirmation adds fresh drafts.
    /// Non-clone, private contents and no Debug output.
    pub struct PromptImportReview {
        summary: PromptImportSummary,
        base: PromptLibrary,
        drafts: Vec<PromptDraft>,
    }
    /// Exact reviewed export bytes and an exclusive pinned output parent.
    /// Non-clone and no Debug output containing private template bodies.
    pub struct PromptExportReview {
        summary: PromptExportSummary,
        base: PromptLibrary,
        bytes: Vec<u8>,
        output: PinnedOutput,
    }

    fn json_path(path: &Path) -> Result<&str> {
        let raw = path
            .to_str()
            .ok_or(Error::Invalid("UTF-8 prompt JSON path"))?;
        if !path.is_absolute()
            || path.extension().and_then(|s| s.to_str()) != Some("json")
            || raw.len() > 4096
            || raw.chars().any(char::is_control)
            || path.components().any(|c| {
                matches!(
                    c,
                    Component::ParentDir | Component::CurDir | Component::Prefix(_)
                )
            })
        {
            return Err(Error::Invalid("absolute prompt JSON path"));
        }
        Ok(raw)
    }
    fn read_json(path: &Path) -> Result<Vec<u8>> {
        json_path(path)?;
        // Descriptor-walk/no symlinks/nonblocking/regular-file check on Linux,
        // same existing pinned local file primitive as workspace context.
        let file = crate::workspace::read_pinned(path)?;
        if file.metadata().map_err(|_| Error::Local)?.len() > MAX_PROMPT_JSON_BYTES as u64 {
            return Err(Error::Limit);
        }
        let mut bytes = Vec::new();
        file.take(MAX_PROMPT_JSON_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| Error::Local)?;
        if bytes.len() > MAX_PROMPT_JSON_BYTES {
            return Err(Error::Limit);
        }
        Ok(bytes)
    }
    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }
    fn sha256(bytes: &[u8]) -> String {
        hex(ring::digest::digest(&ring::digest::SHA256, bytes).as_ref())
    }
    fn approval(
        domain: &[u8],
        path: &Path,
        content_sha: &str,
        library_sha: &str,
    ) -> Result<String> {
        let path = json_path(path)?;
        let mut context = ring::digest::Context::new(&ring::digest::SHA256);
        for part in [
            domain,
            path.as_bytes(),
            content_sha.as_bytes(),
            library_sha.as_bytes(),
        ] {
            context.update(&(part.len() as u64).to_be_bytes());
            context.update(part);
        }
        Ok(hex(context.finish().as_ref()))
    }
    fn library_sha256(library: &PromptLibrary) -> Result<String> {
        library.validate()?;
        Ok(sha256(
            &serde_json::to_vec(library).map_err(|_| Error::Local)?,
        ))
    }

    // Upstream token scanner semantics for the import boundary: escaped,
    // nested and malformed candidates are literal, reserved context/cursor
    // names do not count toward the 20 user-variable limit. The desktop
    // manual fill form may additionally limit explicitly entered contexts.
    fn check_variables(body: &str) -> Result<()> {
        static NAMES: OnceLock<regex::Regex> = OnceLock::new();
        let pattern = NAMES.get_or_init(|| {
            regex::Regex::new(r"\A[\p{L}\p{M}\p{N}_][\p{L}\p{M}\p{N}_ .-]*\z")
                .expect("constant BotArk variable regex")
        });
        let mut seen = BTreeSet::new();
        let mut pos = 0;
        while let Some(relative) = body[pos..].find("{{") {
            let open = pos + relative;
            if open > pos && body.as_bytes()[open - 1] == b'\\' {
                pos = open + 2;
                continue;
            }
            let Some(relative_close) = body[open + 2..].find("}}") else {
                break;
            };
            let close = open + 2 + relative_close;
            let raw = &body[open + 2..close];
            if raw.contains("{{") {
                pos = open + 2;
                continue;
            }
            let name = raw.trim();
            if name.chars().count() <= 64
                && pattern.is_match(name)
                && !matches!(name, "date" | "bot" | "clipboard" | "cursor")
                && seen.insert(name)
                && seen.len() > 20
            {
                return Err(Error::Limit);
            }
            pos = close + 2;
        }
        Ok(())
    }
    fn valid_source_id(id: &str) -> bool {
        !id.is_empty()
            && id == id.trim()
            && id.encode_utf16().count() <= 128
            && !id.chars().any(super::unsafe_label)
    }
    fn parse_additions(bytes: &[u8], base: &PromptLibrary) -> Result<Vec<PromptDraft>> {
        if bytes.len() > MAX_PROMPT_JSON_BYTES {
            return Err(Error::Limit);
        }
        // The canonical export is v1; BotArk also accepts a legacy JSON
        // array and the content field alias. Typed deserialization rejects
        // duplicate JSON keys, ambiguous body/content, unknown field names,
        // invalid UTF-8, malformed values and trailing documents.
        let rows = if bytes.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'[') {
            serde_json::from_slice::<BoundedTemplates>(bytes)
                .map_err(json_error)?
                .0
        } else {
            let doc: IncomingDocument = serde_json::from_slice(bytes).map_err(json_error)?;
            if doc.version != 1 {
                return Err(Error::Invalid("prompt JSON version"));
            }
            doc.templates.0
        };
        if rows.is_empty() {
            return Err(Error::Invalid("empty prompt import"));
        }
        if rows.len() > MAX_TEMPLATES
            || rows.len().saturating_add(base.templates.len()) > MAX_TEMPLATES
        {
            return Err(Error::Limit);
        }
        let mut source_ids = BTreeSet::new();
        let mut source_uuid_ids = BTreeSet::new();
        let existing_ids: BTreeSet<_> = base.templates.iter().map(|t| t.id).collect();
        let mut titles: BTreeSet<_> = base
            .templates
            .iter()
            .map(|t| t.draft.title.to_lowercase())
            .collect();
        let mut triggers: BTreeSet<_> = base
            .templates
            .iter()
            .filter_map(|t| t.draft.trigger.clone())
            .collect();
        let mut drafts = Vec::with_capacity(rows.len());
        for row in rows {
            let IncomingTemplate {
                id,
                title,
                body,
                content,
                description,
                trigger,
                category,
                pinned: _pinned,
                usage_count,
                built_in: _built_in,
                created_at,
                updated_at,
            } = row;
            if [usage_count, created_at, updated_at]
                .into_iter()
                .flatten()
                .any(|n| n > MAX_JS_INTEGER)
            {
                return Err(Error::Invalid("prompt JSON metadata"));
            }
            if let Some(id) = id {
                if !valid_source_id(&id) {
                    return Err(Error::Invalid("prompt source id"));
                }
                if !source_ids.insert(id.clone())
                    || Id::parse_str(&id).is_ok_and(|uuid| {
                        uuid.is_nil()
                            || existing_ids.contains(&uuid)
                            || !source_uuid_ids.insert(uuid)
                    })
                {
                    return Err(Error::Conflict);
                }
            }
            let body = match (body, content) {
                (Some(body), None) | (None, Some(body)) => body,
                _ => return Err(Error::Invalid("prompt body/content")),
            };
            let draft = PromptDraft::new(&title, &body, description, category, trigger)?;
            check_variables(&draft.body)?;
            if !titles.insert(draft.title.to_lowercase())
                || draft
                    .trigger
                    .as_ref()
                    .is_some_and(|s| !triggers.insert(s.clone()))
            {
                return Err(Error::Conflict);
            }
            drafts.push(draft);
        }
        Ok(drafts)
    }
    impl PromptImportReview {
        /// Read only the explicit absolute JSON input. Never mutates the
        /// library, creates templates or contacts a provider.
        pub fn prepare(library: &PromptLibrary, path: &Path) -> Result<Self> {
            let library_sha256 = library_sha256(library)?;
            let bytes = read_json(path)?;
            let drafts = parse_additions(&bytes, library)?;
            let source_sha256 = sha256(&bytes);
            let approval_sha256 = approval(
                b"conclave.prompt-json-import.v1",
                path,
                &source_sha256,
                &library_sha256,
            )?;
            Ok(Self {
                summary: PromptImportSummary {
                    source: path.to_owned(),
                    bytes: bytes.len(),
                    source_sha256,
                    library_sha256,
                    approval_sha256,
                    additions: drafts.len(),
                    skipped: 0,
                    existing_count: library.templates.len(),
                },
                base: library.clone(),
                drafts,
            })
        }
        pub fn summary(&self) -> &PromptImportSummary {
            &self.summary
        }
        pub fn drafts(&self) -> &[PromptDraft] {
            &self.drafts
        }

        /// Consume the reviewed import after explicit confirmation. Recheck
        /// source bytes, current library and digest before any mutation. The
        /// locked Store save commits the cloned snapshot; a failure leaves
        /// the live in-memory library untouched.
        pub fn confirm(
            self,
            store: &Store,
            state: &mut Snapshot,
            approved_sha256: &str,
            now: u64,
        ) -> Result<usize> {
            if approved_sha256 != self.summary.approval_sha256 || state.prompts != self.base {
                return Err(Error::Conflict);
            }
            if sha256(&read_json(&self.summary.source)?) != self.summary.source_sha256 {
                return Err(Error::Conflict);
            }
            let mut next = state.clone();
            let count = self.drafts.len();
            for draft in self.drafts {
                next.prompts.create(draft, now)?;
            }
            next.prompts.validate()?;
            store.save(&next)?;
            *state = next;
            Ok(count)
        }
    }
    impl PromptExportReview {
        /// Produce the exact BotArk v1 JSON envelope, keeping all supported
        /// local fields. No output is opened for writing during review.
        pub fn prepare(library: &PromptLibrary, path: &Path) -> Result<Self> {
            json_path(path)?;
            let library_sha256 = library_sha256(library)?;
            let output = PinnedOutput::prepare(path)?;
            let mut templates = Vec::with_capacity(library.templates.len());
            for t in &library.templates {
                check_variables(&t.draft.body)?;
                if [t.usage_count, t.created_at_ms, t.updated_at_ms]
                    .into_iter()
                    .any(|n| n > MAX_JS_INTEGER)
                {
                    return Err(Error::Invalid("prompt JSON metadata"));
                }
                templates.push(OutgoingTemplate {
                    id: t.id,
                    title: &t.draft.title,
                    body: &t.draft.body,
                    description: t.draft.description.as_deref(),
                    trigger: t.draft.trigger.as_deref(),
                    category: t.draft.category.as_deref(),
                    pinned: t.pinned,
                    usage_count: t.usage_count,
                    created_at: t.created_at_ms,
                    updated_at: t.updated_at_ms,
                });
            }
            let bytes = serde_json::to_vec_pretty(&OutgoingDocument {
                version: 1,
                templates,
            })
            .map_err(|_| Error::Local)?;
            if bytes.len() > MAX_PROMPT_JSON_BYTES {
                return Err(Error::Limit);
            }
            let export_sha256 = sha256(&bytes);
            let approval_sha256 = approval(
                b"conclave.prompt-json-export.v1",
                path,
                &export_sha256,
                &library_sha256,
            )?;
            Ok(Self {
                summary: PromptExportSummary {
                    destination: path.to_owned(),
                    bytes: bytes.len(),
                    template_count: library.templates.len(),
                    library_sha256,
                    export_sha256,
                    approval_sha256,
                },
                base: library.clone(),
                bytes,
                output,
            })
        }
        pub fn summary(&self) -> &PromptExportSummary {
            &self.summary
        }
        /// Only the reviewed bytes are written, exclusively, to the original
        /// approved path and directory identity. Never overwrite existing files.
        pub fn confirm(self, current: &PromptLibrary, approved_sha256: &str) -> Result<()> {
            if approved_sha256 != self.summary.approval_sha256 || current != &self.base {
                return Err(Error::Conflict);
            }
            self.output.write(&self.bytes, MAX_PROMPT_JSON_BYTES)
        }
    }
}
pub use transfer::{
    MAX_PROMPT_JSON_BYTES, PromptExportReview, PromptExportSummary, PromptImportReview,
    PromptImportSummary,
};

#[cfg(test)]
mod duplicate_tests {
    use super::*;
    #[test]
    fn duplicate_is_literal_bounded_and_new_only_on_create() {
        let mut library = PromptLibrary::default();
        let draft = PromptDraft::new(
            &"界".repeat(120),
            "{{clipboard}} literal",
            Some("description".into()),
            Some("category".into()),
            Some("界".repeat(64)),
        )
        .unwrap();
        let id = library.create(draft.clone(), 1).unwrap();
        library.pin(id, true, 2).unwrap();
        let original = library.get(id).unwrap().clone();
        let first = library.duplicate_draft(&original).unwrap();
        assert_eq!(first.title.chars().count(), 120);
        assert!(first.title.ends_with(" (copy)"));
        assert_eq!(first.trigger.as_ref().unwrap().chars().count(), 64);
        assert!(first.trigger.as_ref().unwrap().ends_with("-copy"));
        assert_eq!(first.body, draft.body);
        assert_eq!(first.description, draft.description);
        assert_eq!(first.category, draft.category);
        assert_eq!(library.templates.len(), 1);
        let new_id = library.create(first, 3).unwrap();
        let new = library.get(new_id).unwrap();
        assert_ne!(new_id, id);
        assert!(!new.pinned);
        assert_eq!(new.usage_count, 0);
        assert_eq!(new.created_at_ms, 3);
        let second = library.duplicate_draft(&original).unwrap();
        assert!(second.trigger.as_ref().unwrap().ends_with("-copy-2"));
        assert_eq!(library.get(id).unwrap(), &original);
        library.pin(id, false, 4).unwrap();
        assert!(library.duplicate_draft(&original).is_err());
        let fresh = library.get(id).unwrap().clone();
        while library.templates.len() < MAX_TEMPLATES {
            library
                .create(
                    PromptDraft::new("Other", "Body", None, None, None).unwrap(),
                    5,
                )
                .unwrap();
        }
        assert!(matches!(library.duplicate_draft(&fresh), Err(Error::Limit)));
    }
    #[test]
    fn duplicate_without_alias_remains_without_alias() {
        let mut library = PromptLibrary::default();
        let id = library
            .create(
                PromptDraft::new("Original", "Body", None, None, None).unwrap(),
                1,
            )
            .unwrap();
        let copy = library.duplicate_draft(library.get(id).unwrap()).unwrap();
        assert_eq!(copy.title, "Original (copy)");
        assert!(copy.trigger.is_none());
    }
}
