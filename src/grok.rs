//! Grok Bot native ConnectRPC (JSON subset). Protocol shape adapted from
//! BotArk connectClient.ts and grokTranscriptDecoder.ts under MIT.
//! Explicit bearer only: no fabricated device checksum, client fingerprint,
//! token refresh automation, quota evasion or browser-session extraction.
use crate::{
    Account, Adapter, Delivery, Error, Id, MAX_TEXT, Message, Provider, Result, Role, SendOutcome,
    provider::{path, validate_endpoint},
};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD},
};
use serde_json::{Value, json};
use std::collections::BTreeSet;
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    pub id: String,
    pub name: String,
}
const SERVICE: &str = "aiserver.v1.GrokBotService";
fn id(s: &str) -> Result<&str> {
    if s.is_empty() || s.len() > 256 || s.chars().any(char::is_control) {
        Err(Error::Protocol)
    } else {
        Ok(s)
    }
}
impl Adapter {
    fn grok_rpc(
        &self,
        a: &Account,
        secret: Option<&str>,
        method: &'static str,
        body: Value,
    ) -> Result<Value> {
        if a.provider != Provider::GrokBot {
            return Err(Error::Unsupported);
        }
        self.check_route(a)?;
        let key = Self::cred(a, secret)?;
        let url = path(
            &validate_endpoint(a.provider, &a.base_url)?,
            &[SERVICE, method],
        )?;
        let response = self
            .client
            .post(url)
            .bearer_auth(key)
            .header("Connect-Protocol-Version", "1")
            .header("x-sand-box-namespace", "prod")
            .header("x-request-id", uuid::Uuid::new_v4().to_string())
            .json(&body)
            .send();
        Self::json(Self::checked(response)?)
    }
    pub fn grok_agents(&self, a: &Account, secret: Option<&str>) -> Result<Vec<Agent>> {
        let v = self.grok_rpc(
            a,
            secret,
            "ListGrokBotAgents",
            json!({"include_team_agents":true,"added_team_agents_only":false}),
        )?;
        let rows = v
            .get("agents")
            .and_then(Value::as_array)
            .ok_or(Error::Protocol)?;
        let mut items = vec![];
        let mut seen = BTreeSet::new();
        for r in rows.iter().take(512) {
            let agent = id(r
                .get("id")
                .or_else(|| r.get("agent_id"))
                .or_else(|| r.get("agentId"))
                .and_then(Value::as_str)
                .ok_or(Error::Protocol)?)?;
            if seen.insert(agent) {
                items.push(Agent {
                    id: agent.into(),
                    name: r
                        .get("name")
                        .or_else(|| r.get("display_name"))
                        .and_then(Value::as_str)
                        .unwrap_or("Grok Bot")
                        .chars()
                        .take(150)
                        .collect(),
                });
            }
        }
        Ok(items)
    }
    pub fn grok_send(
        &self,
        a: &Account,
        secret: Option<&str>,
        message: &str,
        request: Id,
    ) -> Result<SendOutcome> {
        if message.trim().is_empty() || message.len() > MAX_TEXT {
            return Err(Error::Invalid("message"));
        }
        let agent = id(a
            .grok_agent
            .as_deref()
            .ok_or(Error::Invalid("select Grok Bot agent"))?)?;
        let mid = request.to_string();
        self.grok_rpc(a,secret,"SendGrokBotUserMessage",json!({"agent_id":agent,"message_id":mid,"text":message,"sent_at_ms":crate::now_ms(),"is_fork":false,"attachment_paths":[],"attachment_names":[],"session_id":"","initiator":1,"source":1,"send_source":1,"renders_mcp_elicitation_forms":false}))?;
        Ok(SendOutcome::Accepted {
            remote_id: Some(mid),
        })
    }
    pub fn grok_history(&self, a: &Account, secret: Option<&str>) -> Result<Vec<Message>> {
        let agent = id(a
            .grok_agent
            .as_deref()
            .ok_or(Error::Invalid("select Grok Bot agent"))?)?;
        let v = self.grok_rpc(
            a,
            secret,
            "ListGrokBotTranscriptEntries",
            json!({"agent_id":agent,"session_id":"","limit":50}),
        )?;
        let rows = v
            .get("entries")
            .and_then(Value::as_array)
            .ok_or(Error::Protocol)?;
        let mut out = vec![];
        for r in rows.iter().take(50) {
            if let Some(m) = decode_entry(r, agent)? {
                out.push(m)
            }
        }
        out.sort_by_key(|(seq, m)| (*seq, m.created_at_ms));
        Ok(out.into_iter().map(|(_, m)| m).collect())
    }
}
fn decode_entry(v: &Value, agent: &str) -> Result<Option<(u64, Message)>> {
    let Some(raw) = v.as_object() else {
        return Ok(None);
    };
    let mut entry = v.clone();
    if let Some(b) = v
        .get("body")
        .and_then(Value::as_str)
        .filter(|b| !b.is_empty())
    {
        if b.len() > MAX_TEXT * 4 {
            return Err(Error::Limit);
        }
        let decoded = STANDARD
            .decode(b)
            .or_else(|_| STANDARD_NO_PAD.decode(b))
            .or_else(|_| URL_SAFE.decode(b))
            .or_else(|_| URL_SAFE_NO_PAD.decode(b))
            .map_err(|_| Error::Protocol)?;
        let mut value: Value = serde_json::from_slice(&decoded).map_err(|_| Error::Protocol)?;
        let map = value.as_object_mut().ok_or(Error::Protocol)?;
        for (k, val) in raw {
            map.insert(k.clone(), val.clone());
        }
        entry = value;
    }
    let scope = entry
        .get("agent_id")
        .or_else(|| entry.get("agentId"))
        .and_then(Value::as_str);
    if scope.is_some_and(|a| a != agent)
        || entry
            .get("session_id")
            .or_else(|| entry.get("sessionId"))
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty())
    {
        return Ok(None);
    }
    if entry
        .get("is_streaming")
        .or_else(|| entry.get("isStreaming"))
        .and_then(Value::as_bool)
        == Some(true)
    {
        return Ok(None);
    }
    let kind = entry
        .get("kind")
        .or_else(|| entry.get("type"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if matches!(kind, "tool-call" | "event" | "feedback") {
        return Ok(None);
    }
    let actor = entry
        .get("role")
        .or_else(|| entry.pointer("/sender/type"))
        .or_else(|| entry.pointer("/message/role"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    let role = if actor == "user" || actor.ends_with("_user") {
        Role::User
    } else if matches!(actor.as_str(), "assistant" | "bot" | "agent")
        || actor.ends_with("_assistant")
        || kind == "send-message"
    {
        Role::Assistant
    } else {
        return Ok(None);
    };
    let Some(text) = entry
        .get("text")
        .or_else(|| entry.get("content"))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .or_else(|| entry.pointer("/message/text").and_then(Value::as_str))
        .or_else(|| entry.pointer("/message/content").and_then(Value::as_str))
    else {
        return Ok(None);
    };
    let mid = entry
        .get("id")
        .or_else(|| entry.get("entry_id"))
        .or_else(|| entry.get("entryId"))
        .or_else(|| entry.get("message_id"))
        .and_then(Value::as_str)
        .ok_or(Error::Protocol)?;
    let seq = entry
        .get("seq")
        .and_then(|n| n.as_u64().or_else(|| n.as_str()?.parse().ok()))
        .unwrap_or(0);
    let mut m = Message::new(role, text.into(), None, Delivery::Accepted)?;
    m.remote_id = Some(id(mid)?.into());
    if let Some(t) = entry
        .get("timestamp_ms")
        .or_else(|| entry.get("timestampMs"))
        .and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok()))
    {
        m.created_at_ms = t;
    }
    Ok(Some((seq, m)))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transcript_envelope_and_scope() {
        let encoded = STANDARD.encode(r#"{"role":"assistant","message":{"text":"hello"}}"#);
        let v = json!({"agent_id":"a","id":"m","seq":"2","body":encoded});
        let (seq, m) = decode_entry(&v, "a").unwrap().unwrap();
        assert_eq!(seq, 2);
        assert_eq!(m.text, "hello");
        assert!(decode_entry(&v, "b").unwrap().is_none());
    }
}
