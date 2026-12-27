//! Local Orca CLI integration (BotArk orcaClient.ts, MIT).
//! The user explicitly selects an absolute executable path. No shell, PATH
//! lookup, remote environment, credential extraction or automatic default chat.
use crate::{Account, Adapter, Error, Provider, Result, Role, SendOutcome};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::BTreeSet,
    io::Read,
    path::Path,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
const OUTPUT: u64 = 2 * 1024 * 1024;
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Chat {
    pub bot: String,
    pub session: String,
    pub title: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Entry {
    pub role: Role,
    pub text: String,
}
fn safe_arg(raw: &str, limit: usize) -> Result<&str> {
    if raw.trim().is_empty()
        || raw.len() > limit
        || raw.trim_start().starts_with('-')
        || raw.contains('\0')
    {
        Err(Error::Invalid("Orca argument"))
    } else {
        Ok(raw)
    }
}
fn safe_identity(raw: &str) -> Result<&str> {
    let raw = safe_arg(raw, 240)?;
    if raw.chars().any(char::is_control) {
        return Err(Error::Invalid("Orca identity"));
    }
    Ok(raw)
}
pub fn validate(a: &Account) -> Result<()> {
    if a.provider != Provider::Orca {
        if a.orca_bot.is_some() || a.orca_session.is_some() {
            return Err(Error::Invalid("Orca selection on another provider"));
        }
        return Ok(());
    }
    if !Path::new(&a.base_url).is_absolute()
        || a.base_url.len() > 4096
        || a.base_url.chars().any(char::is_control)
        || a.proxy.is_some()
    {
        return Err(Error::Invalid(
            "Orca requires an absolute local executable and no account proxy",
        ));
    }
    match (&a.orca_bot, &a.orca_session) {
        (None, None) => Ok(()),
        (Some(bot), Some(session)) => {
            safe_identity(bot)?;
            safe_identity(session)?;
            Ok(())
        }
        _ => Err(Error::Invalid("Orca bot/session selection")),
    }
}
fn selected(a: &Account) -> Result<String> {
    validate(a)?;
    Ok(format!(
        "orca_session_id:{}",
        a.orca_session
            .as_deref()
            .ok_or(Error::Invalid("select Orca session"))?
    ))
}
fn envelope(v: Value) -> Result<Value> {
    if v.get("ok").and_then(Value::as_bool) != Some(true) {
        return Err(Error::Protocol);
    }
    v.get("result").cloned().ok_or(Error::Protocol)
}
fn run(a: &Account, args: &[&str], cancel: &AtomicBool, timeout: Duration) -> Result<Value> {
    if a.provider != Provider::Orca {
        return Err(Error::Unsupported);
    }
    validate(a)?;
    if cancel.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    let binary = Path::new(&a.base_url)
        .canonicalize()
        .map_err(|_| Error::Local)?;
    if !binary.is_file() {
        return Err(Error::Local);
    }
    // Windows Command may invoke a shell for .bat/.cmd. Only a concrete .exe
    // is accepted on Windows; Unix executes the explicitly selected file.
    #[cfg(windows)]
    if !binary
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    {
        return Err(Error::Invalid("Orca executable must be .exe"));
    }
    let mut child = Command::new(binary)
        .args(args)
        .arg("--json")
        .env_remove("CONCLAVE_API_KEY")
        .env_remove("CONCLAVE_DATA_PATH")
        .env_remove("DOTPOOL_API_KEY")
        .env_remove("DOTPOOL_DATA_PATH")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| Error::Local)?;
    let stdout = child.stdout.take().ok_or(Error::Local)?;
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut bytes = vec![];
        let result = stdout
            .take(OUTPUT + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| Error::Transport)
            .and({
                if bytes.len() as u64 > OUTPUT {
                    Err(Error::Limit)
                } else {
                    Ok(bytes)
                }
            });
        let _ = tx.send(result);
    });
    let start = Instant::now();
    let mut output = None;
    loop {
        if output.is_none() {
            match rx.try_recv() {
                Ok(Ok(bytes)) => output = Some(bytes),
                Ok(Err(e)) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(e);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(Error::Transport);
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(status) = child.try_wait().map_err(|_| Error::Transport)? {
            if !status.success() {
                return Err(Error::Transport);
            }
            if let Some(bytes) = output.take() {
                return envelope(serde_json::from_slice(&bytes).map_err(|_| Error::Protocol)?);
            }
        }
        if cancel.load(Ordering::Acquire) || start.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(if cancel.load(Ordering::Acquire) {
                Error::Cancelled
            } else {
                Error::Transport
            });
        }
        thread::sleep(Duration::from_millis(10));
    }
}
fn bots(v: &Value) -> Result<Vec<String>> {
    let rows = v
        .get("bots")
        .and_then(Value::as_array)
        .ok_or(Error::Protocol)?;
    if rows.len() > 200 {
        return Err(Error::Limit);
    }
    let mut seen = BTreeSet::new();
    let mut out = vec![];
    for row in rows {
        let name = row
            .get("name")
            .and_then(Value::as_str)
            .ok_or(Error::Protocol)?;
        safe_identity(name)?;
        if !seen.insert(name) {
            return Err(Error::Protocol);
        }
        out.push(name.into());
    }
    Ok(out)
}
fn chats(bot: &str, v: &Value) -> Result<Vec<Chat>> {
    safe_identity(bot)?;
    let rows = v
        .get("chats")
        .and_then(Value::as_array)
        .ok_or(Error::Protocol)?;
    if rows.len() > 200 {
        return Err(Error::Limit);
    }
    let mut seen = BTreeSet::new();
    let mut out = vec![];
    for row in rows {
        if row.get("closed").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let raw = row
            .get("sessionId")
            .or_else(|| row.get("orca_session_id"))
            .or_else(|| row.get("id"))
            .and_then(Value::as_str)
            .ok_or(Error::Protocol)?;
        let session = raw.strip_prefix("orca_session_id:").unwrap_or(raw);
        safe_identity(session)?;
        if !seen.insert(session) {
            return Err(Error::Protocol);
        }
        let title = row
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or(session)
            .chars()
            .filter(|c| !c.is_control())
            .take(150)
            .collect();
        out.push(Chat {
            bot: bot.into(),
            session: session.into(),
            title,
        });
    }
    Ok(out)
}
fn transcript(v: &Value) -> Result<Vec<Entry>> {
    let rows = v
        .get("entries")
        .and_then(Value::as_array)
        .ok_or(Error::Protocol)?;
    if rows.len() > 100 {
        return Err(Error::Limit);
    }
    let mut out = vec![];
    for row in rows {
        if row.get("kind").and_then(Value::as_str) != Some("message") {
            continue;
        }
        let role = match row.get("role").and_then(Value::as_str) {
            Some("user") => Role::User,
            Some("assistant" | "agent" | "bot" | "model") => Role::Assistant,
            _ => continue,
        };
        let Some(text) = row
            .get("text")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        else {
            continue;
        };
        if text.len() > crate::MAX_TEXT {
            return Err(Error::Limit);
        }
        out.push(Entry {
            role,
            text: text.into(),
        });
    }
    // No stable remote IDs: return read-only snapshot, not deduplicated ledger.
    Ok(out)
}
impl Adapter {
    pub fn orca_bots(&self, a: &Account, cancel: &AtomicBool) -> Result<Vec<String>> {
        self.check_route(a)?;
        bots(&run(a, &["bot", "list"], cancel, Duration::from_secs(30))?)
    }
    pub fn orca_chats(&self, a: &Account, bot: &str, cancel: &AtomicBool) -> Result<Vec<Chat>> {
        self.check_route(a)?;
        chats(
            bot,
            &run(
                a,
                &["bot", "chats", "--bot", safe_identity(bot)?],
                cancel,
                Duration::from_secs(30),
            )?,
        )
    }
    pub fn orca_read(&self, a: &Account, cancel: &AtomicBool) -> Result<Vec<Entry>> {
        self.check_route(a)?;
        let target = selected(a)?;
        transcript(&run(
            a,
            &["agent", "read", &target, "--limit", "100"],
            cancel,
            Duration::from_secs(30),
        )?)
    }
    pub fn orca_send(&self, a: &Account, text: &str, cancel: &AtomicBool) -> Result<SendOutcome> {
        self.check_route(a)?;
        let target = selected(a)?;
        let result = run(
            a,
            &["agent", "send", &target, safe_arg(text, 8000)?],
            cancel,
            Duration::from_secs(30),
        )?;
        let receipt = result
            .get("receipt")
            .and_then(|v| v.get("requestId"))
            .or_else(|| result.get("requestId"))
            .and_then(Value::as_str)
            .ok_or(Error::Protocol)?;
        safe_identity(receipt)?;
        Ok(SendOutcome::Accepted {
            remote_id: Some(format!("orca-request:{receipt}")),
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn exact_session_and_arg_scope() {
        assert!(safe_arg("--help", 20).is_err());
        assert!(safe_arg(" -e", 20).is_err());
        assert!(safe_arg("a\0b", 20).is_err());
        let a = chats(
            "Bot",
            &json!({"chats":[{"id":"s","title":"Open"},{"id":"closed","closed":true}]}),
        )
        .unwrap();
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].session, "s");
        let entries=transcript(&json!({"entries":[{"kind":"tool","text":"private"},{"kind":"message","role":"assistant","text":"same"},{"kind":"message","role":"assistant","text":"same"}]})).unwrap();
        assert_eq!(entries.len(), 2);
        assert!(envelope(json!({"ok":false,"result":{}})).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn actual_local_executable_with_literal_arguments() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let binary = d.path().join("orca fixture");
        std::fs::write(&binary,r#"#!/bin/sh
case "$1 $2" in
'bot list') printf '%s' '{"ok":true,"result":{"bots":[{"name":"Fixture"}]}}';;
'bot chats') [ "$4" = Fixture ] || exit 2; printf '%s' '{"ok":true,"result":{"chats":[{"id":"s","title":"Session"}]}}';;
'agent send') [ "$3" = orca_session_id:s ] && [ "$4" = 'literal $(false); text' ] || exit 2; printf '%s' '{"ok":true,"result":{"receipt":{"requestId":"r"}}}';;
'agent read') printf '%s' '{"ok":true,"result":{"entries":[{"kind":"message","role":"assistant","text":"fixture"}]}}';;
*) exit 3;;
esac
"#).unwrap();
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o700)).unwrap();
        let mut a = Account::new("fixture", Provider::Orca, binary.to_str().unwrap(), "").unwrap();
        let cancel = AtomicBool::new(false);
        let adapter = Adapter::for_account(&a).unwrap();
        assert_eq!(adapter.orca_bots(&a, &cancel).unwrap(), vec!["Fixture"]);
        let chats = adapter.orca_chats(&a, "Fixture", &cancel).unwrap();
        a.orca_bot = Some(chats[0].bot.clone());
        a.orca_session = Some(chats[0].session.clone());
        assert!(matches!(
            adapter
                .orca_send(&a, "literal $(false); text", &cancel)
                .unwrap(),
            SendOutcome::Accepted { .. }
        ));
        assert_eq!(adapter.orca_read(&a, &cancel).unwrap()[0].text, "fixture");
    }
}
