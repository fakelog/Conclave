//! Hark's exact native project/text delivery and bounded snapshot/patch reader.
//! Based on BotArk harkClient.ts / harkProjects.ts (MIT). Accepts only an
//! explicitly supplied Cookie header, never extracts browser credentials.
//! Asynchronous sends are accepted, not reported as finished replies.
use crate::{
    Account, Adapter, Delivery, Error, Id, MAX_TEXT, Message, Provider, Result, Role, SendOutcome,
    provider::{path, validate_endpoint},
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub id: String,
    pub title: String,
}
fn cookie(raw: &str) -> Result<String> {
    let raw = raw
        .trim()
        .strip_prefix("Cookie:")
        .unwrap_or(raw.trim())
        .trim();
    if raw.is_empty() || raw.len() > 16384 || raw.chars().any(char::is_control) {
        return Err(Error::Invalid("Hark session cookie"));
    }
    let mut seen = BTreeSet::new();
    let mut out = vec![];
    for p in raw.split(';') {
        let (name, value) = p
            .trim()
            .split_once('=')
            .ok_or(Error::Invalid("Cookie header must use name=value pairs"))?;
        let (name, value) = (name.trim(), value.trim());
        if name.is_empty()
            || value.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
            || !value
                .bytes()
                .all(|b| (0x21..=0x7e).contains(&b) && !matches!(b, b'"' | b',' | b'\\'))
            || !seen.insert(name)
        {
            return Err(Error::Invalid("cookie pair"));
        }
        out.push(format!("{name}={value}"));
    }
    if out.is_empty() {
        return Err(Error::MissingCredential);
    }
    Ok(out.join("; "))
}
fn id(raw: &str) -> Result<&str> {
    if raw.is_empty() || raw.len() > 256 || raw.chars().any(char::is_control) {
        Err(Error::Protocol)
    } else {
        Ok(raw)
    }
}
impl Adapter {
    fn hark_request(
        &self,
        a: &Account,
        secret: Option<&str>,
        parts: &[&str],
        query: &[(&str, &str)],
        body: Option<Value>,
    ) -> Result<Value> {
        if a.provider != Provider::Hark {
            return Err(Error::Unsupported);
        }
        let auth = cookie(secret.ok_or(Error::MissingCredential)?)?;
        let mut u = path(&validate_endpoint(a.provider, &a.base_url)?, parts)?;
        if !query.is_empty() {
            u.query_pairs_mut().extend_pairs(query.iter().copied());
        }
        let mut req = self
            .client
            .request(
                if body.is_some() {
                    reqwest::Method::POST
                } else {
                    reqwest::Method::GET
                },
                u,
            )
            .header(reqwest::header::COOKIE, auth)
            .header("Accept", "application/json")
            .header("Origin", "https://app.hark.com")
            .header("Referer", "https://app.hark.com/")
            .header("X-Hark-Locale", "en-US")
            .header("X-Hark-Timezone", "UTC");
        if let Some(b) = body {
            req = req.json(&b)
        }
        Self::json(Self::checked(req.send())?)
    }
    pub fn hark_projects(&self, a: &Account, secret: Option<&str>) -> Result<Vec<Project>> {
        let v = self.hark_request(a, secret, &["conversations"], &[], None)?;
        let rows = v
            .as_array()
            .or_else(|| v.get("conversations").and_then(Value::as_array))
            .ok_or(Error::Protocol)?;
        rows.iter()
            .take(200)
            .filter(|r| r.get("archivedAt").is_none_or(Value::is_null))
            .map(|r| {
                Ok(Project {
                    id: id(r.get("id").and_then(Value::as_str).ok_or(Error::Protocol)?)?.into(),
                    title: r
                        .get("title")
                        .and_then(Value::as_str)
                        .unwrap_or("Main conversation")
                        .chars()
                        .take(150)
                        .collect(),
                })
            })
            .collect()
    }
    pub fn hark_create_project(
        &self,
        a: &Account,
        secret: Option<&str>,
        title: &str,
    ) -> Result<Project> {
        if title.trim().is_empty() || title.len() > 150 {
            return Err(Error::Invalid("project title"));
        }
        let v = self.hark_request(
            a,
            secret,
            &["conversations"],
            &[],
            Some(json!({"title":title,"autoTitle":false,"timezone":"UTC"})),
        )?;
        let project = v.get("conversation").unwrap_or(&v);
        let project_id = project
            .get("id")
            .or_else(|| project.get("conversationId"))
            .or_else(|| project.get("conversation_id"))
            .and_then(Value::as_str)
            .ok_or(Error::Protocol)?;
        Ok(Project {
            id: id(project_id)?.into(),
            title: title.into(),
        })
    }
    pub fn hark_send(
        &self,
        a: &Account,
        secret: Option<&str>,
        text: &str,
        request_id: Id,
    ) -> Result<SendOutcome> {
        if text.trim().is_empty() || text.len() > MAX_TEXT {
            return Err(Error::Invalid("message"));
        }
        let project = id(a
            .hark_project
            .as_deref()
            .ok_or(Error::Invalid("select Hark project"))?)?;
        let response = Uuid::new_v4().to_string();
        self.hark_request(a,secret,&["messages","send"],&[("cid",project)],Some(json!({"timezone":"UTC","conversationId":project,"message":text,"idempotencyKey":request_id.to_string(),"responseMessageId":response})))?;
        Ok(SendOutcome::Accepted { remote_id: None })
    }
    pub fn hark_history(&self, a: &Account, secret: Option<&str>) -> Result<Vec<Message>> {
        let project = id(a
            .hark_project
            .as_deref()
            .ok_or(Error::Invalid("select Hark project"))?)?;
        let manager = Uuid::new_v4().to_string();
        let v = self.hark_request(
            a,
            secret,
            &["sync", "poll"],
            &[
                ("conversationId", project),
                ("manager", &manager),
                ("v", "2"),
                ("mode", "in_tab"),
                ("dial", "initial"),
                ("first", "1"),
            ],
            None,
        )?;
        let frames = v
            .get("frames")
            .and_then(Value::as_array)
            .ok_or(Error::Protocol)?;
        if frames.len() > 10000 {
            return Err(Error::Limit);
        }
        let mut history = History::default();
        for f in frames {
            history.apply(f.as_str().ok_or(Error::Protocol)?)?;
        }
        history.messages()
    }
}
#[derive(Default)]
struct History {
    order: Vec<String>,
    rows: BTreeMap<String, Value>,
}
impl History {
    fn put(&mut self, mid: &str, row: Value) -> Result<()> {
        id(mid)?;
        if !row.is_object() {
            return Err(Error::Protocol);
        }
        if !self.rows.contains_key(mid) {
            if self.order.len() >= 1000 {
                return Err(Error::Limit);
            }
            self.order.push(mid.into());
        }
        self.rows.insert(mid.into(), row);
        Ok(())
    }
    fn apply(&mut self, frame: &str) -> Result<()> {
        if frame.len() > 8 * 1024 * 1024 {
            return Err(Error::Limit);
        }
        let v: Value = serde_json::from_str(frame).map_err(|_| Error::Protocol)?;
        match v.get("type").and_then(Value::as_str) {
            Some("snapshot") => {
                self.order.clear();
                self.rows.clear();
                let data = v.get("data").ok_or(Error::Protocol)?;
                if v.get("shape").and_then(Value::as_str) == Some("records") {
                    let rows = data
                        .get("messages")
                        .and_then(Value::as_object)
                        .ok_or(Error::Protocol)?;
                    if let Some(log) = data.get("log").and_then(Value::as_array) {
                        for l in log {
                            if let Some(mid) = l.get("id").and_then(Value::as_str)
                                && let Some(row) = rows.get(mid)
                            {
                                self.put(mid, row.clone())?;
                            }
                        }
                    }
                    for (mid, row) in rows {
                        if !self.rows.contains_key(mid) {
                            self.put(mid, row.clone())?;
                        }
                    }
                } else {
                    let rows = data
                        .get("messages")
                        .or_else(|| data.get("items"))
                        .or_else(|| data.pointer("/conversation/messages"))
                        .and_then(Value::as_array)
                        .ok_or(Error::Protocol)?;
                    for row in rows {
                        let mid = row
                            .get("id")
                            .or_else(|| row.get("messageId"))
                            .and_then(Value::as_str)
                            .ok_or(Error::Protocol)?;
                        self.put(mid, row.clone())?;
                    }
                }
            }
            Some("patches") => {
                let patches = v
                    .get("data")
                    .and_then(Value::as_array)
                    .ok_or(Error::Protocol)?;
                for p in patches {
                    let op = p.get("op").and_then(Value::as_str).unwrap_or("");
                    let mid = p
                        .get("id")
                        .or_else(|| p.get("messageId"))
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    if matches!(op, "entry_add" | "message_add")
                        && p.get("entry")
                            .and_then(Value::as_str)
                            .is_none_or(|s| s == "message")
                    {
                        self.put(mid, p.get("value").cloned().ok_or(Error::Protocol)?)?;
                    } else if op == "message_update" || op == "entry_update" {
                        if let Some(row) = self.rows.get_mut(mid).and_then(Value::as_object_mut)
                            && let Some(fields) = p.get("fields").and_then(Value::as_object)
                        {
                            for key in [
                                "content",
                                "text",
                                "message",
                                "isStreaming",
                                "jobStatus",
                                "role",
                                "author",
                            ] {
                                if let Some(value) = fields.get(key) {
                                    row.insert(key.into(), value.clone());
                                }
                            }
                        }
                    }
                }
            }
            _ => return Err(Error::Protocol),
        }
        Ok(())
    }
    fn messages(&self) -> Result<Vec<Message>> {
        let mut out = vec![];
        for mid in &self.order {
            let row = &self.rows[mid];
            if row.get("isStreaming").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            let role = match row
                .get("role")
                .or_else(|| row.get("author"))
                .and_then(Value::as_str)
            {
                Some("user") => Role::User,
                Some("assistant") => Role::Assistant,
                _ => continue,
            };
            if let Some(text) = row
                .get("content")
                .or_else(|| row.get("text"))
                .or_else(|| row.get("message"))
                .and_then(Value::as_str)
                && !text.trim().is_empty()
            {
                let mut m = Message::new(role, text.into(), None, Delivery::Accepted)?;
                m.remote_id = Some(mid.clone());
                out.push(m);
            }
        }
        Ok(out)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cookie_is_explicit_and_validated() {
        assert_eq!(
            cookie("Cookie: __Secure-hark.session_token=example; other=123").unwrap(),
            "__Secure-hark.session_token=example; other=123"
        );
        assert!(cookie("a=1\r\nHost: evil").is_err());
        assert!(cookie("a=1; a=2").is_err());
    }
    #[test]
    fn snapshots_and_patches_keep_order() {
        let mut h = History::default();
        h.apply(r#"{"type":"snapshot","shape":"records","data":{"messages":{"b":{"role":"assistant","content":"b"},"a":{"role":"user","content":"a"}},"log":[{"id":"a"},{"id":"b"}]}}"#).unwrap();
        h.apply(r#"{"type":"patches","data":[{"op":"message_update","id":"b","fields":{"content":"changed"}}]}"#).unwrap();
        let m = h.messages().unwrap();
        assert_eq!(
            m.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(),
            ["a", "changed"]
        );
    }
}
