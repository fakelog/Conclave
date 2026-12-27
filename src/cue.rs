//! Cue by Manus, REST v2 API-key profile (BotArk cueOpenApi.ts, MIT).
//! Fixed Manus origin, explicit API key only, no web-token refresh/session
//! recapture, no implicit default task, no synthetic completion.
use crate::{
    Account, Adapter, Delivery, Error, MAX_TEXT, Message, Provider, Result, Role, SendOutcome,
    provider::{path, validate_endpoint},
};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Agent {
    pub id: String,
    pub task: String,
    pub name: String,
}
fn safe_id(s: &str) -> Result<&str> {
    if s.is_empty() || s.len() > 240 || s.chars().any(char::is_control) {
        Err(Error::Invalid("Cue identifier"))
    } else {
        Ok(s)
    }
}
pub fn validate_selection(a: &Account) -> Result<()> {
    match (&a.cue_agent, &a.cue_task) {
        (None, None) => Ok(()),
        (Some(agent), Some(task)) if a.provider == Provider::Cue => {
            safe_id(agent)?;
            safe_id(task)?;
            Ok(())
        }
        _ => Err(Error::Invalid("Cue agent/task selection")),
    }
}
fn selected(a: &Account) -> Result<&str> {
    validate_selection(a)?;
    a.cue_task
        .as_deref()
        .ok_or(Error::Invalid("select Cue agent/task first"))
}
fn parse_agents(v: &Value) -> Result<Vec<Agent>> {
    let rows = v
        .get("data")
        .and_then(Value::as_array)
        .ok_or(Error::Protocol)?;
    if rows.len() > 512 {
        return Err(Error::Limit);
    }
    let mut ids = BTreeSet::new();
    let mut out = vec![];
    for row in rows {
        let Some(id) = row.get("id").and_then(Value::as_str) else {
            continue;
        };
        let Some(task) = row.get("task_id").and_then(Value::as_str) else {
            continue;
        };
        safe_id(id)?;
        safe_id(task)?;
        if !ids.insert(id) {
            return Err(Error::Protocol);
        }
        let name = row
            .get("nickname")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(id)
            .chars()
            .filter(|c| !c.is_control())
            .take(150)
            .collect();
        out.push(Agent {
            id: id.into(),
            task: task.into(),
            name,
        });
    }
    Ok(out)
}
fn cue_url(a: &Account, endpoint: &'static str, query: &[(&str, &str)]) -> Result<url::Url> {
    if a.provider != Provider::Cue {
        return Err(Error::Unsupported);
    }
    let mut u = path(&validate_endpoint(a.provider, &a.base_url)?, &[endpoint])?;
    if !query.is_empty() {
        u.query_pairs_mut().extend_pairs(query.iter().copied());
    }
    Ok(u)
}
fn verify_scope(v: &Value, task: &str) -> Result<()> {
    if let Some(scope) = v.get("task_id")
        && scope.as_str() != Some(task)
    {
        return Err(Error::Protocol);
    }
    Ok(())
}
fn send_body(a: &Account, text: &str) -> Result<Value> {
    if text.trim().is_empty() || text.len() > MAX_TEXT {
        return Err(Error::Invalid("message"));
    }
    Ok(json!({"task_id":selected(a)?,"message":{"content":text}}))
}
fn page_messages(
    a: &Account,
    task: &str,
    v: &Value,
    seen: &mut BTreeSet<String>,
) -> Result<Vec<Message>> {
    verify_scope(v, task)?;
    let rows = v
        .get("messages")
        .and_then(Value::as_array)
        .ok_or(Error::Protocol)?;
    if rows.len() > 300 {
        return Err(Error::Limit);
    }
    let mut out = vec![];
    for row in rows {
        let (role, field) = match row.get("type").and_then(Value::as_str) {
            Some("user_message") => (Role::User, "user_message"),
            Some("assistant_message") => (Role::Assistant, "assistant_message"),
            _ => continue,
        };
        let Some(id) = row.get("id").and_then(Value::as_str) else {
            continue;
        };
        safe_id(id)?;
        let Some(text) = row
            .get(field)
            .and_then(|m| m.get("content"))
            .and_then(Value::as_str)
            .filter(|t| !t.trim().is_empty())
        else {
            continue;
        };
        if text.len() > MAX_TEXT {
            return Err(Error::Limit);
        }
        if !seen.insert(id.to_owned()) {
            continue;
        }
        let mut m = Message::new(
            role,
            text.into(),
            if role == Role::Assistant {
                Some(a.id)
            } else {
                None
            },
            Delivery::Accepted,
        )?;
        m.remote_id = Some(format!("cue:{task}:{id}"));
        if let Some(t) = row
            .get("created_at")
            .or_else(|| row.get("timestamp"))
            .and_then(Value::as_u64)
        {
            m.created_at_ms = if t < 1_000_000_000_000 {
                t.saturating_mul(1000)
            } else {
                t
            };
        }
        out.push(m);
    }
    Ok(out)
}
impl Adapter {
    fn cue_request(
        &self,
        a: &Account,
        secret: Option<&str>,
        endpoint: &'static str,
        query: &[(&str, &str)],
        body: Option<Value>,
    ) -> Result<Value> {
        self.check_route(a)?;
        let key = Self::cred(a, secret)?;
        if !key.bytes().all(|b| (0x21..=0x7e).contains(&b)) {
            return Err(Error::Invalid("Cue API key"));
        }
        let u = cue_url(a, endpoint, query)?;
        let mut req = self
            .client
            .request(
                if body.is_some() {
                    Method::POST
                } else {
                    Method::GET
                },
                u,
            )
            .header("x-manus-api-key", key)
            .header("Accept", "application/json");
        if let Some(b) = body {
            req = req.json(&b);
        }
        let value = Self::json(Self::checked(req.send())?)?;
        if value.get("ok").and_then(Value::as_bool) != Some(true) {
            return Err(Error::Protocol);
        }
        Ok(value)
    }
    pub fn cue_agents(&self, a: &Account, secret: Option<&str>) -> Result<Vec<Agent>> {
        parse_agents(&self.cue_request(a, secret, "agent.list", &[], None)?)
    }
    pub fn cue_send(&self, a: &Account, secret: Option<&str>, text: &str) -> Result<SendOutcome> {
        let body = send_body(a, text)?;
        let result = self.cue_request(a, secret, "task.sendMessage", &[], Some(body))?;
        verify_scope(&result, selected(a)?)?;
        Ok(SendOutcome::Accepted { remote_id: None })
    }
    pub fn cue_history(&self, a: &Account, secret: Option<&str>) -> Result<Vec<Message>> {
        let task = selected(a)?;
        let mut cursor: Option<String> = None;
        let mut seen_cursors = BTreeSet::new();
        let mut seen_ids = BTreeSet::new();
        let mut result = vec![];
        for _ in 0..5 {
            let mut query = vec![("task_id", task), ("order", "asc"), ("limit", "100")];
            if let Some(c) = &cursor {
                query.push(("cursor", c));
            }
            let page = self.cue_request(a, secret, "task.listMessages", &query, None)?;
            result.extend(page_messages(a, task, &page, &mut seen_ids)?);
            if result.len() >= 300 {
                result.truncate(300);
                break;
            }
            match page
                .get("next_cursor")
                .and_then(Value::as_str)
                .filter(|c| !c.is_empty())
            {
                None => break,
                Some(c) => {
                    if c.len() > 2048
                        || c.chars().any(char::is_control)
                        || !seen_cursors.insert(c.to_owned())
                    {
                        return Err(Error::Protocol);
                    }
                    cursor = Some(c.to_owned());
                }
            }
        }
        Ok(result)
    }
    /// Explicit user-initiated request to stop the exactly selected task.
    pub fn cue_stop(&self, a: &Account, secret: Option<&str>) -> Result<()> {
        let task = selected(a)?;
        let result =
            self.cue_request(a, secret, "task.stop", &[], Some(json!({"task_id":task})))?;
        verify_scope(&result, task)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_official_origin_and_exact_task_payload() {
        let mut a =
            Account::new("fixture", Provider::Cue, Provider::Cue.default_url(), "").unwrap();
        assert!(send_body(&a, "hello").is_err());
        a.cue_agent = Some("agent-a".into());
        a.cue_task = Some("task/a?x=1".into());
        a.validate().unwrap();
        assert_eq!(
            send_body(&a, "hello").unwrap(),
            json!({"task_id":"task/a?x=1","message":{"content":"hello"}})
        );
        let url = cue_url(
            &a,
            "task.listMessages",
            &[("task_id", selected(&a).unwrap())],
        )
        .unwrap();
        assert_eq!(
            url.as_str(),
            "https://api.manus.ai/v2/task.listMessages?task_id=task%2Fa%3Fx%3D1"
        );
        assert!(verify_scope(&json!({"task_id":"different"}), selected(&a).unwrap()).is_err());
        assert!(
            Account::new(
                "evil",
                Provider::Cue,
                "https://api.manus.ai.evil.test/v2",
                ""
            )
            .is_err()
        );
    }
    #[test]
    fn advertised_agents_and_scoped_paged_text_only() {
        let v = json!({"data":[{"id":"a","task_id":"t","nickname":"Fixture"},{"id":"no-task"}]});
        let agents = parse_agents(&v).unwrap();
        assert_eq!(agents.len(), 1);
        assert_eq!(agents[0].task, "t");
        let mut a =
            Account::new("fixture", Provider::Cue, Provider::Cue.default_url(), "").unwrap();
        a.cue_agent = Some("a".into());
        a.cue_task = Some("t".into());
        let mut seen = BTreeSet::new();
        let page = json!({"task_id":"t","messages":[{"id":"1","type":"user_message","user_message":{"content":"hi"}},{"id":"2","type":"tool_call","tool_call":{"secret":"not transcript"}},{"id":"3","type":"assistant_message","assistant_message":{"content":"reply"}}]});
        let messages = page_messages(&a, "t", &page, &mut seen).unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[1].text, "reply");
        assert!(page_messages(&a, "t", &page, &mut seen).unwrap().is_empty());
        assert!(page_messages(&a, "other", &page, &mut seen).is_err());
    }
}
