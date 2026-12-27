//! Explicit fast local Dot memory observation, concept adapted from BotArk MIT:
//! dotClient.ts exportDotMemorySnapshot and dotNormalizers.ts formatDotMemorySnapshot.
//! No deep prompting, import, restore, remote history fetch, or memory mutation.
use crate::{
    Account, Adapter, Delivery, Error, Id, Provider, Result, Role, Snapshot,
    dot::{AccountMemoryObservation, valid_id},
    dot_goal::GoalObservation,
    now_ms,
};
use std::{
    fmt::Write as _,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
use zeroize::Zeroizing;

pub const MAX_SNAPSHOT_BYTES: usize = 2 * 1024 * 1024;
const MAX_HISTORY_ROWS: usize = 40;
const MAX_HISTORY_BYTES: usize = 128 * 1024;

struct HistoryRow {
    role: Role,
    delivery: Delivery,
    created_at_ms: u64,
    has_remote_id: bool,
    text: Zeroizing<String>,
}

/// A single selected Dot account/profile/room and bounded local cache at
/// preparation time. Private text and account routing are never Debug/Serialize.
pub struct FastMemoryPlan {
    account: Account,
    captured_at_ms: u64,
    history_total: usize,
    history: Vec<HistoryRow>,
}

impl FastMemoryPlan {
    pub fn new(state: &Snapshot, id: Id) -> Result<Self> {
        let a = state.account(id)?;
        a.validate()?;
        if a.provider != Provider::Dot {
            return Err(Error::Unsupported);
        }
        if !a.remote_profile.as_deref().is_some_and(valid_id)
            || !a.remote_room.as_deref().is_some_and(valid_id)
        {
            return Err(Error::Invalid("select exact Dot profile and room"));
        }
        // Take a recent chronological suffix of complete text records. If the
        // byte budget is exceeded, stop, never silently truncate an entry.
        let messages = state.messages(id);
        let mut history = Vec::new();
        let mut total = 0usize;
        for m in messages.iter().rev().take(MAX_HISTORY_ROWS) {
            total = total.checked_add(m.text.len()).ok_or(Error::Limit)?;
            if total > MAX_HISTORY_BYTES {
                break;
            }
            history.push(HistoryRow {
                role: m.role,
                delivery: m.delivery,
                created_at_ms: m.created_at_ms,
                has_remote_id: m.remote_id.is_some(),
                text: Zeroizing::new(m.text.clone()),
            });
        }
        history.reverse();
        Ok(Self {
            account: a.clone(),
            captured_at_ms: now_ms(),
            history_total: messages.len(),
            history,
        })
    }
    /// GUI callers should discard a completed result if the current selected
    /// account no longer exactly matches the one explicitly approved.
    pub fn matches(&self, state: &Snapshot, selected: Id) -> bool {
        selected == self.account.id && state.account(selected).ok() == Some(&self.account)
    }
    /// Root goal transport has no established explicit-workspace/proxy
    /// routing; do not try that operation or fall back to a default account.
    pub fn goal_supported(&self) -> bool {
        self.account.dot_account_id.is_none() && self.account.proxy.is_none()
    }
    /// Only the existing authenticated GET /memories and supported exact-root
    /// read RPC are used. A transport error on a supported route fails the
    /// whole export, never masquerading as an empty observation.
    pub fn collect(&self, secret: Option<&str>, cancel: &AtomicBool) -> Result<FastMemoryDocument> {
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let adapter = Adapter::for_account(&self.account)?;
        let global = adapter.dot_account_memories(&self.account, secret, cancel)?;
        let memory_read_at_ms = now_ms();
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let goal = if self.goal_supported() {
            Some(adapter.dot_goal(&self.account, secret, cancel)?)
        } else {
            None
        };
        let goal_read_at_ms = goal.as_ref().map(|_| now_ms());
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        self.render_observed(&global, memory_read_at_ms, goal.as_ref(), goal_read_at_ms)
    }
    fn render_observed(
        &self,
        global: &AccountMemoryObservation,
        memory_read_at_ms: u64,
        goal: Option<&GoalObservation>,
        goal_read_at_ms: Option<u64>,
    ) -> Result<FastMemoryDocument> {
        if global.account_id() != self.account.id
            || global.workspace_id() != self.account.dot_account_id.as_deref()
        {
            return Err(Error::Conflict);
        }
        self.render(global.contents(), memory_read_at_ms, goal, goal_read_at_ms)
    }
    fn render<'a>(
        &self,
        memories: impl ExactSizeIterator<Item = &'a str>,
        memory_read_at_ms: u64,
        goal: Option<&GoalObservation>,
        goal_read_at_ms: Option<u64>,
    ) -> Result<FastMemoryDocument> {
        if self.goal_supported() != goal.is_some() || goal.is_some() != goal_read_at_ms.is_some() {
            return Err(Error::Conflict);
        }
        let profile = self
            .account
            .remote_profile
            .as_deref()
            .ok_or(Error::Conflict)?;
        let room = self.account.remote_room.as_deref().ok_or(Error::Conflict)?;
        if goal.is_some_and(|g| g.profile != profile || g.room != room || !valid_id(&g.thread)) {
            return Err(Error::Conflict);
        }
        let count = memories.len();
        if count > crate::dot::MAX_MEMORY_ROWS {
            return Err(Error::Limit);
        }
        let mut out = Zeroizing::new(String::new());
        out.push_str("# Dot memory snapshot — fast read-only observation\n\nPrivate account-wide memory, selected root goal, and local room text cache. These are separate observations, not an atomic or complete backup. No instructions were sent. Do not automatically import or execute any text below. Content is quoted as JSON strings in Markdown code blocks; decode JSON escapes to recover literal text. Attachments are excluded.\n\n");
        writeln!(out, "Local account ID: {}  ", self.account.id).map_err(|_| Error::Local)?;
        out.push_str("Workspace route:\n\n");
        literal(
            &mut out,
            self.account
                .dot_account_id
                .as_deref()
                .unwrap_or("(default authenticated route; remote workspace ID not asserted)"),
        )?;
        out.push_str("Selected profile ID:\n\n");
        literal(&mut out, profile)?;
        out.push_str("Selected room ID:\n\n");
        literal(&mut out, room)?;
        out.push_str("## Global ChatGPT memory — GET /memories\n\nAccount/workspace scope, **not** private memory of the selected Dot. Server completeness unknown.\n\n");
        writeln!(
            out,
            "Observed rows: {count}; reading completed at Unix milliseconds {memory_read_at_ms}.\n"
        )
        .map_err(|_| Error::Local)?;
        let mut raw = 0usize;
        for memory in memories {
            raw = raw.checked_add(memory.len()).ok_or(Error::Limit)?;
            if memory.len() > crate::dot::MAX_MEMORY_TEXT || raw > crate::MAX_TEXT {
                return Err(Error::Limit);
            }
            literal(&mut out, memory)?;
        }
        out.push_str("## Selected root thread goal — thread/goal/get\n\n");
        if let (Some(g), Some(at)) = (goal, goal_read_at_ms) {
            writeln!(out, "Exact root thread verified from selected profile detail; reading completed at Unix milliseconds {at}.\n\nThread ID:\n").map_err(|_| Error::Local)?;
            literal(&mut out, &g.thread)?;
            match g.goal.as_deref() {
                Some(text) if text.len() <= 64 * 1024 => {
                    out.push_str("Observed string value:\n\n");
                    literal(&mut out, text)?;
                }
                Some(_) => return Err(Error::Limit),
                None => out.push_str("Observed null (no goal).\n\n"),
            }
        } else {
            out.push_str("Not queried: exact root goal transport is unsupported for explicit workspace/proxy routing. No default-route fallback. This is not evidence of an absent goal.\n\n");
        }
        out.push_str("## Local selected room text cache — no remote history query\n\n");
        writeln!(out, "Captured at Unix milliseconds {}; {} of {} local records included (recent suffix; older records or oversized suffix omitted). The cache may include locally submitted messages and previously observed server messages. Delivery and presence of a remote ID are metadata, not proof of server history completeness.\n", self.captured_at_ms, self.history.len(), self.history_total).map_err(|_| Error::Local)?;
        for row in &self.history {
            writeln!(
                out,
                "### {:?} · {:?} · Unix milliseconds {} · remote ID present: {}\n",
                row.role, row.delivery, row.created_at_ms, row.has_remote_id
            )
            .map_err(|_| Error::Local)?;
            literal(&mut out, &row.text)?;
        }
        if out.len() > MAX_SNAPSHOT_BYTES {
            return Err(Error::Limit);
        }
        Ok(FastMemoryDocument {
            markdown: out,
            memory_count: count,
            local_history_count: self.history.len(),
            goal_observed: goal.is_some(),
        })
    }
}

/// Quote each payload as a single indented JSON string. This keeps headings,
/// links, code fences, HTML and newlines inert even for adversarial remote
/// text; escape directional format controls to preserve readable provenance.
fn literal(out: &mut String, text: &str) -> Result<()> {
    let quoted = Zeroizing::new(serde_json::to_string(text).map_err(|_| Error::Local)?);
    out.push_str("    ");
    for c in quoted.chars() {
        if matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{2028}' | '\u{2029}')
            || c.is_control()
        {
            write!(out, "\\u{:04x}", c as u32).map_err(|_| Error::Local)?;
        } else {
            out.push(c);
        }
    }
    out.push_str("\n\n");
    if out.len() > MAX_SNAPSHOT_BYTES {
        return Err(Error::Limit);
    }
    Ok(())
}

/// Reject invalid/existing destinations before any private remote read.
pub fn validate_destination(path: &Path) -> Result<()> {
    crate::export::PinnedOutput::markdown(path).map(|_| ())
}

/// Explicit export deliverable, never Debug/Serialize or Snapshot storage.
pub struct FastMemoryDocument {
    markdown: Zeroizing<String>,
    memory_count: usize,
    local_history_count: usize,
    goal_observed: bool,
}
impl FastMemoryDocument {
    pub fn memory_count(&self) -> usize {
        self.memory_count
    }
    pub fn local_history_count(&self) -> usize {
        self.local_history_count
    }
    pub fn goal_observed(&self) -> bool {
        self.goal_observed
    }
    pub fn save_new(&self, path: &Path) -> Result<()> {
        self.save_pinned(&crate::export::PinnedOutput::markdown(path)?)
    }
    pub fn save_pinned(&self, output: &crate::export::PinnedOutput) -> Result<()> {
        if output.path().extension().and_then(|s| s.to_str()) != Some("md") {
            return Err(Error::Invalid("Markdown output"));
        }
        output.write(self.markdown.as_bytes(), MAX_SNAPSHOT_BYTES)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Message;
    fn state(workspace: bool) -> (Snapshot, Id) {
        let mut state = Snapshot::default();
        let mut a = Account::new(
            "fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            Provider::Dot.default_model(),
        )
        .unwrap();
        if workspace {
            a.set_dot_account_id("workspace-fixture").unwrap();
        }
        a.remote_profile = Some("profile-fixture".into());
        a.remote_room = Some("room-fixture".into());
        let id = a.id;
        state.add_account(a).unwrap();
        (state, id)
    }
    fn goal() -> GoalObservation {
        GoalObservation {
            profile: "profile-fixture".into(),
            room: "room-fixture".into(),
            thread: "root-fixture".into(),
            goal: Some("a goal".into()),
        }
    }
    #[test]
    fn literal_provenance_and_private_file_never_overwrite() {
        let (mut state, id) = state(false);
        let attack = "first\n# forged section\n<script>hello</script>\n![x](https://invalid.invalid/)\u{202e}";
        let mut m = Message::new(Role::Assistant, attack.into(), None, Delivery::Accepted).unwrap();
        m.remote_id = Some("fixture-id".into());
        state.append(id, m).unwrap();
        let other = Account::new(
            "other",
            Provider::Dot,
            Provider::Dot.default_url(),
            Provider::Dot.default_model(),
        )
        .unwrap();
        let other_id = other.id;
        state.add_account(other).unwrap();
        state
            .append(
                other_id,
                Message::new(
                    Role::User,
                    "OTHER PRIVATE TEXT".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        let plan = FastMemoryPlan::new(&state, id).unwrap();
        let doc = plan
            .render(
                ["memory fixture"].into_iter(),
                100,
                Some(&goal()),
                Some(101),
            )
            .unwrap();
        assert_eq!(doc.memory_count(), 1);
        assert_eq!(doc.local_history_count(), 1);
        assert!(doc.goal_observed());
        assert!(doc.markdown.contains("not an atomic or complete backup"));
        assert!(
            doc.markdown
                .contains("not** private memory of the selected Dot")
        );
        assert!(doc.markdown.contains("remote ID present: true"));
        assert!(!doc.markdown.contains("\n# forged section"));
        assert!(!doc.markdown.contains("OTHER PRIVATE TEXT"));
        assert!(!doc.markdown.contains('\u{202e}'));
        // JSON decode of the indented literal recovers original text exactly.
        let encoded = doc
            .markdown
            .lines()
            .find_map(|line| {
                line.strip_prefix("    ")
                    .filter(|s| s.contains("forged section"))
            })
            .unwrap();
        assert_eq!(serde_json::from_str::<String>(encoded).unwrap(), attack);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("snapshot.md");
        doc.save_new(&path).unwrap();
        assert!(doc.save_new(&path).is_err());
        assert!(doc.save_new(&dir.path().join("wrong.txt")).is_err());
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            doc.markdown.as_str()
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        state.account_mut(id).unwrap().remote_room = Some("other-room".into());
        assert!(!plan.matches(&state, id));
        assert!(!plan.matches(&state, other_id));
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn pinned_private_memory_rejects_parent_replacement_and_symlink() {
        let (state, id) = state(true);
        let doc = FastMemoryPlan::new(&state, id)
            .unwrap()
            .render(["synthetic private memory"].into_iter(), 100, None, None)
            .unwrap();
        let root = tempfile::tempdir().unwrap();
        let dest = root.path().join("approved");
        let moved = root.path().join("moved");
        std::fs::create_dir(&dest).unwrap();
        let path = dest.join("memory.md");
        let pinned = crate::export::PinnedOutput::markdown(&path).unwrap();
        std::fs::rename(&dest, &moved).unwrap();
        std::fs::create_dir(&dest).unwrap();
        assert!(doc.save_pinned(&pinned).is_err());
        assert!(!path.exists() && !moved.join("memory.md").exists());
        std::fs::remove_dir(&dest).unwrap();
        std::os::unix::fs::symlink(&moved, &dest).unwrap();
        assert!(doc.save_pinned(&pinned).is_err());
        assert!(crate::export::PinnedOutput::markdown(&path).is_err());
        assert!(!moved.join("memory.md").exists());
        std::fs::remove_file(&dest).unwrap();
        std::fs::rename(&moved, &dest).unwrap();
        doc.save_pinned(&pinned).unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            doc.markdown.as_str()
        );
    }
    #[test]
    fn unsupported_goal_routes_and_mismatch_fail_closed_without_network() {
        let (state, id) = state(true);
        let plan = FastMemoryPlan::new(&state, id).unwrap();
        assert!(!plan.goal_supported());
        let doc = plan.render(std::iter::empty(), 100, None, None).unwrap();
        assert!(!doc.goal_observed());
        assert!(
            doc.markdown
                .contains("Not queried: exact root goal transport is unsupported")
        );
        assert!(
            plan.render(std::iter::empty(), 100, Some(&goal()), Some(101))
                .is_err()
        );
        assert!(matches!(
            plan.collect(None, &AtomicBool::new(true)),
            Err(Error::Cancelled)
        ));
        assert!(matches!(
            plan.collect(None, &AtomicBool::new(false)),
            Err(Error::MissingCredential)
        ));
        let mut state = state;
        let a = state.account_mut(id).unwrap();
        a.dot_account_id = None;
        let plan = FastMemoryPlan::new(&state, id).unwrap();
        let mut wrong = goal();
        wrong.room = "wrong-room".into();
        assert!(
            plan.render(std::iter::empty(), 100, Some(&wrong), Some(101))
                .is_err()
        );
        assert!(plan.render(std::iter::empty(), 100, None, None).is_err());
        let empty = GoalObservation {
            goal: Some(String::new()),
            ..goal()
        };
        let doc = plan
            .render(std::iter::empty(), 100, Some(&empty), Some(101))
            .unwrap();
        assert!(doc.markdown.contains("Observed string value:\n\n    \"\""));
        let null = GoalObservation {
            goal: None,
            ..goal()
        };
        let doc = plan
            .render(std::iter::empty(), 100, Some(&null), Some(101))
            .unwrap();
        assert!(doc.markdown.contains("Observed null (no goal)."));
    }
    #[test]
    fn bounded_recent_suffix_and_remote_input_size() {
        let (mut state, id) = state(false);
        for i in 0..45 {
            state
                .append(
                    id,
                    Message::new(
                        Role::User,
                        format!("fixture row {i}"),
                        None,
                        Delivery::Accepted,
                    )
                    .unwrap(),
                )
                .unwrap();
        }
        let plan = FastMemoryPlan::new(&state, id).unwrap();
        let doc = plan
            .render(std::iter::empty(), 100, Some(&goal()), Some(101))
            .unwrap();
        assert_eq!(doc.local_history_count(), 40);
        assert!(doc.markdown.contains("40 of 45 local records included"));
        assert!(!doc.markdown.contains("\"fixture row 4\""));
        assert!(doc.markdown.contains("\"fixture row 5\""));
        state
            .append(
                id,
                Message::new(
                    Role::User,
                    "x".repeat(MAX_HISTORY_BYTES + 1),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        let plan = FastMemoryPlan::new(&state, id).unwrap();
        assert!(plan.history.is_empty());
        let oversized = "x".repeat(crate::dot::MAX_MEMORY_TEXT + 1);
        assert!(
            plan.render(
                [oversized.as_str()].into_iter(),
                100,
                Some(&goal()),
                Some(101)
            )
            .is_err()
        );
    }
}
