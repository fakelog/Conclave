//! Passive label-only observation of the native message content.elicitation
//! wire field. Protocol evidence independently inspected: Beeper
//! chatgpt-dots a0b5a40f client.go 81-110; elicitation.go 16-225;
//! elicitation_test.go 109-117. Original bounded Rust parser. No response
//! route, executable content, raw schema, option value, identifier or token.
use crate::{Error, Result, dot::valid_id};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeSet;

const MAX_PROMPT: usize = 1024;
pub(crate) const MAX_LABEL: usize = 128;
pub(crate) const MAX_CHOICES: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardKind {
    Approval,
    ToolApproval,
    SingleChoice,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardStatus {
    Unspecified,
    Pending,
    Resolved,
    OtherReported,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, tag = "state", rename_all = "snake_case")]
pub enum PassiveElicitation {
    /// Explicit JSON null, not an omitted partial observation.
    Cleared,
    Unsupported,
    Card {
        kind: CardKind,
        status: CardStatus,
        prompt: String,
        options: Vec<String>,
    },
}

fn literal(value: &str, max: usize) -> bool {
    if value.trim().is_empty() || value.len() > max || value != value.trim() {
        return false;
    }
    // Deliberately narrow literal-text profile. In particular: no markup,
    // links, paths, address/scheme syntax, commands encoded as code, invisible
    // direction/control characters or arbitrary opaque long tokens.
    if !value.chars().all(|c| {
        c.is_alphanumeric()
            || matches!(
                c,
                ' ' | '\n'
                    | '.'
                    | ','
                    | ':'
                    | '!'
                    | '?'
                    | '-'
                    | '–'
                    | '—'
                    | '\''
                    | '"'
                    | '’'
                    | '‘'
                    | '“'
                    | '”'
                    | '('
                    | ')'
                    | '…'
                    | '«'
                    | '»'
            )
    }) {
        return false;
    }
    let lower = value.to_ascii_lowercase();
    if [
        "http",
        "www.",
        "mailto:",
        "file:",
        "data:",
        "javascript:",
        "bearer ",
        "sk-",
        "eyj",
        "api_key",
        "access_token",
        "refresh_token",
        "api key",
        "access token",
        "refresh token",
        "secret key",
        "password:",
        "token:",
        "credential:",
    ]
    .iter()
    .any(|s| lower.contains(s))
    {
        return false;
    }
    if value
        .as_bytes()
        .windows(2)
        .any(|w| w[0] == b':' && !w[1].is_ascii_whitespace())
    {
        return false;
    }
    for word in value.split_whitespace() {
        let word = word.trim_matches(|c: char| {
            matches!(
                c,
                '.' | ','
                    | ':'
                    | '!'
                    | '?'
                    | '-'
                    | '–'
                    | '—'
                    | '\''
                    | '"'
                    | '’'
                    | '‘'
                    | '“'
                    | '”'
                    | '('
                    | ')'
                    | '…'
                    | '«'
                    | '»'
            )
        });
        let alnum = word.bytes().filter(|b| b.is_ascii_alphanumeric()).count();
        if alnum >= 28
            || (alnum >= 16
                && word.bytes().any(|b| b.is_ascii_digit())
                && word.bytes().any(|b| b.is_ascii_alphabetic()))
        {
            return false;
        }
        // A dot-separated textual token may be a domain or JWT; decimal
        // numbers are the sole dotted token accepted in this profile.
        if word.contains('.') && !word.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
            return false;
        }
    }
    true
}
fn all_keys(value: &Map<String, Value>, allowed: &[&str]) -> bool {
    value.keys().all(|key| allowed.contains(&key.as_str()))
}
fn id(value: &Value) -> Option<&str> {
    value.as_str().filter(|s| valid_id(s))
}
fn optional_text(value: Option<&Value>) -> Option<()> {
    match value {
        None => Some(()),
        Some(v) => v.as_str().filter(|s| s.len() <= MAX_PROMPT).map(|_| ()),
    }
}
pub(crate) fn labels_safe(options: &[String]) -> bool {
    !options.is_empty()
        && options.len() <= MAX_CHOICES
        && options.iter().all(|s| literal(s, MAX_LABEL))
        && options
            .iter()
            .map(|s| s.to_lowercase())
            .collect::<BTreeSet<_>>()
            .len()
            == options.len()
}
impl PassiveElicitation {
    pub fn validate(&self) -> Result<()> {
        if let Self::Card {
            kind,
            prompt,
            options,
            ..
        } = self
        {
            if !literal(prompt, MAX_PROMPT) || !labels_safe(options) {
                return Err(Error::Protocol);
            }
            if *kind == CardKind::Approval && options != &approval_labels() {
                return Err(Error::Protocol);
            }
            if *kind == CardKind::ToolApproval
                && ![
                    tool_labels(false, false),
                    tool_labels(true, false),
                    tool_labels(false, true),
                    tool_labels(true, true),
                ]
                .contains(options)
            {
                return Err(Error::Protocol);
            }
        }
        Ok(())
    }
    pub fn display_lines(&self) -> Vec<String> {
        if self.validate().is_err() {
            return vec![];
        }
        match self {
            Self::Cleared => vec![],
            Self::Unsupported => {
                vec!["Unsupported interactive request (not rendered; use ChatGPT).".into()]
            }
            Self::Card {
                kind,
                status,
                prompt,
                options,
            } => {
                let kind = match kind {
                    CardKind::Approval => "Approval request",
                    CardKind::ToolApproval => "Tool approval request",
                    CardKind::SingleChoice => "Single-choice request",
                };
                let status = match status {
                    CardStatus::Unspecified => "status not reported",
                    CardStatus::Pending => "reported pending",
                    CardStatus::Resolved => "reported resolved",
                    CardStatus::OtherReported => "other reported status",
                };
                let mut lines = vec![format!("{kind} • {status} (read only)"), prompt.clone()];
                lines.extend(options.iter().map(|label| format!("Option: {label}")));
                lines.push("No response or action can be submitted here. Use ChatGPT.".into());
                lines
            }
        }
    }
}
fn approval_labels() -> Vec<String> {
    vec!["Accept".into(), "Decline".into()]
}
fn tool_labels(session: bool, always: bool) -> Vec<String> {
    let mut labels = vec!["Allow".into()];
    if session {
        labels.push("Allow this conversation".into());
    }
    if always {
        labels.push("Always allow".into());
    }
    labels.push("Deny".into());
    labels
}

fn observe(raw: &Value) -> Option<PassiveElicitation> {
    let object = raw.as_object()?;
    if !all_keys(
        object,
        &["request_id", "thread_id", "turn_id", "status", "params"],
    ) {
        return None;
    }
    // Canonical identities are compared in memory only. Never retain them.
    id(object.get("request_id")?)?;
    let thread = id(object.get("thread_id")?)?;
    let turn = match object.get("turn_id") {
        None | Some(Value::Null) => None,
        Some(v) if v.as_str() == Some("") => None,
        Some(v) => Some(id(v)?),
    };
    let p = object.get("params")?.as_object()?;
    if !all_keys(
        p,
        &[
            "threadId",
            "turnId",
            "serverName",
            "mode",
            "message",
            "requestedSchema",
            "_meta",
        ],
    ) {
        return None;
    }
    if p.get("threadId")?.as_str() != Some(thread) {
        return None;
    }
    if let Some(inner) = p.get("turnId")
        && !inner.is_null()
        && inner.as_str() != Some("")
        && Some(id(inner)?) != turn
    {
        return None;
    }
    if p.get("mode")
        .is_some_and(|v| !matches!(v.as_str(), Some("" | "form")))
    {
        return None;
    }
    if p.get("serverName").is_some_and(|v| {
        v.as_str()
            .is_none_or(|s| s.len() > 128 || matches!(s, "browser" | "browser-use"))
    }) {
        return None;
    }
    let prompt = p.get("message")?.as_str()?;
    if !literal(prompt, MAX_PROMPT) {
        return None;
    }
    let status = match object.get("status") {
        None | Some(Value::Null) => CardStatus::Unspecified,
        Some(v) => match v.as_str()? {
            "" => CardStatus::Unspecified,
            "pending" => CardStatus::Pending,
            "resolved" => CardStatus::Resolved,
            _ => CardStatus::OtherReported,
        },
    };
    let schema = p.get("requestedSchema")?.as_object()?;
    if !all_keys(schema, &["type", "properties", "required"])
        || schema.get("type")?.as_str() != Some("object")
    {
        return None;
    }
    let properties = schema.get("properties")?.as_object()?;
    let required = match schema.get("required") {
        None => &[][..],
        Some(v) => v.as_array()?.as_slice(),
    };
    let empty = Map::new();
    let meta = match p.get("_meta") {
        None | Some(Value::Null) => &empty,
        Some(v) => v.as_object()?,
    };
    let (kind, options) = if properties.is_empty() && required.is_empty() {
        if meta.get("codex_approval_kind").and_then(Value::as_str) == Some("mcp_tool_call") {
            if !all_keys(
                meta,
                &[
                    "codex_approval_kind",
                    "codex_requires_user_input",
                    "persist",
                    "reason",
                    "tool_params",
                    "tool_params_display",
                ],
            ) || meta
                .get("codex_requires_user_input")
                .is_some_and(|v| v.as_bool() != Some(false))
            {
                return None;
            }
            // Persistence labels are observed only, never controls. Raw tool
            // params/display data are intentionally ignored.
            let (mut session, mut always) = (false, false);
            let offered = match meta.get("persist") {
                None | Some(Value::Null) => &[][..],
                Some(v @ Value::String(_)) => std::slice::from_ref(v),
                Some(v) => v.as_array()?.as_slice(),
            };
            if offered.len() > 2 {
                return None;
            }
            for option in offered {
                match option.as_str()? {
                    "session" if !session => session = true,
                    "always" if !always => always = true,
                    _ => return None,
                }
            }
            (CardKind::ToolApproval, tool_labels(session, always))
        } else {
            if !all_keys(meta, &["reason", "openai/confirmation"]) {
                return None;
            }
            (CardKind::Approval, approval_labels())
        }
    } else {
        if properties.len() != 1 || required.len() > 1 {
            return None;
        }
        let (field, definition) = properties.iter().next()?;
        if !valid_id(field)
            || required
                .first()
                .is_some_and(|r| r.as_str() != Some(field.as_str()))
        {
            return None;
        }
        let definition = definition.as_object()?;
        optional_text(definition.get("title"))?;
        optional_text(definition.get("description"))?;
        let field_type = definition.get("type")?.as_str()?;
        if let Some(confirmation) = meta.get("openai/confirmation") {
            let confirmation = confirmation.as_object()?;
            if !all_keys(meta, &["reason", "openai/confirmation"])
                || !all_keys(confirmation, &["version", "field", "presentation"])
                || confirmation.get("version")?.as_u64() != Some(1)
                || confirmation.get("field")?.as_str() != Some(field)
                || required.len() != 1
                || field_type != "boolean"
                || !all_keys(definition, &["type", "title", "description", "default"])
                || definition
                    .get("default")
                    .is_some_and(|v| v.as_bool().is_none())
            {
                return None;
            }
            (CardKind::Approval, approval_labels())
        } else {
            if !all_keys(meta, &["reason"])
                || !all_keys(
                    definition,
                    &[
                        "type",
                        "title",
                        "description",
                        "default",
                        "enum",
                        "enumNames",
                        "oneOf",
                        "anyOf",
                    ],
                )
            {
                return None;
            }
            let has_enum = definition.contains_key("enum");
            let has_names = definition.contains_key("enumNames");
            let one = definition.contains_key("oneOf");
            let any = definition.contains_key("anyOf");
            let labels = match field_type {
                "boolean"
                    if !(has_enum || has_names || one || any)
                        && definition.get("default").is_none_or(|v| v.is_boolean()) =>
                {
                    vec!["Yes".into(), "No".into()]
                }
                "string" if has_enum && has_names && !one && !any => {
                    let values = definition.get("enum")?.as_array()?;
                    let names = definition.get("enumNames")?.as_array()?;
                    if values.len() != names.len() || values.len() > MAX_CHOICES {
                        return None;
                    }
                    let mut unique = BTreeSet::new();
                    let mut labels = Vec::new();
                    for (value, name) in values.iter().zip(names) {
                        let value = value.as_str()?;
                        if value.is_empty() || value.len() > MAX_PROMPT || !unique.insert(value) {
                            return None;
                        }
                        labels.push(name.as_str().filter(|s| literal(s, MAX_LABEL))?.to_owned());
                    }
                    labels
                }
                "string" if !has_enum && !has_names && (one != any) => {
                    let items = definition
                        .get(if one { "oneOf" } else { "anyOf" })?
                        .as_array()?;
                    if items.len() > MAX_CHOICES {
                        return None;
                    }
                    let mut unique = BTreeSet::new();
                    let mut labels = Vec::new();
                    for item in items {
                        let item = item.as_object()?;
                        if !all_keys(item, &["const", "title"]) {
                            return None;
                        }
                        let value = item.get("const")?.as_str()?;
                        if value.is_empty() || value.len() > MAX_PROMPT || !unique.insert(value) {
                            return None;
                        }
                        // Only explicit visible label; do not fall back to
                        // underlying raw enum/const data.
                        labels.push(
                            item.get("title")?
                                .as_str()
                                .filter(|s| literal(s, MAX_LABEL))?
                                .to_owned(),
                        );
                    }
                    labels
                }
                _ => return None,
            };
            if field_type == "string"
                && definition
                    .get("default")
                    .is_some_and(|v| v.as_str().is_none())
            {
                return None;
            }
            (CardKind::SingleChoice, labels)
        }
    };
    let observation = PassiveElicitation::Card {
        kind,
        status,
        prompt: prompt.into(),
        options,
    };
    observation.validate().ok()?;
    Some(observation)
}

/// The caller must have verified the row's assistant actor. Missing means
/// a partial observation; explicit null clears. Unknown/malformed cards
/// become only a fixed unsupported marker, not a raw JSON/text dump.
pub(crate) fn parse(v: &Value) -> Option<PassiveElicitation> {
    let raw = v.pointer("/content/elicitation")?;
    if raw.is_null() {
        Some(PassiveElicitation::Cleared)
    } else {
        Some(observe(raw).unwrap_or(PassiveElicitation::Unsupported))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn raw(properties: Value, required: Value, meta: Value) -> Value {
        json!({"content":{"elicitation":{
            "request_id":"private-request-marker","thread_id":"private-thread-marker","turn_id":"private-turn-marker","status":"pending",
            "params":{"threadId":"private-thread-marker","turnId":"private-turn-marker","serverName":"private-server-marker","mode":"form","message":"Continue with the reviewed operation?","requestedSchema":{"type":"object","properties":properties,"required":required},"_meta":meta}
        }}})
    }
    fn card(v: &Value) -> (CardKind, CardStatus, Vec<String>) {
        match parse(v).unwrap() {
            PassiveElicitation::Card {
                kind,
                status,
                options,
                ..
            } => (kind, status, options),
            value => panic!("unexpected card: {value:?}"),
        }
    }
    #[test]
    fn exact_label_only_binary_choice_and_tool_approval() {
        let empty = raw(json!({}), json!([]), json!({"reason":"NEVER_STORE_REASON"}));
        assert_eq!(
            card(&empty),
            (CardKind::Approval, CardStatus::Pending, approval_labels())
        );
        let boolean = raw(
            json!({"choice":{"type":"boolean"}}),
            json!(["choice"]),
            json!({}),
        );
        assert_eq!(card(&boolean).2, vec!["Yes", "No"]);
        let confirmation = raw(
            json!({"confirmed":{"type":"boolean","title":"Agree","default":false}}),
            json!(["confirmed"]),
            json!({"openai/confirmation":{"version":1,"field":"confirmed","presentation":{"secret":"NEVER_STORE_PRESENTATION"}}}),
        );
        assert_eq!(card(&confirmation).0, CardKind::Approval);
        let enum_card = raw(
            json!({"choice":{"type":"string","enum":["NEVER_STORE_RAW_FIRST_TOKEN_VALUE","https://invalid.invalid/secret"],"enumNames":["First option","Second option"]}}),
            json!(["choice"]),
            json!({}),
        );
        assert_eq!(card(&enum_card).2, vec!["First option", "Second option"]);
        let mut one = raw(
            json!({"choice":{"type":"string","oneOf":[{"const":"NEVER_STORE_CHOICE","title":"One choice"}]}}),
            json!([]),
            json!({}),
        );
        one["content"]["elicitation"]["status"] = json!("resolved");
        assert_eq!(
            card(&one),
            (
                CardKind::SingleChoice,
                CardStatus::Resolved,
                vec!["One choice".into()]
            )
        );
        let tool = raw(
            json!({}),
            json!([]),
            json!({"codex_approval_kind":"mcp_tool_call","codex_requires_user_input":false,"persist":["session","always"],"tool_params":{"token":"NEVER_STORE_TOOL_TOKEN","url":"https://invalid.invalid/secret"},"tool_params_display":[{"display_name":"NEVER_STORE_TOOL_TITLE","value":"command"}]}),
        );
        assert_eq!(
            card(&tool),
            (
                CardKind::ToolApproval,
                CardStatus::Pending,
                tool_labels(true, true)
            )
        );
        for input in [empty, boolean, confirmation, enum_card, one, tool] {
            let retained = parse(&input).unwrap();
            let data = serde_json::to_string(&retained).unwrap();
            for secret in [
                "NEVER_STORE",
                "private-request-marker",
                "private-thread-marker",
                "private-turn-marker",
                "private-server-marker",
                "invalid.invalid",
                "requestedSchema",
                "tool_params",
                "const",
                "enumNames",
            ] {
                assert!(!data.contains(secret), "{secret}");
                assert!(
                    retained
                        .display_lines()
                        .iter()
                        .all(|line| !line.contains(secret))
                );
            }
        }
    }
    #[test]
    fn unsupported_and_clear_are_fixed_markers_no_leak() {
        let mut cases = Vec::new();
        for prompt in [
            "<script>alert(1)</script>",
            "Open https://invalid.invalid?",
            "Open tel:123?",
            "Use access token private",
            "abc123def456ghi789",
            "See invalid.invalid?",
            "Use Bearer private",
            "Use sk-secret-token",
            "Use eyJhbGciOiJub25lIn0",
            "Contact user@example.com",
            "Open C:\\secret",
            "Use `instruction`",
            "Look\u{202e} here",
            "abcdefgh123456789012345678901234567890",
        ] {
            let mut v = raw(json!({}), json!([]), json!({}));
            v["content"]["elicitation"]["params"]["message"] = json!(prompt);
            cases.push(v);
        }
        for field in [
            json!({"type":"string","enum":["raw-without-labels"]}),
            json!({"type":"string","oneOf":[{"const":"raw-without-title"}]}),
            json!({"type":"string","enum":["one","two"],"enumNames":["Same","same"]}),
            json!({"type":"string","enum":["one","one"],"enumNames":["First","Second"]}),
            json!({"type":"string","enum":["one"],"enumNames":["https://invalid.invalid"]}),
            json!({"type":"string","enum":["one"],"enumNames":["one"],"pattern":"secret"}),
            json!({"type":"integer"}),
        ] {
            cases.push(raw(json!({"choice":field}), json!([]), json!({})));
        }
        let mut wrong = raw(json!({}), json!([]), json!({}));
        wrong["content"]["elicitation"]["params"]["threadId"] = json!("other");
        cases.push(wrong);
        let mut wrong = raw(json!({}), json!([]), json!({}));
        wrong["content"]["elicitation"]["params"]["turnId"] = json!(4);
        cases.push(wrong);
        cases.push(raw(
            json!({}),
            json!([]),
            json!({"codex_approval_kind":"mcp_tool_call","codex_requires_user_input":true}),
        ));
        for v in cases {
            assert_eq!(parse(&v), Some(PassiveElicitation::Unsupported));
        }
        assert_eq!(
            parse(&json!({"content":{"elicitation":null}})),
            Some(PassiveElicitation::Cleared)
        );
        assert_eq!(parse(&json!({"content":{}})), None);
        let mut v = raw(json!({}), json!([]), json!({}));
        v["content"]["elicitation"]["status"] = json!("https://invalid.invalid/SECRET");
        let retained = parse(&v).unwrap();
        assert!(matches!(
            retained,
            PassiveElicitation::Card {
                status: CardStatus::OtherReported,
                ..
            }
        ));
        assert!(!serde_json::to_string(&retained).unwrap().contains("SECRET"));
        let bad = PassiveElicitation::Card {
            kind: CardKind::SingleChoice,
            status: CardStatus::Pending,
            prompt: "https://invalid.invalid".into(),
            options: vec!["Safe".into()],
        };
        assert!(bad.validate().is_err());
    }
}
