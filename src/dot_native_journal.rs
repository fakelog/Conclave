//! A durable, separate native App-Server turn journal. No Calpico room
//! transcript, remote I/O, credential storage, retry, or implicit resume.
use crate::{
    Account, Error, Id, Result,
    dot::valid_id,
    dot_native::{
        NativeInterruptStatus, NativeMessageObservation, NativeThreadTarget, NativeToolObservation,
        NativeTurnDraft, NativeTurnEvent, NativeTurnObservation,
    },
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const MAX_NATIVE_RECORDS: usize = 256;
pub const MAX_NATIVE_JOURNAL_BYTES: usize = 4 * 1024 * 1024;
const MAX_ITEMS: usize = 128;
const MAX_TEXT: usize = 256 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NativeMode {
    ExistingThread,
    ExplicitResume,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NativeState {
    /// Durable dispatch claim, not proof a request reached the server.
    Claimed,
    /// Exact turn/start response accepted, not proof of a reply.
    Accepted,
    /// Exact turn/completed observation and final item list returned.
    Completed,
    /// Exact remote interruption confirmed.
    Interrupted,
    /// Remote completed during cancellation, but final result unavailable.
    RemoteCompletedWithoutResult,
    /// Exact remote failed during cancellation.
    RemoteFailed,
    /// Ambiguous outcome, including crash and pre-/post-accept errors.
    Unknown,
}
impl NativeState {
    pub fn active(self) -> bool {
        matches!(self, Self::Claimed | Self::Accepted)
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InterruptProgress {
    None,
    RequestSent,
    Acknowledged,
    ConfirmedInterrupted,
    RemoteCompleted,
    RemoteFailed,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalMessage {
    pub item_id: String,
    pub text: String,
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalTool {
    pub item_id: String,
    pub name: String,
    /// Item completion is not tool success; no tool payload or execution.
    pub completed: bool,
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeRecord {
    id: Id,
    account: Id,
    thread: String,
    mode: NativeMode,
    model: String,
    effort: String,
    prompt: String,
    created_at_ms: u64,
    updated_at_ms: u64,
    state: NativeState,
    remote_turn_id: Option<String>,
    interrupt: InterruptProgress,
    messages: Vec<JournalMessage>,
    tools: Vec<JournalTool>,
}
impl NativeRecord {
    pub fn id(&self) -> Id {
        self.id
    }
    pub fn account(&self) -> Id {
        self.account
    }
    pub fn thread(&self) -> &str {
        &self.thread
    }
    pub fn mode(&self) -> NativeMode {
        self.mode
    }
    pub fn model(&self) -> &str {
        &self.model
    }
    pub fn effort(&self) -> &str {
        &self.effort
    }
    pub fn prompt(&self) -> &str {
        &self.prompt
    }
    pub fn created_at_ms(&self) -> u64 {
        self.created_at_ms
    }
    pub fn updated_at_ms(&self) -> u64 {
        self.updated_at_ms
    }
    pub fn state(&self) -> NativeState {
        self.state
    }
    pub fn remote_turn_id(&self) -> Option<&str> {
        self.remote_turn_id.as_deref()
    }
    pub fn interrupt(&self) -> InterruptProgress {
        self.interrupt
    }
    pub fn messages(&self) -> &[JournalMessage] {
        &self.messages
    }
    pub fn tools(&self) -> &[JournalTool] {
        &self.tools
    }
    fn matches(&self, target: &NativeThreadTarget) -> bool {
        self.account == target.account() && self.thread == target.thread()
    }
    fn validate(&self) -> Result<()> {
        if self.id.is_nil()
            || self.account.is_nil()
            || !valid_id(&self.thread)
            || !valid_option(&self.model, 160)
            || !valid_option(&self.effort, 64)
            || self.prompt.trim().is_empty()
            || self.prompt.len() > MAX_TEXT
            || self
                .prompt
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
            || self.updated_at_ms < self.created_at_ms
            || self.remote_turn_id.as_deref().is_some_and(|s| !valid_id(s))
        {
            return Err(Error::Invalid("native turn journal record"));
        }
        let accepted = self.remote_turn_id.is_some();
        if !accepted
            && (!self.messages.is_empty()
                || !self.tools.is_empty()
                || self.interrupt != InterruptProgress::None)
        {
            return Err(Error::Conflict);
        }
        let status_ok = match self.state {
            NativeState::Claimed => !accepted,
            NativeState::Accepted | NativeState::Completed => {
                accepted && self.interrupt == InterruptProgress::None
            }
            NativeState::Interrupted => {
                accepted && self.interrupt == InterruptProgress::ConfirmedInterrupted
            }
            NativeState::RemoteCompletedWithoutResult => {
                accepted && self.interrupt == InterruptProgress::RemoteCompleted
            }
            NativeState::RemoteFailed => {
                accepted && self.interrupt == InterruptProgress::RemoteFailed
            }
            NativeState::Unknown => matches!(
                self.interrupt,
                InterruptProgress::None
                    | InterruptProgress::RequestSent
                    | InterruptProgress::Acknowledged
            ),
        };
        // Live accepted turns can also have a nonterminal interrupt observation.
        let status_ok = status_ok
            || (self.state == NativeState::Accepted
                && accepted
                && matches!(
                    self.interrupt,
                    InterruptProgress::RequestSent | InterruptProgress::Acknowledged
                ));
        if !status_ok {
            return Err(Error::Conflict);
        }
        validate_items(&self.messages, &self.tools)
    }
}
fn valid_option(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.len() <= max
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}
fn validate_items(messages: &[JournalMessage], tools: &[JournalTool]) -> Result<()> {
    if messages
        .len()
        .checked_add(tools.len())
        .ok_or(Error::Limit)?
        > MAX_ITEMS
    {
        return Err(Error::Limit);
    }
    let mut ids = BTreeSet::new();
    let mut bytes = 0usize;
    for m in messages {
        if !valid_id(&m.item_id) || !ids.insert(&m.item_id) {
            return Err(Error::Conflict);
        }
        bytes = bytes.checked_add(m.text.len()).ok_or(Error::Limit)?;
        if bytes > MAX_TEXT {
            return Err(Error::Limit);
        }
    }
    for t in tools {
        if !valid_id(&t.item_id)
            || !ids.insert(&t.item_id)
            || t.name.is_empty()
            || t.name.len() > 256
            || t.name.chars().any(char::is_control)
        {
            return Err(Error::Invalid("native tool observation"));
        }
    }
    Ok(())
}
impl From<NativeMessageObservation> for JournalMessage {
    fn from(m: NativeMessageObservation) -> Self {
        Self {
            item_id: m.item_id,
            text: m.text,
        }
    }
}
impl From<NativeToolObservation> for JournalTool {
    fn from(t: NativeToolObservation) -> Self {
        Self {
            item_id: t.item_id,
            name: t.name,
            completed: t.completed,
        }
    }
}

/// One ephemeral, explicitly prepared dispatch. Never serialized or
/// reconstructed from existing journal records. The caller MUST commit
/// the journal atomically before making this available to the transport.
pub struct NativeClaim {
    id: Id,
    mode: NativeMode,
    draft: NativeTurnDraft,
    created_at_ms: u64,
}
impl NativeClaim {
    pub fn id(&self) -> Id {
        self.id
    }
    pub fn mode(&self) -> NativeMode {
        self.mode
    }
    pub fn draft(&self) -> &NativeTurnDraft {
        &self.draft
    }
    /// A typed HTTP upgrade challenge is only possible before any native
    /// session event. Do not reinterpret accepted or terminal evidence.
    pub(crate) fn matches_initial_record(&self, row: &NativeRecord) -> bool {
        row.id == self.id
            && row.matches(self.draft.target())
            && row.mode == self.mode
            && self
                .draft
                .matches_literal(&row.model, &row.effort, &row.prompt)
            && row.created_at_ms == self.created_at_ms
            && row.updated_at_ms == self.created_at_ms
            && row.state == NativeState::Claimed
            && row.remote_turn_id.is_none()
            && row.interrupt == InterruptProgress::None
            && row.messages.is_empty()
            && row.tools.is_empty()
    }
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeJournal {
    records: Vec<NativeRecord>,
}
impl std::fmt::Debug for NativeJournal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeJournal")
            .field("records", &self.records.len())
            .finish()
    }
}
impl NativeJournal {
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }
    pub fn records(&self) -> &[NativeRecord] {
        &self.records
    }
    pub fn get(&self, id: Id) -> Result<&NativeRecord> {
        self.records
            .iter()
            .find(|r| r.id == id)
            .ok_or(Error::NotFound)
    }
    pub fn active_account(&self, id: Id) -> bool {
        self.records
            .iter()
            .any(|r| r.account == id && r.state.active())
    }
    pub fn validate(&self) -> Result<()> {
        if self.records.len() > MAX_NATIVE_RECORDS {
            return Err(Error::Limit);
        }
        let mut ids = BTreeSet::new();
        let mut active = BTreeSet::new();
        let mut turns = BTreeSet::new();
        for r in &self.records {
            r.validate()?;
            if !ids.insert(r.id)
                || (r.state.active() && !active.insert(r.account))
                || r.remote_turn_id
                    .as_ref()
                    .is_some_and(|t| !turns.insert((r.account, &r.thread, t)))
            {
                return Err(Error::Conflict);
            }
        }
        // Bound actual serialized workspace contribution, including JSON
        // escaping. No secrets, credentials, or arbitrary wire payloads.
        // Count compact JSON bytes without allocating a second private copy.
        struct Counter(usize);
        impl std::io::Write for Counter {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0 = self
                    .0
                    .checked_add(bytes.len())
                    .ok_or(std::io::Error::other("journal size"))?;
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut counter = Counter(0);
        serde_json::to_writer(&mut counter, self).map_err(|_| Error::Local)?;
        if counter.0 > MAX_NATIVE_JOURNAL_BYTES {
            return Err(Error::Limit);
        }
        Ok(())
    }
    /// Create a new reviewed turn, never replay an old record. Work on a
    /// clone and persist before dispatch. Thread ID is explicit, native only.
    #[allow(clippy::too_many_arguments)] // exact reviewed scope and parameters, no implicit defaults
    pub fn claim(
        &mut self,
        account: &Account,
        thread: &str,
        mode: NativeMode,
        model: &str,
        effort: &str,
        prompt: &str,
        now: u64,
    ) -> Result<NativeClaim> {
        account.validate()?;
        if self.records.len() >= MAX_NATIVE_RECORDS {
            return Err(Error::Limit);
        }
        if self.active_account(account.id) {
            return Err(Error::Conflict);
        }
        let target = NativeThreadTarget::new(account, thread)?;
        let draft = NativeTurnDraft::new(target, model, effort, prompt)?;
        let mut next = self.clone();
        let id = Id::new_v4();
        next.records.push(NativeRecord {
            id,
            account: account.id,
            thread: thread.into(),
            mode,
            model: model.into(),
            effort: effort.into(),
            prompt: prompt.into(),
            created_at_ms: now,
            updated_at_ms: now,
            state: NativeState::Claimed,
            remote_turn_id: None,
            interrupt: InterruptProgress::None,
            messages: vec![],
            tools: vec![],
        });
        next.validate()?;
        *self = next;
        Ok(NativeClaim {
            id,
            mode,
            draft,
            created_at_ms: now,
        })
    }
    /// Process events only in the exact bound adapter callback: the transport
    /// scopes item events to its accepted native turn on one socket. Since
    /// item events do not carry a target, callers must supply their original
    /// local claim ID and its native target, never infer either from selection.
    /// Persist each returned candidate before publishing it to a UI.
    pub fn event(
        &mut self,
        id: Id,
        target: &NativeThreadTarget,
        event: NativeTurnEvent,
        now: u64,
    ) -> Result<()> {
        let mut next = self.clone();
        let r = next
            .records
            .iter_mut()
            .find(|r| r.id == id)
            .ok_or(Error::NotFound)?;
        if !r.matches(target) || !r.state.active() {
            return Err(Error::Conflict);
        }
        match event {
            NativeTurnEvent::Accepted { turn_id } => {
                if r.state != NativeState::Claimed || !valid_id(&turn_id) {
                    return Err(Error::Conflict);
                }
                r.remote_turn_id = Some(turn_id);
                r.state = NativeState::Accepted;
            }
            NativeTurnEvent::Message(m) => {
                if r.state != NativeState::Accepted {
                    return Err(Error::Conflict);
                }
                if let Some(prior) = r.messages.iter_mut().find(|p| p.item_id == m.item_id) {
                    if !m.text.starts_with(&prior.text) {
                        return Err(Error::Conflict);
                    }
                    *prior = m.into();
                } else {
                    r.messages.push(m.into());
                }
            }
            NativeTurnEvent::Tool(t) => {
                if r.state != NativeState::Accepted {
                    return Err(Error::Conflict);
                }
                if let Some(prior) = r.tools.iter_mut().find(|p| p.item_id == t.item_id) {
                    if prior.name != t.name || (prior.completed && !t.completed) {
                        return Err(Error::Conflict);
                    }
                    *prior = t.into();
                } else {
                    r.tools.push(t.into());
                }
            }
            NativeTurnEvent::InterruptStatus { turn_id, status } => {
                if r.state != NativeState::Accepted || r.remote_turn_id.as_deref() != Some(&turn_id)
                {
                    return Err(Error::Conflict);
                }
                match (r.interrupt, status) {
                    (InterruptProgress::None, NativeInterruptStatus::RequestSent) => {
                        r.interrupt = InterruptProgress::RequestSent
                    }
                    (InterruptProgress::RequestSent, NativeInterruptStatus::Acknowledged) => {
                        r.interrupt = InterruptProgress::Acknowledged
                    }
                    (
                        InterruptProgress::RequestSent | InterruptProgress::Acknowledged,
                        NativeInterruptStatus::ConfirmedInterrupted,
                    ) => {
                        r.interrupt = InterruptProgress::ConfirmedInterrupted;
                        r.state = NativeState::Interrupted;
                    }
                    (
                        InterruptProgress::RequestSent | InterruptProgress::Acknowledged,
                        NativeInterruptStatus::RemoteCompleted,
                    ) => {
                        r.interrupt = InterruptProgress::RemoteCompleted;
                        r.state = NativeState::RemoteCompletedWithoutResult;
                    }
                    (
                        InterruptProgress::RequestSent | InterruptProgress::Acknowledged,
                        NativeInterruptStatus::RemoteFailed,
                    ) => {
                        r.interrupt = InterruptProgress::RemoteFailed;
                        r.state = NativeState::RemoteFailed;
                    }
                    _ => return Err(Error::Conflict),
                }
            }
        }
        r.updated_at_ms = r.updated_at_ms.max(now);
        next.validate()?;
        *self = next;
        Ok(())
    }
    /// Only an exact successful final observation establishes completion.
    /// All unclassified errors remain unknown; an interrupt acknowledgement
    /// does not prove cancellation. Explicit terminal interrupt events are
    /// preserved when the adapter subsequently returns Error::Cancelled.
    pub fn finish(
        &mut self,
        id: Id,
        target: &NativeThreadTarget,
        result: Result<NativeTurnObservation>,
        now: u64,
    ) -> Result<()> {
        let mut next = self.clone();
        let r = next
            .records
            .iter_mut()
            .find(|r| r.id == id)
            .ok_or(Error::NotFound)?;
        if !r.matches(target) {
            return Err(Error::Conflict);
        }
        if !r.state.active() {
            if matches!(
                r.state,
                NativeState::Interrupted
                    | NativeState::RemoteCompletedWithoutResult
                    | NativeState::RemoteFailed
            ) && matches!(result, Err(Error::Cancelled))
            {
                return Ok(());
            }
            return Err(Error::Conflict);
        }
        match result {
            Ok(out) => {
                if r.state != NativeState::Accepted
                    || r.interrupt != InterruptProgress::None
                    || !r.matches(&out.target)
                    || r.remote_turn_id.as_deref() != Some(&out.turn_id)
                {
                    return Err(Error::Conflict);
                }
                let messages: Vec<_> = out.messages.into_iter().map(JournalMessage::from).collect();
                let tools: Vec<_> = out.tools.into_iter().map(JournalTool::from).collect();
                validate_items(&messages, &tools)?;
                if r.messages.iter().any(|p| {
                    !messages
                        .iter()
                        .any(|m| m.item_id == p.item_id && m.text.starts_with(&p.text))
                }) || r.tools.iter().any(|p| {
                    !tools.iter().any(|t| {
                        t.item_id == p.item_id && t.name == p.name && (!p.completed || t.completed)
                    })
                }) {
                    return Err(Error::Conflict);
                }
                r.messages = messages;
                r.tools = tools;
                r.state = NativeState::Completed;
            }
            Err(_) => r.state = NativeState::Unknown,
        }
        r.updated_at_ms = r.updated_at_ms.max(now);
        next.validate()?;
        *self = next;
        Ok(())
    }
    /// Restart recovery consumes every interrupted local claim without
    /// generating any dispatcher or assuming server-side interruption.
    pub fn recover_after_restart(&mut self, now: u64) {
        for r in &mut self.records {
            if r.state.active() {
                r.state = NativeState::Unknown;
                r.updated_at_ms = r.updated_at_ms.max(now);
            }
        }
    }
    /// Explicit deletion of terminal local evidence only. No server action.
    fn remove(&mut self, id: Id) -> Result<()> {
        let index = self
            .records
            .iter()
            .position(|r| r.id == id)
            .ok_or(Error::NotFound)?;
        if self.records[index].state.active() {
            return Err(Error::Conflict);
        }
        self.records.remove(index);
        Ok(())
    }
}

impl crate::Snapshot {
    /// Explicit local deletion of terminal evidence for an exact nonarchived
    /// direct Dot account. The bare NativeJournal does not own lifecycle state;
    /// callers must go through this state-scoped mutation boundary.
    pub fn remove_native_journal_record(&mut self, account: Id, record: Id) -> Result<()> {
        self.require_active_lifecycle(account)?;
        self.require_direct_owner(account)?;
        let current = self.account(account)?;
        if current.provider != crate::Provider::Dot {
            return Err(Error::Unsupported);
        }
        self.require_no_archived_alias(current)?;
        if self.native_journal.get(record)?.account() != account {
            return Err(Error::Conflict);
        }
        self.native_journal.remove(record)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Provider;

    fn account() -> Account {
        let mut a = Account::new(
            "fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            Provider::Dot.default_model(),
        )
        .unwrap();
        a.remote_profile = Some("profile".into());
        a.remote_room = Some("room".into());
        a
    }
    fn claim(j: &mut NativeJournal, a: &Account, thread: &str) -> NativeClaim {
        j.claim(
            a,
            thread,
            NativeMode::ExistingThread,
            "mock-model",
            "medium",
            "fixture prompt",
            10,
        )
        .unwrap()
    }
    fn accepted(turn_id: &str) -> NativeTurnEvent {
        NativeTurnEvent::Accepted {
            turn_id: turn_id.into(),
        }
    }
    fn message(id: &str, text: &str) -> NativeTurnEvent {
        NativeTurnEvent::Message(NativeMessageObservation {
            item_id: id.into(),
            text: text.into(),
        })
    }
    fn tool(id: &str, completed: bool) -> NativeTurnEvent {
        NativeTurnEvent::Tool(NativeToolObservation {
            item_id: id.into(),
            name: "fixture-tool".into(),
            completed,
        })
    }
    fn interrupt(turn_id: &str, status: NativeInterruptStatus) -> NativeTurnEvent {
        NativeTurnEvent::InterruptStatus {
            turn_id: turn_id.into(),
            status,
        }
    }

    #[test]
    fn durable_claim_acceptance_and_exact_completed_reply_are_distinct() {
        let a = account();
        let mut j = NativeJournal::default();
        assert!(
            j.claim(
                &a,
                "room",
                NativeMode::ExistingThread,
                "m",
                "medium",
                "prompt",
                0
            )
            .is_err()
        );
        assert!(
            j.claim(
                &a,
                "profile",
                NativeMode::ExistingThread,
                "m",
                "medium",
                "prompt",
                0
            )
            .is_err()
        );
        let c = claim(&mut j, &a, "native-thread");
        let id = c.id();
        let target = c.draft().target();
        assert_eq!(j.get(id).unwrap().state(), NativeState::Claimed);
        assert!(j.active_account(a.id));
        assert!(
            j.claim(
                &a,
                "another-native",
                NativeMode::ExplicitResume,
                "m",
                "low",
                "text",
                20
            )
            .is_err()
        );
        assert!(j.remove(id).is_err());
        assert!(j.event(id, target, message("m", "early"), 11).is_err());
        let wrong = NativeThreadTarget::new(&a, "wrong-thread").unwrap();
        assert!(j.event(id, &wrong, accepted("turn"), 11).is_err());
        let other = account();
        let other = NativeThreadTarget::new(&other, "native-thread").unwrap();
        assert!(j.event(id, &other, accepted("turn"), 11).is_err());
        j.event(id, target, accepted("turn"), 11).unwrap();
        assert_eq!(j.get(id).unwrap().state(), NativeState::Accepted);
        assert!(j.get(id).unwrap().messages().is_empty());
        assert!(j.event(id, target, accepted("other-turn"), 11).is_err());
        j.event(id, target, message("m", "part"), 12).unwrap();
        j.event(id, target, tool("t", false), 13).unwrap();
        let before = serde_json::to_value(&j).unwrap();
        assert!(j.event(id, target, message("m", "changed"), 14).is_err());
        assert!(j.event(id, target, tool("m", true), 14).is_err());
        assert_eq!(serde_json::to_value(&j).unwrap(), before);
        let result = |turn: &str, text: &str| NativeTurnObservation {
            target: target.clone(),
            turn_id: turn.into(),
            messages: vec![NativeMessageObservation {
                item_id: "m".into(),
                text: text.into(),
            }],
            tools: vec![NativeToolObservation {
                item_id: "t".into(),
                name: "fixture-tool".into(),
                completed: true,
            }],
        };
        assert!(
            j.finish(id, target, Ok(result("wrong-turn", "partial final")), 20)
                .is_err()
        );
        assert!(
            j.finish(id, target, Ok(result("turn", "changed")), 20)
                .is_err()
        );
        j.finish(id, target, Ok(result("turn", "partial final")), 20)
            .unwrap();
        assert_eq!(j.get(id).unwrap().state(), NativeState::Completed);
        assert_eq!(j.get(id).unwrap().messages()[0].text, "partial final");
        assert!(j.get(id).unwrap().tools()[0].completed);
        assert!(!j.active_account(a.id));
        assert!(j.finish(id, target, Err(Error::Transport), 21).is_err());
        let next = claim(&mut j, &a, "native-thread");
        assert!(
            j.event(next.id(), next.draft().target(), accepted("turn"), 30)
                .is_err()
        );
        assert_eq!(j.get(next.id()).unwrap().state(), NativeState::Claimed);
    }
    #[test]
    fn restart_and_ack_only_never_confirm_remote_cancellation_or_resend() {
        let a = account();
        let mut j = NativeJournal::default();
        let c = claim(&mut j, &a, "native");
        let target = c.draft().target();
        j.event(c.id(), target, accepted("turn"), 11).unwrap();
        j.event(c.id(), target, message("m", "partial"), 12)
            .unwrap();
        j.event(
            c.id(),
            target,
            interrupt("turn", NativeInterruptStatus::RequestSent),
            13,
        )
        .unwrap();
        j.event(
            c.id(),
            target,
            interrupt("turn", NativeInterruptStatus::Acknowledged),
            14,
        )
        .unwrap();
        let bytes = serde_json::to_vec(&j).unwrap();
        let mut restored: NativeJournal = serde_json::from_slice(&bytes).unwrap();
        restored.validate().unwrap();
        restored.recover_after_restart(20);
        assert_eq!(restored.get(c.id()).unwrap().state(), NativeState::Unknown);
        assert_eq!(
            restored.get(c.id()).unwrap().interrupt(),
            InterruptProgress::Acknowledged
        );
        assert_eq!(restored.get(c.id()).unwrap().remote_turn_id(), Some("turn"));
        assert_eq!(restored.get(c.id()).unwrap().messages()[0].text, "partial");
        assert!(!restored.active_account(a.id));
        assert!(
            restored
                .event(
                    c.id(),
                    target,
                    interrupt("turn", NativeInterruptStatus::ConfirmedInterrupted),
                    21
                )
                .is_err()
        );
        j.finish(c.id(), target, Err(Error::Cancelled), 15).unwrap();
        assert_eq!(j.get(c.id()).unwrap().state(), NativeState::Unknown);
        let fresh = claim(&mut restored, &a, "native");
        assert_ne!(fresh.id(), c.id());
        restored.recover_after_restart(22);
        assert_eq!(
            restored.get(fresh.id()).unwrap().state(),
            NativeState::Unknown
        );
        assert!(restored.get(fresh.id()).unwrap().remote_turn_id().is_none());
    }
    #[test]
    fn only_exact_terminal_interrupt_evidence_changes_certainty() {
        for (status, expected) in [
            (
                NativeInterruptStatus::ConfirmedInterrupted,
                NativeState::Interrupted,
            ),
            (
                NativeInterruptStatus::RemoteCompleted,
                NativeState::RemoteCompletedWithoutResult,
            ),
            (
                NativeInterruptStatus::RemoteFailed,
                NativeState::RemoteFailed,
            ),
        ] {
            let a = account();
            let mut j = NativeJournal::default();
            let c = claim(&mut j, &a, "native");
            let t = c.draft().target();
            j.event(c.id(), t, accepted("turn"), 11).unwrap();
            assert!(j.event(c.id(), t, interrupt("turn", status), 12).is_err());
            j.event(
                c.id(),
                t,
                interrupt("turn", NativeInterruptStatus::RequestSent),
                12,
            )
            .unwrap();
            assert!(
                j.event(c.id(), t, interrupt("foreign", status), 13)
                    .is_err()
            );
            j.event(c.id(), t, interrupt("turn", status), 13).unwrap();
            j.finish(c.id(), t, Err(Error::Cancelled), 14).unwrap();
            assert_eq!(j.get(c.id()).unwrap().state(), expected);
            j.recover_after_restart(20);
            assert_eq!(j.get(c.id()).unwrap().state(), expected);
            j.remove(c.id()).unwrap();
            assert!(j.is_empty());
        }
    }
    #[test]
    fn malformed_persistence_bounds_and_proxy_routes_fail_closed() {
        let mut a = account();
        a.proxy = Some("http://127.0.0.1:1".into());
        let mut j = NativeJournal::default();
        assert!(
            j.claim(
                &a,
                "native",
                NativeMode::ExistingThread,
                "m",
                "medium",
                "prompt",
                0
            )
            .is_err()
        );
        a.proxy = None;
        let c = claim(&mut j, &a, "native");
        let t = c.draft().target();
        j.event(c.id(), t, accepted("turn"), 11).unwrap();
        assert!(
            j.event(c.id(), t, message("m", &"x".repeat(MAX_TEXT + 1)), 12)
                .is_err()
        );
        assert_eq!(j.get(c.id()).unwrap().messages().len(), 0);
        let value = serde_json::to_value(&j).unwrap();
        for (field, replacement) in [
            ("remote_turn_id", serde_json::Value::Null),
            ("state", serde_json::json!("completed")),
            ("thread", serde_json::json!("../x")),
            ("updated_at_ms", serde_json::json!(1)),
        ] {
            // A completed state with a turn ID and empty final list is valid;
            // corrupt the state to interrupted, which requires exact evidence.
            let mut corrupt = value.clone();
            corrupt["records"][0][field] = if field == "state" {
                serde_json::json!("interrupted")
            } else {
                replacement
            };
            let bad: NativeJournal = serde_json::from_value(corrupt).unwrap();
            assert!(bad.validate().is_err(), "{field}");
        }
        let mut corrupt = value;
        let duplicate = corrupt["records"][0].clone();
        corrupt["records"].as_array_mut().unwrap().push(duplicate);
        let bad: NativeJournal = serde_json::from_value(corrupt).unwrap();
        assert!(bad.validate().is_err());
    }
}
