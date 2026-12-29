//! Whitelisted local native thread Markdown export, adapted from BotArk MIT
//! shared/transcriptExport.ts and renderer/lib/conversationExport.ts.
//! No remote history, imports, credentials, raw endpoint/attachment URLs,
//! arbitrary wire payloads, or Calpico transcript. Text is inert and redacted.
use crate::{
    Account, Error, Id, Provider, Result, Snapshot,
    dot_native::NativeThreadTarget,
    dot_native_journal::{NativeRecord, NativeState},
};
use serde::Serialize;
use std::{
    fmt::Write as _,
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

pub const MAX_NATIVE_EXPORT_BYTES: usize = 4 * 1024 * 1024;
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize)]
pub struct NativeExportSummary {
    pub records: usize,
    pub claimed: usize,
    pub accepted: usize,
    pub remote_terminal: usize,
    pub unknown: usize,
    pub assistant_items: usize,
    pub tool_items: usize,
    pub redacted_tokens: usize,
    pub bytes: usize,
}
pub struct NativeExportPlan {
    account: Account,
    thread: String,
    destination: PathBuf,
    approval_sha256: String,
    markdown: Zeroizing<String>,
    summary: NativeExportSummary,
}

fn scoped<'a>(
    state: &'a Snapshot,
    id: Id,
    thread: &str,
) -> Result<(&'a Account, Vec<&'a NativeRecord>)> {
    state.require_direct_owner(id)?;
    let a = state.account(id)?;
    if a.provider != Provider::Dot {
        return Err(Error::Unsupported);
    }
    NativeThreadTarget::new(a, thread)?;
    let rows: Vec<_> = state
        .native_journal
        .records()
        .iter()
        .filter(|r| r.account() == id && r.thread() == thread)
        .collect();
    if rows.is_empty() {
        return Err(Error::NotFound);
    }
    Ok((a, rows))
}
struct DigestWriter(ring::digest::Context);
impl std::io::Write for DigestWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.update(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
fn approval(
    a: &Account,
    thread: &str,
    rows: &[&NativeRecord],
    path: &Path,
    parent_identity: &[u8; 16],
    markdown: &str,
) -> Result<String> {
    let destination = path
        .to_str()
        .ok_or(Error::Invalid("UTF-8 native export path"))?;
    let mut writer = DigestWriter(ring::digest::Context::new(&ring::digest::SHA256));
    // Hash exact internal scope without placing account, thread, turn/item IDs
    // or metadata into the document. No secret is supplied to this function.
    serde_json::to_writer(
        &mut writer,
        &(
            "native-local-export-v2",
            a,
            thread,
            rows,
            destination,
            parent_identity,
            markdown,
        ),
    )
    .map_err(|_| Error::Local)?;
    Ok(writer
        .0
        .finish()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}
fn pinned_destination(path: &Path) -> Result<crate::export_html::OutputParent> {
    use std::path::Component;
    let raw = path
        .to_str()
        .ok_or(Error::Invalid("UTF-8 native export path"))?;
    if !path.is_absolute()
        || raw.len() > 4096
        || raw.chars().any(char::is_control)
        || path.extension().and_then(|s| s.to_str()) != Some("md")
        || path.file_name().is_none()
        || path.components().any(|c| {
            matches!(
                c,
                Component::ParentDir | Component::CurDir | Component::Prefix(_)
            )
        })
    {
        return Err(Error::Invalid("new absolute Markdown output path"));
    }
    let parent = crate::export_html::output_parent(path)?;
    crate::export_html::ensure_absent(&parent, path)?;
    Ok(parent)
}
impl NativeExportPlan {
    pub fn prepare(state: &Snapshot, id: Id, thread: &str, destination: &Path) -> Result<Self> {
        let parent = pinned_destination(destination)?;
        let (a, rows) = scoped(state, id, thread)?;
        let (markdown, summary) = render(&rows)?;
        let approval_sha256 =
            approval(a, thread, &rows, destination, &parent.identity(), &markdown)?;
        Ok(Self {
            account: a.clone(),
            thread: thread.into(),
            destination: destination.into(),
            approval_sha256,
            markdown,
            summary,
        })
    }
    pub fn account_id(&self) -> Id {
        self.account.id
    }
    pub fn thread(&self) -> &str {
        &self.thread
    }
    pub fn destination(&self) -> &Path {
        &self.destination
    }
    pub fn summary(&self) -> NativeExportSummary {
        self.summary
    }
    pub fn approval_sha256(&self) -> &str {
        &self.approval_sha256
    }
    /// Explicitly reviewed, redacted local Markdown only; never an import format.
    pub fn markdown(&self) -> &str {
        &self.markdown
    }
    /// Recheck complete exact local evidence and destination; changed source
    /// or route requires new review. No network or workspace mutation.
    pub fn save_reviewed(&self, state: &Snapshot, approved_sha256: &str) -> Result<()> {
        if approved_sha256 != self.approval_sha256 {
            return Err(Error::Conflict);
        }
        let parent = pinned_destination(&self.destination)?;
        let (a, rows) = scoped(state, self.account.id, &self.thread)?;
        if a != &self.account
            || approval(
                a,
                &self.thread,
                &rows,
                &self.destination,
                &parent.identity(),
                &self.markdown,
            )? != self.approval_sha256
        {
            return Err(Error::Conflict);
        }
        crate::export_html::write_exclusive(&parent, &self.destination, &self.markdown)
    }
}

// Whitespace-delimited conservative sanitizer. Entire URI-bearing tokens
// (including markdown link wrappers, signed query strings, data payloads)
// are replaced; recognized credential labels and common token shapes are
// redacted. Arbitrary unlabeled sensitive prose can still exist, so the user
// reviews a private export, rather than treating it as safe for publication.
fn redact(text: &str, summary: &mut NativeExportSummary) -> Zeroizing<String> {
    const LABELS: [&str; 19] = [
        "authorization",
        "api_key",
        "api-key",
        "apikey",
        "access_token",
        "access-token",
        "accesstoken",
        "refresh_token",
        "refreshtoken",
        "id_token",
        "idtoken",
        "client_secret",
        "clientsecret",
        "password",
        "passwd",
        "cookie",
        "set-cookie",
        "secret",
        "token",
    ];
    let mut out = Zeroizing::new(String::new());
    let mut pending = false;
    // Basic is only an authorization scheme after a recognized auth label,
    // never a bare token in otherwise ordinary prose. Cookie headers are
    // independently scoped to one physical line, including continuations
    // separated by spaces or semicolons.
    let mut auth_pending = false;
    let mut cookie_line = false;
    let mut line_start = true;
    let mut header_marker = false;
    for chunk in text.split_inclusive(char::is_whitespace) {
        let token = chunk.trim_end_matches(char::is_whitespace);
        let delim = &chunk[token.len()..];
        if !token.is_empty() {
            let lower = Zeroizing::new(token.to_ascii_lowercase());
            let bare =
                lower.trim_matches(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '_' | '-'));
            let bearer = bare == "bearer";
            let basic = auth_pending && bare == "basic";
            let standalone_label = LABELS.contains(&bare);
            // A canonical header marker, not an arbitrary occurrence of
            // "cookie" in prose. The shell --header= spelling can carry the
            // label in the same token; -H/--header can precede a quoted label.
            let header = lower
                .strip_prefix("--header=")
                .or_else(|| (line_start || header_marker).then_some(lower.as_str()));
            cookie_line |= header.is_some_and(|raw| {
                let name = raw.trim_start_matches(['"', '\'']);
                name.starts_with("cookie:") || name.starts_with("set-cookie:")
                    // Also accept an exact JSON header key at this same
                    // boundary, including the first key of a compact object.
                    || ["\"cookie\":", "\"set-cookie\":", "{\"cookie\":", "{\"set-cookie\":"]
                        .iter().any(|prefix| raw.trim_start_matches('\'').starts_with(prefix))
            });
            let separator = token
                .chars()
                .all(|c| matches!(c, '=' | ':' | '"' | '\'' | ','));
            let uri = lower.contains("://")
                || lower.contains("%3a%2f%2f")
                || lower.contains("www.")
                || [
                    "http:",
                    "https:",
                    "ws:",
                    "wss:",
                    "ftp:",
                    "data:",
                    "mailto:",
                    "javascript:",
                    "blob:",
                    "file:",
                ]
                .iter()
                .any(|p| lower.contains(p));
            let key_shape = [
                "sk-",
                "sk_",
                "xoxb-",
                "xapp-",
                "ghp_",
                "github_pat_",
                "akia",
            ]
            .iter()
            .any(|p| bare.starts_with(p) && bare.len() >= 12)
                || (bare.starts_with("eyj") && bare.matches('.').count() >= 2);
            let mut labeled = false;
            let mut next = bearer || basic || standalone_label || (pending && separator);
            let mut next_auth = bare == "authorization" || (auth_pending && separator);
            for label in LABELS {
                for (pos, _) in lower.match_indices(label) {
                    if pos > 0 && lower.as_bytes()[pos - 1].is_ascii_alphanumeric() {
                        continue;
                    }
                    let after = lower[pos + label.len()..].trim_start_matches(['"', '\'']);
                    if let Some(rest) = after.strip_prefix(['=', ':']) {
                        labeled = true;
                        let empty_value = rest.trim_matches(['"', '\'', ',', ';']).is_empty();
                        let scheme = rest.trim_matches(['"', '\'']);
                        if empty_value
                            || scheme == "bearer"
                            || (label == "authorization" && scheme == "basic")
                        {
                            next = true;
                        }
                        if label == "authorization" && empty_value {
                            next_auth = true;
                        }
                    }
                }
            }
            if pending
                || bearer
                || basic
                || standalone_label
                || uri
                || key_shape
                || labeled
                || cookie_line
            {
                summary.redacted_tokens += 1;
                out.push_str(if uri {
                    "[redacted URL or data]"
                } else {
                    "[redacted credential-like text]"
                });
            } else {
                out.push_str(token);
            }
            pending = next;
            auth_pending = next_auth;
            header_marker = matches!(token, "-H" | "--header");
            line_start = false;
        }
        out.push_str(delim);
        if delim
            .chars()
            .any(|c| matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}'))
        {
            if cookie_line {
                // End an explicit header even when its value was empty or
                // ended in another recognized credential label.
                pending = false;
                auth_pending = false;
            }
            cookie_line = false;
            line_start = true;
            header_marker = false;
        }
    }
    out
}
fn literal(out: &mut String, text: &str, summary: &mut NativeExportSummary) -> Result<()> {
    let sanitized = redact(text, summary);
    let quoted =
        Zeroizing::new(serde_json::to_string(sanitized.as_str()).map_err(|_| Error::Local)?);
    // Single indented JSON string: no active Markdown, HTML, URLs or fences.
    out.push_str("    ");
    for c in quoted.chars() {
        if c.is_control()
            || matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{2028}'|'\u{2029}')
        {
            write!(out, "\\u{:04x}", c as u32).map_err(|_| Error::Local)?;
        } else {
            out.push(c);
        }
        if out.len() > MAX_NATIVE_EXPORT_BYTES {
            return Err(Error::Limit);
        }
    }
    out.push_str("\n\n");
    Ok(())
}
fn render(rows: &[&NativeRecord]) -> Result<(Zeroizing<String>, NativeExportSummary)> {
    let mut summary = NativeExportSummary {
        records: rows.len(),
        ..Default::default()
    };
    let mut out = Zeroizing::new(String::from(
        "# Native App-Server — private local transcript\n\nOne explicitly selected local native thread only. This is not server history, a complete backup, or an import document. Local/remote IDs, account routing, attachment data, tool payloads and credential fields are omitted. URLs/data and recognizable credential-like tokens in message text are redacted. Other private text may remain; do not publish without review. Content is represented as inert indented JSON strings. No remote requests or retries.\n\n",
    ));
    for (index, row) in rows.iter().enumerate() {
        match row.state() {
            NativeState::Claimed => summary.claimed += 1,
            NativeState::Accepted => summary.accepted += 1,
            NativeState::Unknown => summary.unknown += 1,
            _ => summary.remote_terminal += 1,
        }
        summary.assistant_items += row.messages().len();
        summary.tool_items += row.tools().len();
        writeln!(out,"## Local turn {} — {:?}\n\nMode: {:?}; created Unix ms {}; updated Unix ms {}.  \nAccepted remote turn ID observed: {}; interrupt evidence: {:?}.\n",index+1,row.state(),row.mode(),row.created_at_ms(),row.updated_at_ms(),row.remote_turn_id().is_some(),row.interrupt()).map_err(|_|Error::Local)?;
        out.push_str(match row.state() {
            NativeState::Claimed => "Local claim only; remote acceptance not confirmed.\n\n",
            NativeState::Accepted => "Remote request accepted; final reply not confirmed.\n\n",
            NativeState::Completed => "Exact remote completion and final item list observed.\n\n",
            NativeState::Interrupted => "Exact remote interruption confirmed.\n\n",
            NativeState::RemoteCompletedWithoutResult => {
                "Remote completed; final result unavailable.\n\n"
            }
            NativeState::RemoteFailed => "Exact remote failure confirmed.\n\n",
            NativeState::Unknown => {
                "Unknown outcome; never infer non-delivery or automatically retry.\n\n"
            }
        });
        out.push_str("Requested model:\n\n");
        literal(&mut out, row.model(), &mut summary)?;
        out.push_str("Requested effort:\n\n");
        literal(&mut out, row.effort(), &mut summary)?;
        out.push_str("### User — requested native prompt\n\n");
        literal(&mut out, row.prompt(), &mut summary)?;
        if row.messages().is_empty() {
            out.push_str("No assistant text items observed.\n\n");
        }
        for (i, m) in row.messages().iter().enumerate() {
            writeln!(
                out,
                "### Assistant item {} — {}\n",
                i + 1,
                if row.state() == NativeState::Completed {
                    "final observed item list"
                } else {
                    "not confirmed final"
                }
            )
            .map_err(|_| Error::Local)?;
            literal(&mut out, &m.text, &mut summary)?;
        }
        for (i, tool) in row.tools().iter().enumerate() {
            writeln!(out,"### Observed tool item {} — {}\n\nNot executed locally; item completion is not evidence of tool success.\n",i+1,if tool.completed{"item completed"}else{"completion not confirmed"}).map_err(|_|Error::Local)?;
            let lower = tool.name.to_ascii_lowercase();
            if lower.contains("secret")
                || lower.contains("credential")
                || lower.contains("password")
            {
                summary.redacted_tokens += 1;
                literal(
                    &mut out,
                    "[credential-related tool name omitted]",
                    &mut summary,
                )?;
            } else {
                literal(&mut out, &tool.name, &mut summary)?;
            }
        }
        if out.len() > MAX_NATIVE_EXPORT_BYTES {
            return Err(Error::Limit);
        }
    }
    writeln!(out,"## Local export summary\n\nRecords: {}; claimed: {}; accepted: {}; confirmed remote terminal: {}; unknown: {}; assistant items: {}; observed tools: {}; redacted tokens: {}.\n",summary.records,summary.claimed,summary.accepted,summary.remote_terminal,summary.unknown,summary.assistant_items,summary.tool_items,summary.redacted_tokens).map_err(|_|Error::Local)?;
    if out.len() > MAX_NATIVE_EXPORT_BYTES {
        return Err(Error::Limit);
    }
    summary.bytes = out.len();
    Ok((out, summary))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        dot_native::{
            NativeMessageObservation, NativeToolObservation, NativeTurnEvent, NativeTurnObservation,
        },
        dot_native_journal::NativeMode,
    };
    fn fixture() -> (Snapshot, Account, Account) {
        let mut state = Snapshot::default();
        let a = Account::new(
            "PRIVATE ACCOUNT NAME",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let b = Account::new("other", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        state.add_account(a.clone()).unwrap();
        state.add_account(b.clone()).unwrap();
        (state, a, b)
    }
    fn complete(
        state: &mut Snapshot,
        a: &Account,
        thread: &str,
        prompt: &str,
        text: &str,
        turn: &str,
    ) -> Id {
        let claim = state
            .native_journal
            .claim(
                a,
                thread,
                NativeMode::ExistingThread,
                "fixture-model",
                "medium",
                prompt,
                1,
            )
            .unwrap();
        let id = claim.id();
        let target = claim.draft().target();
        state
            .native_journal
            .event(
                id,
                target,
                NativeTurnEvent::Accepted {
                    turn_id: turn.into(),
                },
                2,
            )
            .unwrap();
        state
            .native_journal
            .finish(
                id,
                target,
                Ok(NativeTurnObservation {
                    target: target.clone(),
                    turn_id: turn.into(),
                    messages: vec![NativeMessageObservation {
                        item_id: "PRIVATE-ITEM-ID".into(),
                        text: text.into(),
                    }],
                    tools: vec![
                        NativeToolObservation {
                            item_id: "PRIVATE-TOOL-ID".into(),
                            name: "read_file".into(),
                            completed: true,
                        },
                        NativeToolObservation {
                            item_id: "PRIVATE-SECRET-ID".into(),
                            name: "request_secret".into(),
                            completed: false,
                        },
                    ],
                }),
                3,
            )
            .unwrap();
        id
    }
    #[test]
    fn exact_thread_private_review_redacts_and_preserves_turn_certainty() {
        let (mut state, a, b) = fixture();
        let one = complete(
            &mut state,
            &a,
            "PRIVATE-THREAD-ID",
            "hello https://signed.invalid/private?token=abc Authorization: Bearer BEARER_FIXTURE api_key = API_FIXTURE",
            "answer\n# forged heading\n![image](https://invalid.invalid/signed) data:image/png;base64,AAAA password: PASSWORD_FIXTURE",
            "PRIVATE-REMOTE-TURN",
        );
        complete(
            &mut state,
            &a,
            "other-native",
            "OTHER THREAD PRIVATE",
            "other reply",
            "other-turn",
        );
        complete(
            &mut state,
            &b,
            "PRIVATE-THREAD-ID",
            "OTHER ACCOUNT PRIVATE",
            "foreign reply",
            "foreign-turn",
        );
        let c = state
            .native_journal
            .claim(
                &a,
                "PRIVATE-THREAD-ID",
                NativeMode::ExistingThread,
                "fixture-model",
                "medium",
                "unknown prompt",
                4,
            )
            .unwrap();
        let target = c.draft().target();
        state
            .native_journal
            .event(
                c.id(),
                target,
                NativeTurnEvent::Accepted {
                    turn_id: "UNKNOWN-ID".into(),
                },
                5,
            )
            .unwrap();
        state
            .native_journal
            .event(
                c.id(),
                target,
                NativeTurnEvent::Message(NativeMessageObservation {
                    item_id: "unknown-item-id".into(),
                    text: "observed partial".into(),
                }),
                6,
            )
            .unwrap();
        state
            .native_journal
            .finish(c.id(), target, Err(Error::Transport), 7)
            .unwrap();
        let pending = state
            .native_journal
            .claim(
                &a,
                "PRIVATE-THREAD-ID",
                NativeMode::ExistingThread,
                "fixture-model",
                "medium",
                "pending prompt",
                8,
            )
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("native.md");
        let plan = NativeExportPlan::prepare(&state, a.id, "PRIVATE-THREAD-ID", &path).unwrap();
        assert_eq!(plan.summary().records, 3);
        assert_eq!(plan.summary().claimed, 1);
        assert_eq!(plan.summary().unknown, 1);
        assert_eq!(plan.summary().remote_terminal, 1);
        assert_eq!(plan.summary().assistant_items, 2);
        assert_eq!(plan.summary().tool_items, 2);
        assert!(plan.summary().redacted_tokens >= 7);
        let md = plan.markdown();
        for absent in [
            "https://",
            "signed.invalid",
            "data:image",
            "BEARER_FIXTURE",
            "API_FIXTURE",
            "PASSWORD_FIXTURE",
            "PRIVATE ACCOUNT NAME",
            "PRIVATE-THREAD-ID",
            "PRIVATE-REMOTE-TURN",
            "PRIVATE-ITEM-ID",
            "PRIVATE-TOOL-ID",
            "PRIVATE-SECRET-ID",
            "UNKNOWN-ID",
            "unknown-item-id",
            "OTHER THREAD PRIVATE",
            "OTHER ACCOUNT PRIVATE",
            "request_secret",
            &a.id.to_string(),
            &one.to_string(),
        ] {
            assert!(!md.contains(absent), "leak: {absent}");
        }
        assert!(md.contains("Local turn 1 — Completed"));
        assert!(md.contains("Local turn 2 — Unknown"));
        assert!(md.contains("Local turn 3 — Claimed"));
        assert!(md.contains("Accepted remote turn ID observed: true"));
        assert!(md.contains("Accepted remote turn ID observed: false"));
        assert!(md.contains("Observed tool item 1 — item completed"));
        assert!(md.contains("read_file"));
        assert!(md.contains("not confirmed final"));
        assert!(!md.contains("\n# forged heading"));
        assert!(!path.exists());
        assert!(plan.save_reviewed(&state, "wrong").is_err());
        // Same count but changed exact acceptance is a new review.
        state
            .native_journal
            .event(
                pending.id(),
                pending.draft().target(),
                NativeTurnEvent::Accepted {
                    turn_id: "late-id".into(),
                },
                9,
            )
            .unwrap();
        assert!(plan.save_reviewed(&state, plan.approval_sha256()).is_err());
        assert!(!path.exists());
        let fresh = NativeExportPlan::prepare(&state, a.id, "PRIVATE-THREAD-ID", &path).unwrap();
        assert_ne!(fresh.approval_sha256(), plan.approval_sha256());
        assert_eq!(fresh.summary().accepted, 1);
        fresh
            .save_reviewed(&state, fresh.approval_sha256())
            .unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), fresh.markdown());
        assert!(
            fresh
                .save_reviewed(&state, fresh.approval_sha256())
                .is_err()
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        assert!(state.messages(a.id).is_empty());
        assert!(state.schedules.is_empty());
    }
    #[test]
    fn reviewed_export_redacts_canonical_session_labels_auth_scheme_and_cookie_lines() {
        let (mut state, a, _) = fixture();
        let account = state.account_mut(a.id).unwrap();
        account.remote_profile = Some("PRIVATE-PROFILE-FIXTURE".into());
        account.remote_room = Some("PRIVATE-ROOM-FIXTURE".into());
        let a = account.clone();
        let prompt = concat!(
            "Before session JSON ",
            r#"{"accessToken": "ACCESS_FIXTURE_CAMEL", "refreshToken":"REFRESH_FIXTURE_CAMEL", "idToken" : "ID_FIXTURE_CAMEL", "clientSecret": "CLIENT_FIXTURE_CAMEL"}"#,
            " after session JSON\n",
            "Authorization: Basic Zml4dHVyZTpwYXNz\n",
            "After first handshake\n",
            "Authorization:Basic INLINE_BASIC_FIXTURE\n",
            "After inline header\n",
            r#""Authorization" : "Basic QUOTED_BASIC_FIXTURE""#,
            "\nBasic tutorial stays visible\n",
            "accessToken: Basic unrelated next words stay\n",
        );
        let text = concat!(
            "Before header examples\n",
            "Cookie: fixture-session=COOKIE_FIRST_FIXTURE; fixture-csrf=COOKIE_SECOND_FIXTURE\r\n",
            "After first header line\n",
            "  Set-Cookie: session=SET_COOKIE_FIRST_FIXTURE; other=SET_COOKIE_SECOND_FIXTURE; Path=/; Secure\n",
            "After second header line\n",
            "curl -H 'Cookie: first=HEADER_FIRST_FIXTURE; second=HEADER_SECOND_FIXTURE'\n",
            "After shell header line\n",
            "--header='Set-Cookie: first=INLINE_COOKIE_FIRST_FIXTURE; second=INLINE_COOKIE_SECOND_FIXTURE'\n",
            "After inline shell header\n",
            "\"Cookie\": \"first=JSON_COOKIE_FIRST_FIXTURE; second=JSON_COOKIE_SECOND_FIXTURE\"\n",
            "After quoted header line\n",
            "  \"Set-Cookie\": \"first=JSON_SET_FIRST_FIXTURE; second=JSON_SET_SECOND_FIXTURE\"\n",
            "After quoted set header\n",
            "{\"Cookie\":\"first=COMPACT_COOKIE_FIRST_FIXTURE; second=COMPACT_COOKIE_SECOND_FIXTURE\"}\n",
            "After compact first key\n",
            "curl --header='\"Cookie\": first=MARKED_JSON_FIRST_FIXTURE; second=MARKED_JSON_SECOND_FIXTURE'\n",
            "After marked JSON key\n",
            "Cookie:\nHarmless next line remains\n",
            "Inline prose Cookie: first=INLINE_PROSE_FIXTURE adjacent words stay\n",
            "Inline prose \"Cookie\": first=INLINE_QUOTED_FIXTURE adjacent quoted words stay\n",
            "Ordinary Basic examples stay visible\n",
        );
        let id = complete(
            &mut state,
            &a,
            "PRIVATE-THREAD-FIXTURE",
            prompt,
            text,
            "PRIVATE-TURN-FIXTURE",
        );
        let before = serde_json::to_vec(&state).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("native-redacted.md");
        let plan =
            NativeExportPlan::prepare(&state, a.id, "PRIVATE-THREAD-FIXTURE", &path).unwrap();
        assert_eq!(plan.summary().records, 1);
        assert_eq!(plan.summary().remote_terminal, 1);
        assert_eq!(plan.summary().assistant_items, 1);
        assert!(plan.summary().redacted_tokens >= 20);
        assert!(!path.exists());
        plan.save_reviewed(&state, plan.approval_sha256()).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert_eq!(saved, plan.markdown());
        for forbidden in [
            "ACCESS_FIXTURE_CAMEL",
            "REFRESH_FIXTURE_CAMEL",
            "ID_FIXTURE_CAMEL",
            "CLIENT_FIXTURE_CAMEL",
            "Zml4dHVyZTpwYXNz",
            "INLINE_BASIC_FIXTURE",
            "QUOTED_BASIC_FIXTURE",
            "COOKIE_FIRST_FIXTURE",
            "COOKIE_SECOND_FIXTURE",
            "SET_COOKIE_FIRST_FIXTURE",
            "SET_COOKIE_SECOND_FIXTURE",
            "HEADER_FIRST_FIXTURE",
            "HEADER_SECOND_FIXTURE",
            "INLINE_COOKIE_FIRST_FIXTURE",
            "INLINE_COOKIE_SECOND_FIXTURE",
            "JSON_COOKIE_FIRST_FIXTURE",
            "JSON_COOKIE_SECOND_FIXTURE",
            "JSON_SET_FIRST_FIXTURE",
            "JSON_SET_SECOND_FIXTURE",
            "COMPACT_COOKIE_FIRST_FIXTURE",
            "COMPACT_COOKIE_SECOND_FIXTURE",
            "MARKED_JSON_FIRST_FIXTURE",
            "MARKED_JSON_SECOND_FIXTURE",
            "INLINE_PROSE_FIXTURE",
            "INLINE_QUOTED_FIXTURE",
            "PRIVATE-PROFILE-FIXTURE",
            "PRIVATE-ROOM-FIXTURE",
            "PRIVATE-THREAD-FIXTURE",
            "PRIVATE-TURN-FIXTURE",
            "PRIVATE-ITEM-ID",
            "PRIVATE-TOOL-ID",
            &a.id.to_string(),
            &id.to_string(),
        ] {
            assert!(
                !saved.contains(forbidden),
                "unredacted synthetic fixture: {forbidden}"
            );
        }
        for visible in [
            "Before session JSON",
            "after session JSON",
            "After first handshake",
            "After inline header",
            "Basic tutorial stays visible",
            "unrelated next words stay",
            "Before header examples",
            "After first header line",
            "After second header line",
            "After shell header line",
            "After inline shell header",
            "After quoted header line",
            "After quoted set header",
            "After compact first key",
            "After marked JSON key",
            "Harmless next line remains",
            "adjacent words stay",
            "adjacent quoted words stay",
            "Ordinary Basic examples stay visible",
            "Local turn 1 — Completed",
            "Other private text may remain; do not publish without review.",
        ] {
            assert!(saved.contains(visible), "overredacted fixture: {visible}");
        }
        assert_eq!(serde_json::to_vec(&state).unwrap(), before);
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn rejects_replaced_or_symlinked_review_parent() {
        let (mut state, a, _) = fixture();
        complete(
            &mut state,
            &a,
            "thread",
            "private prompt",
            "answer",
            "remote",
        );
        let d = tempfile::tempdir().unwrap();
        let parent = d.path().join("reviewed");
        let moved = d.path().join("moved");
        std::fs::create_dir(&parent).unwrap();
        let path = parent.join("native.md");
        let plan = NativeExportPlan::prepare(&state, a.id, "thread", &path).unwrap();
        std::fs::rename(&parent, &moved).unwrap();
        std::fs::create_dir(&parent).unwrap();
        assert!(plan.save_reviewed(&state, plan.approval_sha256()).is_err());
        assert!(!path.exists() && !moved.join("native.md").exists());
        std::fs::remove_dir(&parent).unwrap();
        std::os::unix::fs::symlink(&moved, &parent).unwrap();
        assert!(NativeExportPlan::prepare(&state, a.id, "thread", &path).is_err());
        assert!(plan.save_reviewed(&state, plan.approval_sha256()).is_err());
        assert!(!moved.join("native.md").exists());
        std::fs::remove_file(&parent).unwrap();
        std::fs::rename(&moved, &parent).unwrap();
        plan.save_reviewed(&state, plan.approval_sha256()).unwrap();
    }
    #[test]
    fn rejects_unknown_scope_wrong_destination_and_oversized_render() {
        let (mut state, a, _) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("native.md");
        assert!(NativeExportPlan::prepare(&state, a.id, "absent", &path).is_err());
        assert!(
            NativeExportPlan::prepare(&state, a.id, "absent", Path::new("relative.md")).is_err()
        );
        let text = "\u{202e}".repeat(85_000);
        for i in 0..9 {
            complete(
                &mut state,
                &a,
                "large",
                "prompt",
                &text,
                &format!("turn-{i}"),
            );
        }
        assert!(matches!(
            NativeExportPlan::prepare(&state, a.id, "large", &path),
            Err(Error::Limit)
        ));
        assert!(!path.exists());
    }
}
