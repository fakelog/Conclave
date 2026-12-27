//! Experimental Gemini Web explicit-session profile (BotArk Gemini Web MIT).
//! Requires caller-provided authorized Cookie and bootstrap values. No hidden
//! browser scraping/login, auth-user fallback, or refresh on 401/403.
use crate::{
    Account, Adapter, Delivery, Error, Id, MAX_TEXT, Message, Provider, Result, Role, SendOutcome,
    provider::{path, validate_endpoint},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeSet, io::Read};
use zeroize::Zeroizing;
pub const ORIGIN: &str = "https://gemini.google.com";
const LIST: &str = "MaZiqc";
const HISTORY: &str = "hNvQHb";
const BODY_LIMIT: usize = 8 * 1024 * 1024;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Auth<'a> {
    cookie: &'a str,
    at: &'a str,
    build_label: &'a str,
    session_id: &'a str,
    auth_user: u8,
}
fn auth(raw: &str) -> Result<Auth<'_>> {
    if raw.len() > 16384 {
        return Err(Error::Limit);
    }
    let a: Auth =
        serde_json::from_str(raw).map_err(|_| Error::Invalid("Gemini Web credential JSON"))?;
    if a.auth_user > 99
        || [a.at, a.build_label, a.session_id]
            .iter()
            .any(|v| v.is_empty() || v.len() > 2048 || v.chars().any(char::is_control))
    {
        return Err(Error::Invalid("Gemini Web bootstrap fields"));
    }
    Ok(a)
}
fn typed(id: &str, prefix: &str) -> bool {
    id.len() > prefix.len()
        && id.len() <= 240
        && id.starts_with(prefix)
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}
pub fn validate(a: &Account) -> Result<()> {
    if let Some(id) = &a.gemini_web_conversation
        && (a.provider != Provider::GeminiWeb || !typed(id, "c_"))
    {
        return Err(Error::Invalid("Gemini Web conversation"));
    }
    Ok(())
}
fn selected(a: &Account) -> Result<&str> {
    validate(a)?;
    a.gemini_web_conversation
        .as_deref()
        .ok_or(Error::Invalid("select Gemini Web conversation"))
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Conversation {
    pub id: String,
    pub title: String,
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct Cursor {
    conversation: String,
    response: String,
    candidate: String,
}
fn list(raw: &Value) -> Result<Vec<Conversation>> {
    let rows = raw
        .get(0)
        .and_then(Value::as_array)
        .ok_or(Error::Protocol)?;
    if rows.len() > 100 {
        return Err(Error::Limit);
    }
    let mut seen = BTreeSet::new();
    let mut result = vec![];
    for row in rows {
        let raw_id = row.get(0).and_then(Value::as_str).ok_or(Error::Protocol)?;
        let id = if typed(raw_id, "c_") {
            raw_id.to_owned()
        } else if raw_id.len() >= 16
            && raw_id.len() <= 238
            && raw_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            && !raw_id.starts_with("r_")
            && !raw_id.starts_with("rc_")
        {
            format!("c_{raw_id}")
        } else {
            return Err(Error::Protocol);
        };
        if !seen.insert(id.clone()) {
            return Err(Error::Protocol);
        }
        let title = row
            .get(1)
            .and_then(Value::as_str)
            .unwrap_or("Untitled")
            .chars()
            .filter(|c| !c.is_control())
            .take(150)
            .collect();
        result.push(Conversation { id, title });
    }
    Ok(result)
}
fn timestamp(v: &Value) -> Option<u64> {
    v.get(0)?
        .as_u64()?
        .checked_mul(1000)?
        .checked_add(v.get(1).and_then(Value::as_u64).unwrap_or(0) / 1_000_000)
}
fn history(a: &Account, raw: &Value) -> Result<(Vec<Message>, Option<Cursor>)> {
    let cid = selected(a)?;
    let rows = raw
        .get(0)
        .and_then(Value::as_array)
        .ok_or(Error::Protocol)?;
    if rows.len() > 200 {
        return Err(Error::Limit);
    }
    let mut cursor = None;
    let mut turns = vec![];
    let mut seen = BTreeSet::new();
    for row in rows {
        // Pinned ListConversationTurns shape; reject unfamiliar/inconsistent
        // scopes rather than recursively guessing which text is user content.
        let meta = row
            .get(0)
            .and_then(Value::as_array)
            .ok_or(Error::Protocol)?;
        if meta.first().and_then(Value::as_str) != Some(cid) {
            return Err(Error::Protocol);
        }
        let response = meta
            .get(1)
            .and_then(Value::as_str)
            .filter(|s| typed(s, "r_") && !s.starts_with("rc_"))
            .ok_or(Error::Protocol)?;
        let candidate = row.get(3).and_then(|v| v.get(0)).and_then(|v| v.get(0));
        let user = row
            .get(2)
            .and_then(|v| v.get(0))
            .and_then(|v| v.get(0))
            .and_then(Value::as_str);
        let mut turn = vec![];
        if let Some(text) = user.filter(|t| !t.trim().is_empty()) {
            if text.len() > MAX_TEXT {
                return Err(Error::Limit);
            }
            let mut m = Message::new(Role::User, text.into(), None, Delivery::Accepted)?;
            m.remote_id = Some(format!("gemweb:{cid}:{response}"));
            if let Some(t) = row.get(1).and_then(timestamp) {
                m.created_at_ms = t;
            }
            if seen.insert(m.remote_id.clone().unwrap_or_default()) {
                turn.push(m);
            }
        }
        if let Some(c) = candidate {
            let cand = c
                .get(0)
                .and_then(Value::as_str)
                .filter(|s| typed(s, "rc_"))
                .ok_or(Error::Protocol)?;
            if cursor.is_none() {
                cursor = Some(Cursor {
                    conversation: cid.into(),
                    response: response.into(),
                    candidate: cand.into(),
                });
            }
            if let Some(text) = c
                .get(1)
                .and_then(|v| v.get(0))
                .and_then(Value::as_str)
                .filter(|t| !t.trim().is_empty())
            {
                if text.len() > MAX_TEXT {
                    return Err(Error::Limit);
                }
                let mut m =
                    Message::new(Role::Assistant, text.into(), Some(a.id), Delivery::Accepted)?;
                m.remote_id = Some(format!("gemweb:{cid}:{cand}"));
                if let Some(t) = c.get(3).and_then(timestamp) {
                    m.created_at_ms = t;
                }
                if seen.insert(m.remote_id.clone().unwrap_or_default()) {
                    turn.push(m);
                }
            }
        }
        turns.push(turn);
    }
    // RPC turns are newest first.
    Ok((turns.into_iter().rev().flatten().collect(), cursor))
}
fn utf16_len_prefix(s: &str, n: usize) -> Option<usize> {
    let mut count = 0;
    for (i, c) in s.char_indices() {
        if count == n {
            return Some(i);
        }
        count += c.len_utf16();
        if count > n {
            return None;
        }
    }
    (count == n).then_some(s.len())
}
/// Exact bounded UTF-16 or UTF-8 length framing. Distinct valid lengths
/// would be ambiguous and are rejected. Only the expected RPC is accepted.
fn frames(raw: &str, expected: &[&str]) -> Result<Vec<Value>> {
    if raw.len() > BODY_LIMIT {
        return Err(Error::Limit);
    }
    let mut rest = raw
        .trim_start()
        .strip_prefix(")]}'")
        .ok_or(Error::Protocol)?;
    let mut out = vec![];
    let mut count = 0;
    while !rest.trim().is_empty() {
        rest = rest.trim_start();
        let (header, after) = rest.split_once('\n').ok_or(Error::Protocol)?;
        let header = header.trim();
        if header.is_empty() || header.len() > 9 || !header.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Error::Protocol);
        }
        let n: usize = header.parse().map_err(|_| Error::Protocol)?;
        if n == 0 || n > BODY_LIMIT {
            return Err(Error::Limit);
        }
        let mut lengths = BTreeSet::new();
        if let Some(len) = utf16_len_prefix(after, n) {
            lengths.insert(len);
        }
        if after.is_char_boundary(n) {
            lengths.insert(n);
        }
        let mut parsed = None;
        for len in lengths {
            if let Some(frame) = after.get(..len)
                && let Ok(value) = serde_json::from_str::<Value>(frame)
            {
                if parsed.is_some() {
                    return Err(Error::Protocol);
                }
                parsed = Some((len, value));
            }
        }
        let (len, value) = parsed.ok_or(Error::Protocol)?;
        rest = &after[len..];
        count += 1;
        if count > 500 {
            return Err(Error::Limit);
        }
        let rows = value.as_array().ok_or(Error::Protocol)?;
        for row in rows {
            match row.get(0).and_then(Value::as_str) {
                Some("e") => return Err(Error::Protocol),
                Some("wrb.fr") => {
                    if row.get(2).is_some_and(Value::is_null)
                        && row.get(5).and_then(Value::as_u64).is_some()
                    {
                        return Err(Error::Protocol);
                    }
                    let Some(inner) = row.get(2).and_then(Value::as_str) else {
                        continue;
                    };
                    let rpc = row.get(1).and_then(Value::as_str).ok_or(Error::Protocol)?;
                    if !expected.contains(&rpc) {
                        return Err(Error::Protocol);
                    }
                    out.push(serde_json::from_str(inner).map_err(|_| Error::Protocol)?);
                }
                Some("di" | "af.httprm") => {}
                _ => return Err(Error::Protocol),
            }
        }
    }
    if out.is_empty() {
        return Err(Error::Protocol);
    }
    Ok(out)
}
fn uri(a: &Account, auth: &Auth<'_>, rpc: Option<&str>, request: u64) -> Result<url::Url> {
    let base = validate_endpoint(a.provider, &a.base_url)?;
    let user = auth.auth_user.to_string();
    let mut parts = vec![];
    if auth.auth_user != 0 {
        parts.extend(["u", user.as_str()]);
    }
    parts.extend(["_", "BardChatUi", "data"]);
    if rpc.is_some() {
        parts.push("batchexecute");
    } else {
        parts.extend(["assistant.lamda.BardFrontendService", "StreamGenerate"]);
    }
    let mut u = path(&base, &parts)?;
    {
        let mut q = u.query_pairs_mut();
        if let Some(rpc) = rpc {
            q.append_pair("rpcids", rpc);
            let source = if auth.auth_user == 0 {
                "/app".to_owned()
            } else {
                format!("/u/{user}/app")
            };
            q.append_pair("source-path", &source);
        }
        q.append_pair("f.sid", auth.session_id)
            .append_pair("bl", auth.build_label)
            .append_pair("hl", "en")
            .append_pair("_reqid", &request.max(100000).to_string())
            .append_pair("rt", "c");
        if auth.auth_user != 0 {
            q.append_pair("authuser", &user);
        }
    }
    Ok(u)
}
fn form(value: Value, at: &str) -> Result<Zeroizing<String>> {
    let encoded = serde_json::to_string(&value).map_err(|_| Error::Protocol)?;
    let mut serializer = url::form_urlencoded::Serializer::new(String::new());
    serializer
        .append_pair("f.req", &encoded)
        .append_pair("at", at);
    Ok(Zeroizing::new(serializer.finish() + "&"))
}
fn generation(text: &str, cursor: &Cursor, request: Id) -> Result<Value> {
    if text.trim().is_empty() || text.len() > MAX_TEXT {
        return Err(Error::Invalid("message"));
    }
    let mut inner = vec![Value::Null; 69];
    inner[0] = json!([text, 0, null, null, null, null, 0]);
    inner[1] = json!(["en"]);
    inner[2] = json!([
        cursor.conversation,
        cursor.response,
        cursor.candidate,
        null,
        null,
        null,
        null,
        null,
        null,
        ""
    ]);
    for (index, value) in [
        (6, json!([1])),
        (7, json!(1)),
        (10, json!(1)),
        (11, json!(0)),
        (17, json!([[0]])),
        (18, json!(0)),
        (27, json!(1)),
        (30, json!([4])),
        (41, json!([1])),
        (53, json!(0)),
        (59, json!(request.to_string().to_uppercase())),
        (61, json!([])),
        (68, json!(1)),
    ] {
        inner[index] = value;
    }
    Ok(json!([
        null,
        serde_json::to_string(&inner).map_err(|_| Error::Protocol)?
    ]))
}
fn accepted_cursor(payloads: &[Value], prior: &Cursor) -> Result<Cursor> {
    // Accept only visible, typed StreamGenerate candidate metadata with the
    // exact conversation and a fresh response ID. We do not infer a completed
    // reply from a partial stream.
    let mut stack: Vec<_> = payloads.iter().map(|v| (v, 0usize)).collect();
    let mut visits = 0;
    let mut found = None;
    while let Some((node, depth)) = stack.pop() {
        visits += 1;
        if depth > 10 || visits > 20000 {
            return Err(Error::Limit);
        }
        let Some(rows) = node.as_array() else {
            continue;
        };
        if let Some(meta) = rows.first().and_then(Value::as_array)
            && let Some(cid) = meta
                .first()
                .and_then(Value::as_str)
                .filter(|s| typed(s, "c_"))
            && let Some(rid) = meta
                .get(1)
                .and_then(Value::as_str)
                .filter(|s| typed(s, "r_") && !s.starts_with("rc_"))
            && let Some(cand) = meta
                .get(2)
                .and_then(Value::as_str)
                .filter(|s| typed(s, "rc_"))
        {
            if cid != prior.conversation {
                return Err(Error::Protocol);
            }
            if rid != prior.response {
                if found.as_ref().is_some_and(|c: &Cursor| c.response != rid) {
                    return Err(Error::Protocol);
                }
                if found.is_none() {
                    found = Some(Cursor {
                        conversation: cid.into(),
                        response: rid.into(),
                        candidate: cand.into(),
                    });
                }
            }
        }
        stack.extend(rows.iter().rev().map(|v| (v, depth + 1)));
    }
    found.ok_or(Error::Protocol)
}
impl Adapter {
    fn gemweb_post(
        &self,
        a: &Account,
        secret: Option<&str>,
        rpc: Option<&str>,
        data: Value,
        request: Id,
    ) -> Result<Vec<Value>> {
        if a.provider != Provider::GeminiWeb {
            return Err(Error::Unsupported);
        }
        self.check_route(a)?;
        let auth = auth(secret.ok_or(Error::MissingCredential)?)?;
        let cookie = Zeroizing::new(crate::hark::cookie(auth.cookie)?);
        let u = uri(a, &auth, rpc, crate::now_ms() % 1_000_000 + 100000)?;
        let value = if let Some(rpc) = rpc {
            json!([[[
                rpc,
                serde_json::to_string(&data).map_err(|_| Error::Protocol)?,
                null,
                "generic"
            ]]])
        } else {
            data
        };
        let body = form(value, auth.at)?;
        let mut req=self.client.post(u).header("Content-Type","application/x-www-form-urlencoded;charset=UTF-8")
            .header("Accept","text/plain, */*").header("X-Same-Domain","1").header("Origin",ORIGIN)
            .header("Referer",format!("{ORIGIN}/")).header(reqwest::header::COOKIE,cookie.as_str())
            .header("x-goog-ext-525001261-jspb","[1,null,null,null,null,null,null,null,[4,5,6,8],null,null,null,null,null,null,null]")
            .header("x-goog-ext-73010989-jspb","[0]").body(body.to_string());
        if rpc.is_none() {
            req = req.header(
                "x-goog-ext-525005358-jspb",
                json!([request.to_string().to_uppercase(), 1]).to_string(),
            );
        }
        let res = Self::checked(req.send())?;
        let mut bytes = vec![];
        res.take(BODY_LIMIT as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| Error::Transport)?;
        if bytes.len() > BODY_LIMIT {
            return Err(Error::Limit);
        }
        let wire = std::str::from_utf8(&bytes).map_err(|_| Error::Protocol)?;
        match rpc {
            Some(id) => frames(wire, &[id]),
            None => frames(wire, &[HISTORY, "StreamGenerate"]),
        }
    }
    pub fn gemweb_conversations(
        &self,
        a: &Account,
        secret: Option<&str>,
    ) -> Result<Vec<Conversation>> {
        let values =
            self.gemweb_post(a, secret, Some(LIST), json!([50, null, null]), Id::new_v4())?;
        if values.len() != 1 {
            return Err(Error::Protocol);
        }
        list(&values[0])
    }
    fn gemweb_history_cursor(
        &self,
        a: &Account,
        secret: Option<&str>,
    ) -> Result<(Vec<Message>, Option<Cursor>)> {
        let cid = selected(a)?;
        let values = self.gemweb_post(
            a,
            secret,
            Some(HISTORY),
            json!([cid, 100, null, 1, [1], [4], null, 1]),
            Id::new_v4(),
        )?;
        if values.len() != 1 {
            return Err(Error::Protocol);
        }
        history(a, &values[0])
    }
    pub fn gemweb_history(&self, a: &Account, secret: Option<&str>) -> Result<Vec<Message>> {
        Ok(self.gemweb_history_cursor(a, secret)?.0)
    }
    pub fn gemweb_send(
        &self,
        a: &Account,
        secret: Option<&str>,
        text: &str,
        request: Id,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<SendOutcome> {
        if cancel.load(std::sync::atomic::Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let (_, cursor) = self.gemweb_history_cursor(a, secret)?;
        let prior = cursor.ok_or(Error::Invalid(
            "Gemini Web requires a prior visible turn cursor",
        ))?;
        if cancel.load(std::sync::atomic::Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let payload = generation(text, &prior, request)?;
        let received = self.gemweb_post(a, secret, None, payload, request)?;
        let cur = accepted_cursor(&received, &prior)?;
        Ok(SendOutcome::Accepted {
            remote_id: Some(format!("gemweb:{}:{}", cur.conversation, cur.response)),
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn frame(rpc: &str, v: Value) -> String {
        let frame = json!([["wrb.fr", rpc, v.to_string(), null]]).to_string();
        format!(")]}}'\n{}\n{}\n", frame.encode_utf16().count(), frame)
    }
    #[test]
    fn framing_unicode_scope_and_truncation() {
        let v = json!([[["c_one", "Привет 🐱"]]]);
        let raw = frame(LIST, v.clone());
        assert_eq!(frames(&raw, &[LIST]).unwrap(), vec![v]);
        assert!(frames(&raw, &[HISTORY]).is_err());
        assert!(frames(&raw[..raw.len() - 4], &[LIST]).is_err());
        assert!(frames(")]}'\n100000000\n[]", &[LIST]).is_err());
    }
    #[test]
    fn history_cursor_and_generation_are_exact() {
        let mut a = Account::new("fixture", Provider::GeminiWeb, ORIGIN, "").unwrap();
        a.gemini_web_conversation = Some("c_one".into());
        let raw = json!([[[
            ["c_one", "r_2"],
            [1700000100, 0],
            [["question"]],
            [[["rc_2", ["answer"]]]]
        ]]]);
        let (messages, cursor) = history(&a, &raw).unwrap();
        assert_eq!(messages.len(), 2);
        let cursor = cursor.unwrap();
        let request = Id::new_v4();
        let generated = generation("followup", &cursor, request).unwrap();
        let inner: Value = serde_json::from_str(generated[1].as_str().unwrap()).unwrap();
        assert_eq!(inner[2][0], "c_one");
        assert_eq!(inner[2][1], "r_2");
        assert_eq!(inner[2][2], "rc_2");
        assert!(
            accepted_cursor(&[json!([["c_other", "r_3", "rc_3"], ["reply"]])], &cursor).is_err()
        );
        assert_eq!(
            accepted_cursor(&[json!([["c_one", "r_3", "rc_3"], ["reply"]])], &cursor)
                .unwrap()
                .response,
            "r_3"
        );
        assert!(
            Account::new(
                "evil",
                Provider::GeminiWeb,
                "https://gemini.google.com.evil.test",
                ""
            )
            .is_err()
        );
    }
}
