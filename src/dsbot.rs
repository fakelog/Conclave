//! DS Bot direct native Channel HTTP (BotArk dsBotClient.ts, MIT).
//! Explicit session Cookie, fixed configured origin, no token exchange,
//! silent login, relay pairing or hidden credential retrieval.
use crate::{
    Account, Adapter, Delivery, Error, MAX_TEXT, Message, Provider, Result, Role, SendOutcome,
    provider::{path, validate_endpoint},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Bot,
    Room,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub kind: Kind,
    pub id: String,
    pub name: String,
}
fn safe_id(s: &str) -> Result<&str> {
    if s.is_empty() || s.len() > 240 || s.chars().any(char::is_control) {
        Err(Error::Invalid("DS Bot target id"))
    } else {
        Ok(s)
    }
}
pub fn target_key(kind: Kind, id: &str) -> Result<String> {
    Ok(format!(
        "{}:{}",
        if kind == Kind::Bot { "bot" } else { "room" },
        safe_id(id)?
    ))
}
pub fn parse_target(raw: &str) -> Result<(Kind, &str)> {
    let (prefix, id) = raw.split_once(':').ok_or(Error::Invalid("DS Bot target"))?;
    let kind = match prefix {
        "bot" => Kind::Bot,
        "room" => Kind::Room,
        _ => return Err(Error::Invalid("DS Bot target kind")),
    };
    Ok((kind, safe_id(id)?))
}
impl Target {
    pub fn key(&self) -> Result<String> {
        target_key(self.kind, &self.id)
    }
}
fn targets(value: &Value) -> Result<Vec<Target>> {
    let mut out = vec![];
    let mut seen = BTreeSet::new();
    for (kind, key) in [(Kind::Bot, "bots"), (Kind::Room, "rooms")] {
        let Some(rows) = value.get(key).and_then(Value::as_array) else {
            return Err(Error::Protocol);
        };
        if rows.len() > 512 {
            return Err(Error::Limit);
        }
        for r in rows {
            if r.get("hidden").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            let id = safe_id(r.get("id").and_then(Value::as_str).ok_or(Error::Protocol)?)?;
            if !seen.insert(target_key(kind, id)?) {
                return Err(Error::Protocol);
            }
            let name = r
                .get("name")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(id)
                .chars()
                .filter(|c| !c.is_control())
                .take(150)
                .collect();
            out.push(Target {
                kind,
                id: id.into(),
                name,
            });
        }
    }
    Ok(out)
}
fn transcript(a: &Account, kind: Kind, target: &str, v: &Value) -> Result<Vec<Message>> {
    let scope_key = if kind == Kind::Bot { "botId" } else { "roomId" };
    if let Some(scope) = v.get(scope_key)
        && scope.as_str() != Some(target)
    {
        return Err(Error::Protocol);
    }
    let rows = v
        .get("items")
        .and_then(Value::as_array)
        .ok_or(Error::Protocol)?;
    if rows.len() > 2000 {
        return Err(Error::Limit);
    }
    let mut seen = BTreeSet::new();
    let mut out = vec![];
    for row in rows {
        let role = match row.get("kind").and_then(Value::as_str) {
            Some("user") => Role::User,
            Some("bot" | "post") => Role::Assistant,
            _ => continue,
        };
        let text = row
            .get("text")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| {
                row.get("texts").and_then(Value::as_array).map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join("\n\n")
                })
            })
            .unwrap_or_default();
        if text.trim().is_empty() {
            continue;
        }
        if text.len() > MAX_TEXT {
            return Err(Error::Limit);
        }
        // Do not fabricate index-based remote identities or merge across targets.
        let Some(remote) = row.get("id").or_else(|| row.get("seq")) else {
            continue;
        };
        let raw = remote
            .as_str()
            .map(str::to_owned)
            .or_else(|| remote.as_u64().map(|i| i.to_string()))
            .ok_or(Error::Protocol)?;
        safe_id(&raw)?;
        let key = format!(
            "ds:{}:{}:{}",
            if kind == Kind::Bot { "bot" } else { "room" },
            target,
            raw
        );
        if key.len() > 512 {
            return Err(Error::Limit);
        }
        if !seen.insert(key.clone()) {
            continue;
        }
        let mut message = Message::new(
            role,
            text,
            if role == Role::Assistant {
                Some(a.id)
            } else {
                None
            },
            Delivery::Accepted,
        )?;
        message.remote_id = Some(key);
        if let Some(time) = row.get("time").and_then(Value::as_u64) {
            message.created_at_ms = time;
        }
        out.push(message);
    }
    Ok(out)
}
impl Adapter {
    fn ds_post(
        &self,
        a: &Account,
        secret: Option<&str>,
        endpoint: &'static str,
        payload: Value,
    ) -> Result<Value> {
        if a.provider != Provider::DsBot {
            return Err(Error::Unsupported);
        }
        self.check_route(a)?;
        let cookie = crate::hark::cookie(secret.ok_or(Error::MissingCredential)?)?;
        let url = path(
            &validate_endpoint(a.provider, &a.base_url)?,
            &["api", "bot"],
        )?;
        let response = self
            .client
            .post(url)
            .header(reqwest::header::COOKIE, cookie)
            .header("Accept", "application/json")
            .json(&json!({"endpoint":endpoint,"payload":payload}))
            .send();
        let value = Self::json(Self::checked(response)?)?;
        if value.get("ok").and_then(Value::as_bool) != Some(true) {
            return Err(Error::Protocol);
        }
        Ok(value.get("value").cloned().unwrap_or(Value::Null))
    }
    pub fn ds_targets(&self, a: &Account, secret: Option<&str>) -> Result<Vec<Target>> {
        targets(&self.ds_post(a, secret, "state", json!({"locale":"en","avatars":"ref"}))?)
    }
    pub fn ds_history(&self, a: &Account, secret: Option<&str>) -> Result<Vec<Message>> {
        let (kind, id) = parse_target(
            a.ds_target
                .as_deref()
                .ok_or(Error::Invalid("select DS Bot target"))?,
        )?;
        let v = match kind {
            Kind::Bot => self.ds_post(a, secret, "chat", json!({"botId":id,"steps":true}))?,
            Kind::Room => self.ds_post(a, secret, "room-chat", json!({"roomId":id}))?,
        };
        transcript(a, kind, id, &v)
    }
    pub fn ds_send(&self, a: &Account, secret: Option<&str>, text: &str) -> Result<SendOutcome> {
        if text.trim().is_empty() || text.len() > MAX_TEXT {
            return Err(Error::Invalid("message"));
        }
        let (_, id) = parse_target(
            a.ds_target
                .as_deref()
                .ok_or(Error::Invalid("select DS Bot target"))?,
        )?;
        self.ds_post(a, secret, "send", json!({"sessionId":id,"text":text}))?;
        // Channel acknowledgement is not a correlated reply or an idempotency guarantee.
        Ok(SendOutcome::Accepted { remote_id: None })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typed_target_and_exact_history_scope() {
        let a = Account::new("fixture", Provider::DsBot, "http://127.0.0.1:3080", "").unwrap();
        assert_eq!(parse_target("room:x").unwrap(), (Kind::Room, "x"));
        assert!(parse_target("x").is_err());
        let v = json!({"botId":"other","items":[]});
        assert!(transcript(&a, Kind::Bot, "expected", &v).is_err());
        let items = json!({"botId":"expected","items":[{"kind":"bot","id":"1","text":"hello"},{"kind":"bot","id":"1","text":"duplicate"},{"kind":"tool","id":"2","text":"private tool"},{"kind":"user","text":"no stable id"}]});
        let messages = transcript(&a, Kind::Bot, "expected", &items).unwrap();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].remote_id.as_deref(), Some("ds:bot:expected:1"));
    }
    #[test]
    fn actual_channel_discovery_send_and_history() {
        use std::{
            io::{BufRead, BufReader, Read, Write},
            net::TcpListener,
            thread,
            time::Duration,
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let worker = thread::spawn(move || {
            let fixtures = [
                (
                    json!({"endpoint":"state","payload":{"locale":"en","avatars":"ref"}}),
                    json!({"ok":true,"value":{"bots":[{"id":"b","name":"Bot"},{"id":"hidden","hidden":true}],"rooms":[{"id":"r","name":"Room"}]}}),
                ),
                (
                    json!({"endpoint":"send","payload":{"sessionId":"r","text":"fixture prompt"}}),
                    json!({"ok":true,"value":null}),
                ),
                (
                    json!({"endpoint":"room-chat","payload":{"roomId":"r"}}),
                    json!({"ok":true,"value":{"roomId":"r","items":[{"kind":"bot","seq":4,"text":"fixture answer","time":12}]}}),
                ),
            ];
            for (expected, value) in fixtures {
                let (mut s, _) = listener.accept().unwrap();
                s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut reader = BufReader::new(&mut s);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                assert!(line.starts_with("POST /api/bot HTTP/"));
                let mut len = 0;
                let mut cookie = false;
                loop {
                    line.clear();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" {
                        break;
                    }
                    assert!(!line.is_empty());
                    if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        len = n.trim().parse().unwrap();
                    }
                    cookie |= line.trim_end() == "cookie: session=fixture";
                }
                assert!(cookie);
                let mut bytes = vec![0; len];
                reader.read_exact(&mut bytes).unwrap();
                assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), expected);
                let body = value.to_string();
                write!(s,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
            }
        });
        let mut a = Account::new("fixture", Provider::DsBot, &endpoint, "").unwrap();
        let adapter = Adapter::for_account(&a).unwrap();
        assert!(adapter.ds_targets(&a, None).is_err());
        let targets = adapter.ds_targets(&a, Some("session=fixture")).unwrap();
        assert_eq!(targets.len(), 2);
        a.ds_target = Some(targets[1].key().unwrap());
        assert!(matches!(
            adapter
                .ds_send(&a, Some("session=fixture"), "fixture prompt")
                .unwrap(),
            SendOutcome::Accepted { remote_id: None }
        ));
        let history = adapter.ds_history(&a, Some("session=fixture")).unwrap();
        assert_eq!(history[0].text, "fixture answer");
        worker.join().unwrap();
    }
}
