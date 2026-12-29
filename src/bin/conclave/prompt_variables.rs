//! Local typed variable fill adapted from MIT BotArk
//! src/shared/promptTemplates.ts tokenizePromptTemplate/fillPromptTemplate.
//! Reserved context values are explicit manual fields here; no account,
//! clipboard or clock data is read. The cursor marker only positions the
//! local composer caret after explicit review. Filled values are never re-scanned.
use conclave::{Error, Result};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::OnceLock,
};

const MAX_VARIABLES: usize = 20;
const MAX_VALUE_BYTES: usize = 64 * 1024;
#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Text(String),
    Value(String),
    Cursor,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Template {
    tokens: Vec<Token>,
    pub names: Vec<String>,
    pub needs_review: bool,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expanded {
    pub text: String,
    /// UTF-8 byte offset, matching GPUI's explicit selection API.
    pub cursor: usize,
}
fn normalize_name(raw: &str) -> Option<&str> {
    static NAMES: OnceLock<regex::Regex> = OnceLock::new();
    let name = raw.trim();
    if name.is_empty() || name.chars().count() > 64 {
        return None;
    }
    NAMES
        .get_or_init(|| {
            regex::Regex::new(r"\A[\p{L}\p{M}\p{N}_][\p{L}\p{M}\p{N}_ .-]*\z")
                .expect("constant upstream variable regex")
        })
        .is_match(name)
        .then_some(name)
}
fn flush(tokens: &mut Vec<Token>, text: &mut String) {
    if !text.is_empty() {
        tokens.push(Token::Text(std::mem::take(text)));
    }
}
impl Template {
    pub fn parse(body: &str) -> Result<Self> {
        if body.len() > conclave::prompts::MAX_BODY_BYTES {
            return Err(Error::Limit);
        }
        let mut tokens = Vec::new();
        let mut names = Vec::new();
        let mut seen = BTreeSet::new();
        let mut text = String::new();
        let mut pos = 0;
        let mut needs_review = false;
        // Nested openers reconsider a suffix ending at the same first
        // closing delimiter. Reuse its offset until it is consumed; seeking
        // a new close then scans only a later, disjoint source range.
        let mut cached_close = None;
        while pos < body.len() {
            let Some(relative) = body[pos..].find("{{") else {
                text.push_str(&body[pos..]);
                break;
            };
            let open = pos + relative;
            text.push_str(&body[pos..open]);
            if text.ends_with('\\') {
                text.pop();
                text.push_str("{{");
                pos = open + 2;
                needs_review = true;
                continue;
            }
            let close = if let Some(close) = cached_close.filter(|&close| close >= open + 2) {
                close
            } else {
                let Some(relative_close) = body[open + 2..].find("}}") else {
                    text.push_str(&body[open..]);
                    break;
                };
                let close = open + 2 + relative_close;
                cached_close = Some(close);
                close
            };
            let raw = &body[open + 2..close];
            if raw.contains("{{") {
                text.push_str("{{");
                pos = open + 2;
                continue;
            }
            let Some(name) = normalize_name(raw) else {
                text.push_str(&body[open..close + 2]);
                pos = close + 2;
                continue;
            };
            flush(&mut tokens, &mut text);
            needs_review = true;
            if name == "cursor" {
                tokens.push(Token::Cursor);
            } else {
                if seen.insert(name.to_owned()) {
                    names.push(name.to_owned());
                    // Context tokens are manually supplied too, and count
                    // toward our explicit maximum to keep the form bounded.
                    if names.len() > MAX_VARIABLES {
                        return Err(Error::Limit);
                    }
                }
                tokens.push(Token::Value(name.to_owned()));
            }
            pos = close + 2;
        }
        flush(&mut tokens, &mut text);
        Ok(Self {
            tokens,
            names,
            needs_review,
        })
    }
    pub fn expand(&self, values: &BTreeMap<String, String>) -> Result<Expanded> {
        if values.len() != self.names.len()
            || self.names.iter().any(|name| !values.contains_key(name))
        {
            return Err(Error::Invalid("exact prompt variable values"));
        }
        if values
            .values()
            .any(|value| value.len() > MAX_VALUE_BYTES || value.contains('\0'))
        {
            return Err(Error::Limit);
        }
        let mut text = String::new();
        let mut cursor = None;
        for token in &self.tokens {
            match token {
                Token::Text(v) => text.push_str(v),
                Token::Value(name) => text.push_str(values.get(name).ok_or(Error::Conflict)?),
                Token::Cursor => {
                    cursor.get_or_insert(text.len());
                }
            }
            if text.len() > conclave::MAX_TEXT {
                return Err(Error::Limit);
            }
        }
        if text.trim().is_empty() {
            return Err(Error::Invalid("empty expanded prompt"));
        }
        Ok(Expanded {
            cursor: cursor.unwrap_or(text.len()),
            text,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_unicode_escaped_nested_reserved_and_cursor() {
        let template=Template::parse(r"\{{literal}} {{ é }} / {{ имя }} / {{ имя }} {{bot}} {{date}} {{clipboard}} {{a{{inner}} {{bad/name}} {{cursor}} tail {{cursor}}").unwrap();
        assert_eq!(
            template.names,
            vec!["é", "имя", "bot", "date", "clipboard", "inner"]
        );
        let values = BTreeMap::from([
            ("é".into(), "É".into()),
            ("имя".into(), "東 {{cursor}}".into()),
            ("bot".into(), "manual bot".into()),
            ("date".into(), "manual date".into()),
            ("clipboard".into(), "manual clip".into()),
            ("inner".into(), "inner value".into()),
        ]);
        let out = template.expand(&values).unwrap();
        assert_eq!(
            out.text,
            "{{literal}} É / 東 {{cursor}} / 東 {{cursor}} manual bot manual date manual clip {{ainner value {{bad/name}}  tail "
        );
        assert_eq!(&out.text[out.cursor..], " tail ");
        assert!(template.expand(&BTreeMap::new()).is_err());
    }
    #[test]
    fn bounds_and_literal_malformed() {
        let many = (0..21)
            .map(|n| format!("{{{{v{n}}}}}"))
            .collect::<Vec<_>>()
            .join(" ");
        assert!(Template::parse(&many).is_err());
        let literal = Template::parse("bad {{}} {{bad/name}} {{unfinished").unwrap();
        assert!(!literal.needs_review);
        assert_eq!(
            literal.expand(&BTreeMap::new()).unwrap().text,
            "bad {{}} {{bad/name}} {{unfinished"
        );
        let repeat = Template::parse("{{v}}{{v}}{{v}}{{v}}{{v}}").unwrap();
        assert!(
            repeat
                .expand(&BTreeMap::from([("v".into(), "x".repeat(MAX_VALUE_BYTES))]))
                .is_err()
        );
        assert!(
            repeat
                .expand(&BTreeMap::from([(
                    "v".into(),
                    "x".repeat(MAX_VALUE_BYTES + 1)
                )]))
                .is_err()
        );
        assert!(
            repeat
                .expand(&BTreeMap::from([("wrong".into(), "x".into())]))
                .is_err()
        );
    }
}
