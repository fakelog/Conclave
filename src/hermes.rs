//! Hermes native API: explicit sessions, correlated run state and per-request
//! approval. Protocol adapted from BotArk's hermesClient.ts (MIT).
use crate::{
    Account, Adapter, Delivery, Error, MAX_TEXT, Message, Provider, Result, Role,
    provider::{path, validate_endpoint},
    sse,
};
use serde_json::{Value, json};
use std::{
    io::Read,
    sync::atomic::{AtomicBool, Ordering},
};
use url::Url;
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub id: String,
    pub title: String,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Approval {
    pub run_id: String,
    pub request_id: String,
    pub detail: String,
}
#[derive(Debug, Clone)]
pub enum Event {
    Delta(String),
    Activity(String),
    Started(String),
    Approval(Approval),
}
fn root(a: &Account) -> Result<Url> {
    if a.provider != Provider::Hermes {
        return Err(Error::Unsupported);
    }
    let mut u = validate_endpoint(a.provider, &a.base_url)?;
    if u.path().trim_end_matches('/').ends_with("/v1") {
        let mut p = u.path().trim_end_matches('/').to_owned();
        p.truncate(p.len() - 3);
        u.set_path(&p);
    }
    Ok(u)
}
fn bounded_id(v: &str) -> Result<&str> {
    if v.is_empty() || v.len() > 256 || v.chars().any(char::is_control) {
        Err(Error::Protocol)
    } else {
        Ok(v)
    }
}
fn session_row(v: &Value) -> Result<Session> {
    let id = bounded_id(v.get("id").and_then(Value::as_str).ok_or(Error::Protocol)?)?;
    Ok(Session {
        id: id.into(),
        title: v
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("Untitled")
            .chars()
            .take(150)
            .collect(),
    })
}
impl Adapter {
    pub fn hermes_sessions(&self, a: &Account, secret: Option<&str>) -> Result<Vec<Session>> {
        let mut url = path(&root(a)?, &["api", "sessions"])?;
        url.query_pairs_mut().append_pair("limit", "50");
        let v = Self::json(self.request(a, secret, url, reqwest::Method::GET, None)?)?;
        let rows = v
            .get("data")
            .and_then(Value::as_array)
            .ok_or(Error::Protocol)?;
        rows.iter()
            .take(50)
            .filter(|v| !v.get("archived").and_then(Value::as_bool).unwrap_or(false))
            .map(session_row)
            .collect()
    }
    pub fn hermes_create_session(
        &self,
        a: &Account,
        secret: Option<&str>,
        title: &str,
    ) -> Result<Session> {
        if title.trim().is_empty() || title.len() > 150 {
            return Err(Error::Invalid("session title"));
        }
        let u = path(&root(a)?, &["api", "sessions"])?;
        let v = Self::json(self.request(
            a,
            secret,
            u,
            reqwest::Method::POST,
            Some(json!({"source":"api_server","title":title,"model":a.model})),
        )?)?;
        session_row(v.get("session").unwrap_or(&v))
    }
    pub fn hermes_history(&self, a: &Account, secret: Option<&str>) -> Result<Vec<Message>> {
        let id = a
            .hermes_session
            .as_deref()
            .ok_or(Error::Invalid("select Hermes session"))?;
        let u = path(&root(a)?, &["api", "sessions", id, "messages"])?;
        let v = Self::json(self.request(a, secret, u, reqwest::Method::GET, None)?)?;
        let rows = v
            .get("data")
            .or_else(|| v.get("messages"))
            .and_then(Value::as_array)
            .ok_or(Error::Protocol)?;
        let mut out = vec![];
        for row in rows.iter().take(1000) {
            let role = match row.get("role").and_then(Value::as_str) {
                Some("user") => Role::User,
                Some("assistant") => Role::Assistant,
                _ => continue,
            };
            let Some(text) = row
                .get("content")
                .or_else(|| row.get("text"))
                .and_then(Value::as_str)
            else {
                continue;
            };
            if let Ok(mut m) = Message::new(role, text.into(), None, Delivery::Accepted) {
                m.remote_id = row.get("id").and_then(Value::as_str).map(str::to_owned);
                out.push(m);
            }
        }
        Ok(out)
    }
    pub fn hermes_approval(
        &self,
        a: &Account,
        secret: Option<&str>,
        approval: &Approval,
        allow: bool,
    ) -> Result<()> {
        bounded_id(&approval.run_id)?;
        bounded_id(&approval.request_id)?;
        let u = path(&root(a)?, &["v1", "runs", &approval.run_id, "approval"])?;
        // Never issue session-wide or always allow. A single ID maps to exactly one confirmation.
        self.request(
            a,
            secret,
            u,
            reqwest::Method::POST,
            Some(json!({"choice":if allow{"once"}else{"deny"},"request_id":approval.request_id})),
        )?;
        Ok(())
    }
    pub fn hermes_stop(&self, a: &Account, secret: Option<&str>, run_id: &str) -> Result<()> {
        let u = path(&root(a)?, &["v1", "runs", bounded_id(run_id)?, "stop"])?;
        let v = Self::json(self.request(a, secret, u, reqwest::Method::POST, Some(json!({})))?)?;
        if v.get("run_id")
            .and_then(Value::as_str)
            .is_some_and(|id| id != run_id)
        {
            return Err(Error::Protocol);
        }
        if v.get("stopped").and_then(Value::as_bool) == Some(true)
            || v.get("status").and_then(Value::as_str).is_some_and(|s| {
                matches!(
                    s,
                    "stopping" | "stopped" | "cancelled" | "completed" | "failed" | "interrupted"
                )
            })
        {
            Ok(())
        } else {
            Err(Error::Protocol)
        }
    }
    pub fn hermes_native_stream(
        &self,
        a: &Account,
        secret: Option<&str>,
        text: &str,
        cancel: &AtomicBool,
        mut event: impl FnMut(Event),
    ) -> Result<String> {
        if text.trim().is_empty() || text.len() > MAX_TEXT {
            return Err(Error::Invalid("message"));
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let id = bounded_id(
            a.hermes_session
                .as_deref()
                .ok_or(Error::Invalid("select Hermes session"))?,
        )?;
        let u = path(&root(a)?, &["api", "sessions", id, "chat", "stream"])?;
        self.check_route(a)?;
        let key = Self::cred(a, secret)?;
        let mut req = self
            .client
            .post(u)
            .header("Accept", "text/event-stream")
            .header("X-Hermes-Session-Key", hermes_session_key(a.id))
            .json(&json!({"message":text,"model":a.model}));
        if !key.is_empty() {
            req = req.bearer_auth(key)
        }
        let mut res = Self::checked(req.send())?;
        if !res
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|s| s.starts_with("text/event-stream"))
        {
            return Err(Error::Protocol);
        }
        let mut state = Run::default();
        let mut parser = sse::Parser::default();
        let mut buf = [0u8; 8192];
        let mut bytes = 0usize;
        loop {
            if cancel.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            let n = res.read(&mut buf).map_err(|_| Error::Transport)?;
            if n == 0 {
                for f in parser.flush()? {
                    state.frame(id, f, &mut event)?
                }
                break;
            }
            bytes = bytes.checked_add(n).ok_or(Error::Limit)?;
            if bytes > 8 * 1024 * 1024 {
                return Err(Error::Limit);
            }
            for f in parser.feed(&buf[..n])? {
                state.frame(id, f, &mut event)?;
            }
            if state.terminal {
                break;
            }
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        if !state.terminal || state.text.trim().is_empty() {
            return Err(Error::Protocol);
        }
        Ok(state.text)
    }
}
#[derive(Default)]
struct Run {
    run: Option<String>,
    text: String,
    terminal: bool,
}
impl Run {
    fn frame(
        &mut self,
        session: &str,
        frame: sse::Frame,
        emit: &mut impl FnMut(Event),
    ) -> Result<()> {
        if frame.data == "[DONE]" {
            self.terminal = true;
            return Ok(());
        }
        if frame.data.trim().is_empty() {
            return Ok(());
        }
        let v: Value = serde_json::from_str(&frame.data).map_err(|_| Error::Protocol)?;
        if v.get("session_id")
            .and_then(Value::as_str)
            .is_some_and(|s| s != session)
        {
            return Err(Error::Protocol);
        }
        let kind = if frame.event != "message" {
            frame.event.as_str()
        } else {
            v.get("type")
                .or_else(|| v.get("event"))
                .and_then(Value::as_str)
                .unwrap_or("")
        };
        if let Some(run) = v.get("run_id").and_then(Value::as_str) {
            bounded_id(run)?;
            if self.run.as_deref().is_some_and(|r| r != run) {
                return Err(Error::Protocol);
            }
            if self.run.is_none() {
                self.run = Some(run.to_owned());
                emit(Event::Started(run.to_owned()));
            }
        }
        match kind {
            "assistant.delta" => {
                if let Some(delta) = v.get("delta").and_then(Value::as_str) {
                    if self.text.len().saturating_add(delta.len()) > MAX_TEXT {
                        return Err(Error::Limit);
                    }
                    self.text.push_str(delta);
                    emit(Event::Delta(delta.into()));
                }
            }
            "assistant.completed" => {
                if v.get("partial") == Some(&Value::Bool(true))
                    || v.get("interrupted") == Some(&Value::Bool(true))
                    || v.get("completed") == Some(&Value::Bool(false))
                {
                    return Err(Error::Protocol);
                }
                if let Some(text) = v.get("content").and_then(Value::as_str) {
                    if text.len() > MAX_TEXT {
                        return Err(Error::Limit);
                    }
                    self.text = text.into();
                }
            }
            "approval.request" => {
                let run = self.run.as_ref().ok_or(Error::Protocol)?;
                let id = bounded_id(
                    v.get("request_id")
                        .or_else(|| v.get("id"))
                        .and_then(Value::as_str)
                        .ok_or(Error::Protocol)?,
                )?;
                let detail = v
                    .get("command")
                    .or_else(|| v.get("description"))
                    .and_then(Value::as_str)
                    .unwrap_or("Hermes requests approval");
                emit(Event::Approval(Approval {
                    run_id: run.clone(),
                    request_id: id.into(),
                    detail: detail.chars().take(2048).collect(),
                }));
            }
            "tool.started"
            | "tool.completed"
            | "tool.failed"
            | "tool.progress"
            | "assistant.commentary" => emit(Event::Activity(
                v.get("tool_name")
                    .or_else(|| v.get("text"))
                    .and_then(Value::as_str)
                    .unwrap_or(kind)
                    .chars()
                    .take(160)
                    .collect(),
            )),
            "run.failed" | "error" => return Err(Error::Protocol),
            "run.cancelled" => return Err(Error::Cancelled),
            "run.completed" | "done" => self.terminal = true,
            _ => {}
        }
        Ok(())
    }
}
// Wire identity is deliberately independent from the display/CLI name.
// Renaming it would silently change the remote session/cache namespace.
fn hermes_session_key(id: crate::Id) -> String {
    format!("dotpool:{id}")
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn renamed_app_keeps_original_remote_session_key() {
        let id = crate::Id::parse_str("01234567-89ab-cdef-0123-456789abcdef").unwrap();
        assert_eq!(
            hermes_session_key(id),
            "dotpool:01234567-89ab-cdef-0123-456789abcdef"
        );
    }
    #[test]
    fn rejects_changed_session_run_and_scopes_approval() {
        let mut r = Run::default();
        let mut events = vec![];
        let mut emit = |e| events.push(e);
        let frame = |event: &str, data: &str| sse::Frame {
            event: event.into(),
            data: data.into(),
        };
        r.frame(
            "s",
            frame("run.started", r#"{"run_id":"r","session_id":"s"}"#),
            &mut emit,
        )
        .unwrap();
        r.frame(
            "s",
            frame(
                "approval.request",
                r#"{"run_id":"r","request_id":"a","command":"example"}"#,
            ),
            &mut emit,
        )
        .unwrap();
        assert!(
            r.frame(
                "s",
                frame("assistant.delta", r#"{"run_id":"evil","delta":"x"}"#),
                &mut emit
            )
            .is_err()
        );
        assert!(matches!(&events[1],Event::Approval(a) if a.run_id=="r"&&a.request_id=="a"));
    }
}
