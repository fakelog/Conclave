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
