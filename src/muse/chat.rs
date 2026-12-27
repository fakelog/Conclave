//! Bounded session/turn parsing adapted from BotArk Muse sessions.ts and
//! chatExtractors.ts (MIT). Only visible text and explicit scope/parent
//! evidence; no widget execution, tool calls, credential or media extraction.
use crate::{Error, MAX_TEXT, Result, Role};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
const MAX_RECORD: usize = 512 * 1024;
const MAX_TOTAL: usize = 8 * 1024 * 1024;
pub struct JsonLines {
    pending: Vec<u8>,
    bytes: usize,
    dead: bool,
}
impl Default for JsonLines {
    fn default() -> Self {
        Self::new()
    }
}
impl JsonLines {
    pub fn new() -> Self {
        Self {
            pending: vec![],
            bytes: 0,
            dead: false,
        }
    }
    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<Value>> {
        if self.dead {
            return Err(Error::Protocol);
        }
        let result = self.do_push(chunk);
        if result.is_err() {
            self.dead = true;
        }
        result
    }
    fn do_push(&mut self, chunk: &[u8]) -> Result<Vec<Value>> {
        self.bytes = self.bytes.checked_add(chunk.len()).ok_or(Error::Limit)?;
        if self.bytes > MAX_TOTAL {
            return Err(Error::Limit);
        }
        let mut out = vec![];
        for part in chunk.split_inclusive(|b| *b == b'\n') {
            if self.pending.len() + part.len() > MAX_RECORD {
                return Err(Error::Limit);
            }
            self.pending.extend_from_slice(part);
            if part.last() == Some(&b'\n') {
                if let Some(v) = line(&self.pending)? {
                    out.push(v);
                }
                self.pending.clear();
            }
        }
        Ok(out)
    }
    pub fn finish(&mut self) -> Result<Option<Value>> {
        if self.dead {
            return Err(Error::Protocol);
        }
        self.dead = true;
        line(&self.pending)
    }
}
fn line(bytes: &[u8]) -> Result<Option<Value>> {
    let s = std::str::from_utf8(bytes)
        .map_err(|_| Error::Protocol)?
        .trim();
    if s.is_empty() {
        return Ok(None);
    }
    let value: Value = serde_json::from_str(s).map_err(|_| Error::Protocol)?;
    if !value.is_object() {
        return Err(Error::Protocol);
    }
    Ok(Some(value))
}
fn id(s: &str) -> Result<&str> {
    if s.trim().is_empty() || s.len() > 240 || s.chars().any(char::is_control) {
        Err(Error::Invalid("Muse identifier"))
    } else {
        Ok(s)
    }
}
fn string<'a>(v: &'a Value, names: &[&str]) -> Option<&'a str> {
    names
        .iter()
        .find_map(|n| v.get(n).and_then(Value::as_str).filter(|s| !s.is_empty()))
}
fn consistent<'a>(a: Option<&'a str>, b: Option<&'a str>) -> Result<Option<&'a str>> {
    if let (Some(x), Some(y)) = (a, b)
        && x != y
    {
        return Err(Error::Protocol);
    }
    Ok(a.or(b))
}
fn scope<'a>(v: &'a Value, p: &'a Value) -> Result<Option<&'a str>> {
    consistent(
        string(v, &["session_id", "sessionId", "thread_id", "threadId"]),
        string(p, &["session_id", "sessionId", "thread_id", "threadId"]),
    )
}
fn result(v: &Value) -> Result<&Value> {
    if v.get("ok").and_then(Value::as_bool) == Some(false) {
        return Err(Error::Protocol);
    }
    Ok(if v.get("ok").and_then(Value::as_bool) == Some(true) {
        v.get("result").unwrap_or(v)
    } else {
        v
    })
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Session {
    pub id: String,
    pub title: String,
    pub pinned: bool,
    pub archived: bool,
}
pub fn sessions(raw: &Value) -> Result<Vec<Session>> {
    let r = result(raw)?;
    let list = r
        .get("sessions")
        .or_else(|| r.get("items"))
        .or_else(|| r.get("results"))
        .and_then(Value::as_array)
        .or_else(|| r.as_array())
        .ok_or(Error::Protocol)?;
    if list.len() > 512 {
        return Err(Error::Limit);
    }
    let mut seen = BTreeSet::new();
    let mut out = vec![];
    for v in list {
        let id = id(string(v, &["id", "session_id", "sessionId"]).ok_or(Error::Protocol)?)?;
        if !seen.insert(id) {
            return Err(Error::Protocol);
        }
        let title = string(v, &["title", "name", "display_title", "displayTitle"])
            .unwrap_or("Untitled")
            .chars()
            .filter(|c| !c.is_control())
            .take(150)
            .collect();
        out.push(Session {
            id: id.into(),
            title,
            pinned: v
                .get("pinned")
                .or_else(|| v.get("is_pinned"))
                .and_then(Value::as_bool)
                == Some(true),
            archived: v
                .get("archived")
                .or_else(|| v.get("is_archived"))
                .and_then(Value::as_bool)
                == Some(true),
        });
    }
    out.sort_by_key(|x| (!x.pinned || x.archived, x.archived));
    Ok(out)
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TextMessage {
    pub id: String,
    pub role: Role,
    pub text: String,
    pub time_ms: Option<u64>,
}
fn visible(p: &Value) -> Result<Option<String>> {
    let text = if let Some(t) = string(p, &["display_text", "markdown", "text", "content"]) {
        t.to_owned()
    } else {
        let mut parts = vec![];
        if let Some(messages) = p.pointer("/transcript/messages").and_then(Value::as_array) {
            if messages.len() > 128 {
                return Err(Error::Limit);
            }
            for m in messages {
                if m.get("role").and_then(Value::as_str) != Some("assistant") {
                    continue;
                }
                if let Some(t) = m.get("content").and_then(Value::as_str) {
                    parts.push(t);
                    continue;
                }
                if let Some(blocks) = m.get("content").and_then(Value::as_array) {
                    for block in blocks {
                        if matches!(
                            block.get("type").and_then(Value::as_str),
                            Some("text" | "markdown")
                        ) && let Some(t) = string(block, &["text", "markdown"])
                        {
                            parts.push(t);
                        }
                    }
                }
            }
        }
        parts.join("\n\n")
    };
    if text.len() > MAX_TEXT {
        return Err(Error::Limit);
    }
    // Keep only ordinary text. Do not render/execute embedded widget markers.
    let text = text.trim().to_owned();
    Ok((!text.is_empty()).then_some(text))
}
pub fn history(session: &str, raw: &Value) -> Result<Vec<TextMessage>> {
    id(session)?;
    let r = result(raw)?;
    if let Some(s) = string(r, &["session_id", "sessionId", "thread_id"])
        && s != session
    {
        return Err(Error::Protocol);
    }
    let rows = r
        .get("events")
        .or_else(|| r.get("messages"))
        .or_else(|| r.get("items"))
        .and_then(Value::as_array)
        .or_else(|| r.as_array())
        .ok_or(Error::Protocol)?;
    if rows.len() > 2000 {
        return Err(Error::Limit);
    }
    let mut positions = BTreeMap::new();
    let mut out: Vec<TextMessage> = vec![];
    for v in rows {
        let p = v.get("payload").unwrap_or(v);
        if scope(v, p)?.is_some_and(|s| s != session) {
            return Err(Error::Protocol);
        }
        let role = match string(v, &["event", "event_name", "type", "role"])
            .or_else(|| string(p, &["role"]))
        {
            Some("message.user" | "user") => Role::User,
            Some("message.assistant" | "delta.message_done" | "assistant" | "bot") => {
                Role::Assistant
            }
            _ => continue,
        };
        let Some(raw_id) = consistent(
            string(v, &["message_id", "id"]),
            string(p, &["message_id", "assistant_message_id"]),
        )?
        else {
            continue;
        };
        let raw_id = id(raw_id)?;
        let Some(text) = visible(p)? else {
            continue;
        };
        let key = format!(
            "{}:{raw_id}",
            if role == Role::User {
                "user"
            } else {
                "assistant"
            }
        );
        if let Some(&i) = positions.get(&key) {
            let old: &mut TextMessage = &mut out[i];
            if text.len() > old.text.len() && text.starts_with(&old.text) {
                old.text = text;
            }
            continue;
        }
        positions.insert(key, out.len());
        out.push(TextMessage {
            id: raw_id.into(),
            role,
            text,
            time_ms: v
                .get("ts_ms")
                .or_else(|| p.get("ts_ms"))
                .and_then(Value::as_u64),
        });
    }
    Ok(out)
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Observation {
    Accepted { user_message: String },
    Bubble(TextMessage),
    Other,
}
pub struct Turn {
    session: String,
    user: Option<String>,
    last_seq: Option<u64>,
    done: BTreeSet<String>,
}
impl Turn {
    pub fn new(session: &str) -> Result<Self> {
        Ok(Self {
            session: id(session)?.into(),
            user: None,
            last_seq: None,
            done: BTreeSet::new(),
        })
    }
    pub fn observe(&mut self, v: &Value) -> Result<Observation> {
        if v.get("type").and_then(Value::as_str) != Some("event") {
            if self.user.is_some() {
                return Err(Error::Protocol);
            }
            let r = result(v)?;
            if scope(v, r)? != Some(self.session.as_str()) {
                return Err(Error::Protocol);
            }
            let user = id(consistent(
                string(v, &["message_id", "user_message_id"]),
                string(r, &["message_id", "user_message_id"]),
            )?
            .ok_or(Error::Protocol)?)?
            .to_owned();
            self.user = Some(user.clone());
            return Ok(Observation::Accepted { user_message: user });
        }
        let Some(user) = self.user.as_deref() else {
            return Ok(Observation::Other);
        };
        let p = v.get("payload").unwrap_or(v);
        if scope(v, p)? != Some(self.session.as_str())
            || string(
                p,
                &[
                    "user_message_id",
                    "reply_to_message_id",
                    "parent_message_id",
                ],
            ) != Some(user)
        {
            return Ok(Observation::Other);
        }
        if !matches!(
            string(v, &["event", "event_name"]),
            Some("message.assistant" | "delta.message_done")
        ) {
            return Ok(Observation::Other);
        }
        let seq = v
            .get("seq")
            .and_then(Value::as_u64)
            .ok_or(Error::Protocol)?;
        if self.last_seq.is_some_and(|n| seq <= n) {
            return Ok(Observation::Other);
        }
        self.last_seq = Some(seq);
        let msg = id(string(p, &["message_id", "assistant_message_id"]).ok_or(Error::Protocol)?)?;
        let Some(text) = visible(p)? else {
            return Ok(Observation::Other);
        };
        if !self.done.insert(msg.into()) {
            return Ok(Observation::Other);
        }
        Ok(Observation::Bubble(TextMessage {
            id: msg.into(),
            role: Role::Assistant,
            text,
            time_ms: v.get("ts_ms").and_then(Value::as_u64),
        }))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn fragmented_ndjson_and_exact_turn_scope() {
        let mut lines = JsonLines::new();
        let wire = "{\"session_id\":\"s\",\"message_id\":\"u\"}\n{\"type\":\"event\",\"event\":\"delta.message_done\",\"seq\":1,\"payload\":{\"session_id\":\"s\",\"user_message_id\":\"u\",\"message_id\":\"a\",\"text\":\"Привет 🐱\"}}\n";
        let mut turn = Turn::new("s").unwrap();
        let mut observations = vec![];
        for chunk in wire.as_bytes().chunks(3) {
            for v in lines.push(chunk).unwrap() {
                observations.push(turn.observe(&v).unwrap());
            }
        }
        assert!(lines.finish().unwrap().is_none());
        assert_eq!(observations.len(), 2);
        assert!(matches!(&observations[1],Observation::Bubble(m) if m.text=="Привет 🐱"));
        assert_eq!(turn.observe(&json!({"type":"event","event":"delta.message_done","seq":2,"payload":{"session_id":"other","user_message_id":"u","message_id":"b","text":"foreign"}})).unwrap(),Observation::Other);
        assert_eq!(turn.observe(&json!({"type":"event","event":"delta.message_done","seq":3,"payload":{"session_id":"s","user_message_id":"other","message_id":"b","text":"foreign"}})).unwrap(),Observation::Other);
    }
    #[test]
    fn malformed_and_session_history_scope() {
        let mut p = JsonLines::new();
        assert!(p.push(b"{\n").is_err());
        assert!(p.push(b"{}\n").is_err());
        let rows=sessions(&json!({"ok":true,"result":{"sessions":[{"id":"a","title":"A"},{"id":"b","title":"B","pinned":true}]}})).unwrap();
        assert_eq!(rows[0].id, "b");
        let raw = json!({"session_id":"s","messages":[{"event":"message.user","payload":{"message_id":"u","text":"hello"}},{"event":"message.assistant","payload":{"message_id":"a","text":"world"}},{"event":"tool","payload":{"text":"private"}}]});
        assert_eq!(history("s", &raw).unwrap().len(), 2);
        assert!(history("other", &raw).is_err());
        assert!(
            Turn::new("s")
                .unwrap()
                .observe(&json!({"session_id":"other","message_id":"u"}))
                .is_err()
        );
    }
}
