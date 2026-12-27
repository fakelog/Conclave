//! Experimental Antigravity unary JSPB profile adapted from BotArk (MIT).
//! The caller supplies their own authorized Cookie and API key explicitly.
//! No copied embedded key, login automation, browser extraction, auth-user
//! probing, fingerprint emulation, arbitrary RPC, or automatic retry.
use crate::{
    Account, Adapter, Delivery, Error, Id, MAX_TEXT, Message, Provider, Result, Role, SendOutcome,
    provider::{path, validate_endpoint},
};
use ring::digest::{SHA1_FOR_LEGACY_USE_ONLY, digest};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use zeroize::Zeroizing;
pub const API_ORIGIN: &str = "https://aicode.clients6.google.com";
const WEB_ORIGIN: &str = "https://antigravity.google.com";
const SERVICE: &str = "google.gca.aicode.v1alpha.JetskiRemoteAgentProxyService";
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExplicitAuth<'a> {
    cookie: &'a str,
    api_key: &'a str,
    auth_user: u8,
}
fn auth(raw: &str) -> Result<ExplicitAuth<'_>> {
    if raw.len() > 16384 {
        return Err(Error::Limit);
    }
    let a: ExplicitAuth =
        serde_json::from_str(raw).map_err(|_| Error::Invalid("Antigravity credential JSON"))?;
    if a.api_key.is_empty()
        || a.api_key.len() > 1024
        || !a.api_key.bytes().all(|b| (0x21..=0x7e).contains(&b))
        || a.auth_user > 99
    {
        return Err(Error::Invalid("Antigravity credentials"));
    }
    Ok(a)
}
fn signed_header(cookie: &str, now: u64) -> Result<Zeroizing<String>> {
    let pairs: BTreeMap<_, _> = cookie
        .split(';')
        .filter_map(|p| p.trim().split_once('='))
        .collect();
    let primary = pairs
        .get("SAPISID")
        .or_else(|| pairs.get("__Secure-3PAPISID"));
    let mut parts = Vec::new();
    for (scheme, value) in [
        ("SAPISIDHASH", primary),
        ("SAPISID1PHASH", pairs.get("__Secure-1PAPISID")),
        ("SAPISID3PHASH", pairs.get("__Secure-3PAPISID")),
    ] {
        if let Some(value) = value {
            // SHA-1 is required by this pre-existing authentication protocol,
            // not used for password storage or artifact integrity.
            let preimage = Zeroizing::new(format!("{now} {value} {WEB_ORIGIN}"));
            let digest = digest(&SHA1_FOR_LEGACY_USE_ONLY, preimage.as_bytes());
            let hex = digest
                .as_ref()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>();
            parts.push(format!("{scheme} {now}_{hex}"));
        }
    }
    if parts.is_empty() {
        return Err(Error::MissingCredential);
    }
    Ok(Zeroizing::new(parts.join(" ")))
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Conversation {
    pub id: String,
    pub title: String,
    pub status: u64,
}
fn f(v: &Value, index: usize) -> &Value {
    v.as_array()
        .and_then(|a| a.get(index - 1))
        .unwrap_or(&Value::Null)
}
fn safe_id(id: &str) -> Result<&str> {
    if id.is_empty() || id.len() > 240 || id.chars().any(char::is_control) {
        Err(Error::Invalid("Antigravity conversation id"))
    } else {
        Ok(id)
    }
}
pub fn verify_selected(a: &Account) -> Result<()> {
    if let Some(id) = &a.antigravity_conversation {
        if a.provider != Provider::Antigravity {
            return Err(Error::Invalid("Antigravity selection"));
        }
        safe_id(id)?;
    }
    Ok(())
}
fn selected(a: &Account) -> Result<&str> {
    verify_selected(a)?;
    a.antigravity_conversation
        .as_deref()
        .ok_or(Error::Invalid("select Antigravity conversation"))
}
fn check_error(v: &Value) -> Result<()> {
    if v.as_array().is_none() {
        return Err(Error::Protocol);
    }
    if f(v, 1).as_u64().is_some_and(|n| (1..=16).contains(&n))
        && (v.as_array().is_some_and(|a| a.len() == 1) || f(v, 2).is_string())
    {
        return Err(Error::Protocol);
    }
    Ok(())
}
fn list(v: &Value) -> Result<Vec<Conversation>> {
    check_error(v)?;
    let rows = f(v, 1).as_array().ok_or(Error::Protocol)?;
    if rows.len() > 200 {
        return Err(Error::Limit);
    }
    let mut seen = BTreeSet::new();
    let mut out = vec![];
    for row in rows {
        let Some(id) = f(row, 4).as_str() else {
            continue;
        };
        safe_id(id)?;
        if !seen.insert(id) {
            return Err(Error::Protocol);
        }
        let title = f(row, 1)
            .as_str()
            .unwrap_or("Untitled")
            .chars()
            .filter(|c| !c.is_control())
            .take(150)
            .collect();
        out.push(Conversation {
            id: id.into(),
            title,
            status: f(row, 5).as_u64().unwrap_or(0),
        });
    }
    Ok(out)
}
fn send_body(a: &Account, text: &str, request: Id) -> Result<Value> {
    if text.trim().is_empty() || text.len() > MAX_TEXT {
        return Err(Error::Invalid("message"));
    }
    let mut body = vec![Value::Null; 13];
    body[0] = json!(selected(a)?);
    body[1] = json!(text);
    body[4] = json!(1);
    body[12] = json!(request.to_string());
    Ok(Value::Array(body))
}
fn transcript(a: &Account, v: &Value) -> Result<Vec<Message>> {
    check_error(v)?;
    let id = selected(a)?;
    let update = f(v, 2);
    let response_id = f(update, 1)
        .as_str()
        .or_else(|| f(v, 1).as_str())
        .ok_or(Error::Protocol)?;
    if response_id != id || f(v, 1).as_str().is_some_and(|other| other != id) {
        return Err(Error::Protocol);
    }
    let trajectory = f(update, 7);
    let steps = f(trajectory, 1);
    let indices = f(steps, 1).as_array().ok_or(Error::Protocol)?;
    let rows = f(steps, 2).as_array().ok_or(Error::Protocol)?;
    if indices.len() != rows.len() || rows.len() > 2000 {
        return Err(Error::Limit);
    }
    let mut by_index = BTreeMap::new();
    for (index, row) in indices.iter().zip(rows) {
        let index = index
            .as_u64()
            .filter(|i| *i <= 1_000_000)
            .ok_or(Error::Protocol)?;
        if by_index.insert(index, row).is_some() {
            return Err(Error::Protocol);
        }
    }
    let trajectory_id = f(update, 2).as_str().unwrap_or("main");
    safe_id(trajectory_id)?;
    let mut seen = BTreeSet::new();
    let mut out = vec![];
    for (index, row) in by_index {
        let input = f(row, 19);
        let planner = f(row, 20);
        let notify = f(row, 94);
        // Keep only explicit user-visible text. Do not expose planner thinking,
        // tool calls, internal states, or arbitrary nested payloads.
        let (role, text, remote) =
            if let Some(text) = f(input, 2).as_str().or_else(|| f(input, 1).as_str()) {
                (Role::User, text, f(input, 19).as_str())
            } else if let Some(text) = f(planner, 8).as_str().or_else(|| f(planner, 1).as_str()) {
                (
                    Role::Assistant,
                    text,
                    f(planner, 6).as_str().or_else(|| f(planner, 15).as_str()),
                )
            } else if let Some(text) = f(notify, 2).as_str() {
                (Role::Assistant, text, None)
            } else {
                continue;
            };
        if text.trim().is_empty() {
            continue;
        }
        if text.len() > MAX_TEXT {
            return Err(Error::Limit);
        }
        let key = if let Some(remote) = remote.filter(|r| !r.is_empty()) {
            format!("agy:{id}:{}", safe_id(remote)?)
        } else {
            format!("agy:{id}:{trajectory_id}:{index}")
        };
        if key.len() > 512 {
            return Err(Error::Limit);
        }
        if !seen.insert(key.clone()) {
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
        m.remote_id = Some(key);
        out.push(m);
    }
    Ok(out)
}
impl Adapter {
    fn agy_rpc(
        &self,
        a: &Account,
        secret: Option<&str>,
        method: &'static str,
        body: Value,
    ) -> Result<Value> {
        if a.provider != Provider::Antigravity {
            return Err(Error::Unsupported);
        }
        self.check_route(a)?;
        let auth = auth(secret.ok_or(Error::MissingCredential)?)?;
        let cookie = Zeroizing::new(crate::hark::cookie(auth.cookie)?);
        let authorization = signed_header(&cookie, crate::now_ms() / 1000)?;
        let uri = path(
            &validate_endpoint(a.provider, &a.base_url)?,
            &["$rpc", SERVICE, method],
        )?;
        let response = Self::checked(
            self.client
                .post(uri)
                .header("Content-Type", "application/json+protobuf")
                .header("Accept", "application/json")
                .header("X-Goog-Api-Key", auth.api_key)
                .header("X-Goog-AuthUser", auth.auth_user.to_string())
                .header("Authorization", authorization.as_str())
                .header(reqwest::header::COOKIE, cookie.as_str())
                .header("Origin", WEB_ORIGIN)
                .header("Referer", format!("{WEB_ORIGIN}/"))
                .body(serde_json::to_vec(&body).map_err(|_| Error::Protocol)?)
                .send(),
        )?;
        if let Some(status) = response.headers().get("grpc-status") {
            if status.to_str().ok() != Some("0") {
                return Err(Error::Protocol);
            }
        }
        let value = Self::json(response)?;
        check_error(&value)?;
        Ok(value)
    }
    pub fn agy_conversations(
        &self,
        a: &Account,
        secret: Option<&str>,
    ) -> Result<Vec<Conversation>> {
        list(&self.agy_rpc(a, secret, "ListConversations", json!([null, 50]))?)
    }
    pub fn agy_history(&self, a: &Account, secret: Option<&str>) -> Result<Vec<Message>> {
        let id = selected(a)?;
        transcript(
            a,
            &self.agy_rpc(
                a,
                secret,
                "GetConversation",
                json!([id, null, null, null, 2]),
            )?,
        )
    }
    pub fn agy_send(
        &self,
        a: &Account,
        secret: Option<&str>,
        text: &str,
        request: Id,
    ) -> Result<SendOutcome> {
        let body = send_body(a, text, request)?;
        let response = self.agy_rpc(a, secret, "SendUserCascadeMessage", body)?;
        if f(&response, 1)
            .as_str()
            .is_some_and(|returned| !returned.is_empty() && returned != selected(a).unwrap_or(""))
        {
            return Err(Error::Protocol);
        }
        Ok(SendOutcome::Accepted {
            remote_id: Some(format!("agy:{}:{}", selected(a)?, request)),
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn a() -> Account {
        Account::new("fixture", Provider::Antigravity, API_ORIGIN, "").unwrap()
    }
    #[test]
    fn auth_requires_explicit_key_and_cookie() {
        assert!(auth(r#"{"cookie":"SAPISID=fixture","auth_user":0}"#).is_err());
        assert!(
            auth(r#"{"cookie":"SAPISID=fixture","api_key":"fake key","auth_user":0}"#).is_err()
        );
        assert!(signed_header("other=fixture", 1).is_err());
        let cookie = "SAPISID=fixture";
        let got = signed_header(cookie, 123).unwrap();
        assert_eq!(
            got.as_str(),
            "SAPISIDHASH 123_5e1a90cd0ce79a5bfe0e44571457d46335a2672c"
        );
    }
    #[test]
    fn exact_request_and_scoped_visible_history() {
        let mut a = a();
        assert!(send_body(&a, "hello", Id::new_v4()).is_err());
        a.antigravity_conversation = Some("conv".into());
        let request = Id::new_v4();
        let body = send_body(&a, "hello", request).unwrap();
        assert_eq!(f(&body, 1), "conv");
        assert_eq!(f(&body, 2), "hello");
        assert_eq!(f(&body, 5), 1);
        assert_eq!(f(&body, 13).as_str(), Some(request.to_string().as_str()));
        assert!(list(&json!([7, "denied"])).is_err());
        assert_eq!(
            list(&json!([[["Title", 1, null, "conv", 2]]])).unwrap()[0].id,
            "conv"
        );
        let mut step = vec![Value::Null; 20];
        step[18] = json!([null, "visible"]);
        let mut upd = vec![Value::Null; 7];
        upd[0] = json!("conv");
        upd[1] = json!("traj");
        upd[6] = json!([[[0], [step], 1]]);
        let raw = json!(["conv", upd]);
        assert_eq!(transcript(&a, &raw).unwrap()[0].text, "visible");
        a.antigravity_conversation = Some("other".into());
        assert!(transcript(&a, &raw).is_err());
        assert!(
            Account::new(
                "evil",
                Provider::Antigravity,
                "https://aicode.clients6.google.com.evil.test",
                ""
            )
            .is_err()
        );
    }
}
