//! Persistent, locally clocked prompt schedules, adapted from the claim-before-
//! dispatch design in BotArk schedules (MIT). No unattended provider login.
use crate::{
    Account, Credentials, Delivery, Error, Id, Message, Provider, Result, Role, SendOutcome,
    Snapshot, Store,
    active_route::{RouteUse, WorkerRoutePin},
    schedule_cron::CronRule,
    schedule_once::AbsoluteOnce,
    schedule_zone::ZonedCalendarRule,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, atomic::AtomicBool},
};
use uuid::Uuid;

pub const MAX_SCHEDULES: usize = 200;
const HISTORY_LIMIT: usize = 50;
const MINUTE: u64 = 60_000;
const DAY: u64 = 24 * 60 * MINUTE;
const WEEK: u64 = 7 * DAY;
const MAX_MINUTES: u32 = 525_600;
const GRACE: u64 = MINUTE;

/// Read-only source attribution of the exact retained local scheduled claim,
/// not evidence of remote acceptance, reply, or a future enabled schedule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirectRunProvenance {
    Scheduled,
    Manual,
}
impl DirectRunProvenance {
    pub fn label(self) -> &'static str {
        match self {
            Self::Scheduled => "Scheduled",
            Self::Manual => "Manual schedule run",
        }
    }
}

/// Cheap historical ledger shape: no recurrence solving, TZif/cron resolution,
/// clock, current prompt comparison, file, or transport. The Store already
/// validates the schedule's full recurrence on load and mutation. Recheck
/// the relevant bounded historical record shape for passive UI projection.
fn provenance_history_valid(schedule: &Schedule) -> bool {
    let mut ids = BTreeSet::new();
    let mut previous = None;
    let mut pending = 0usize;
    let mut active_history = false;
    for run in &schedule.history {
        if run.id.is_nil()
            || !ids.insert(run.id)
            || previous.is_some_and(|slot| slot >= run.slot_ms)
            || (run.outcome == Outcome::Claimed) != run.finished_ms.is_none()
            || run
                .finished_ms
                .is_some_and(|finished| finished < run.slot_ms)
            || run.decision_at_ms.is_some_and(|decision| {
                decision < run.slot_ms
                    || (run.manual && decision != run.slot_ms)
                    || (matches!(
                        run.outcome,
                        Outcome::Missed
                            | Outcome::Busy
                            | Outcome::MissingCredential
                            | Outcome::TargetChanged
                    ) && run.finished_ms != Some(decision))
            })
            || (run.archived_rule.is_some()
                && (active_history || !schedule.is_recurring() || run.outcome == Outcome::Claimed))
            || (schedule.absolute_once.is_some() && run.manual)
        {
            return false;
        }
        if run.archived_rule.is_none() {
            active_history = true;
        }
        previous = Some(run.slot_ms);
        pending += usize::from(run.outcome == Outcome::Claimed);
    }
    pending <= 1
        && !schedule
            .next_at_ms
            .is_some_and(|next| previous.is_some_and(|slot| next <= slot))
}

fn claim_provenance(run: &Run, row: &Message) -> Option<DirectRunProvenance> {
    // Every actual timed/manual local claim uses the same UUID for Run and
    // Message, and records decision_at_ms. Legacy missing decision evidence
    // does not earn a newly invented trigger classification.
    run.decision_at_ms?;
    let expected = match run.outcome {
        Outcome::Claimed => Delivery::Sending,
        Outcome::Accepted => Delivery::Accepted,
        Outcome::Failed => Delivery::Failed,
        Outcome::Unknown => Delivery::Unknown,
        Outcome::Missed | Outcome::Busy | Outcome::MissingCredential | Outcome::TargetChanged => {
            return None;
        }
    };
    if row.id != run.id
        || row.role != Role::User
        || row.member.is_some()
        || row.delivery != expected
        || row.text.trim().is_empty()
        || row.text == crate::export::REMOTE_DELETED_NOTICE
        || row.final_deliverable
        || row.image.is_some()
        || row.dot_image_approval.is_some()
        || row.dot_file_upload.is_some()
        || row.dot_reply_send.is_some()
        || !row.dot_attachments.is_empty()
        || (row.delivery != Delivery::Accepted && row.remote_id.is_some())
        || row
            .remote_id
            .as_deref()
            .is_some_and(|id| !crate::dot::valid_id(id))
    {
        return None;
    }
    Some(if run.manual {
        DirectRunProvenance::Manual
    } else {
        DirectRunProvenance::Scheduled
    })
}

/// Exact current Direct Dot row attribution. Bounded global run identity
/// counts include unrelated schedules and non-message runs. Row IDs are
/// unique within this exact current Direct conversation. No guessed
/// associations by caption, adjacency, date, prompt, or current recurrence.
/// Labels disappear if the supporting ledger was deleted or trimmed.
pub fn direct_run_provenance(state: &Snapshot, id: Id) -> BTreeMap<Id, DirectRunProvenance> {
    let Ok(active) = state.active_account(id, RouteUse::Direct) else {
        return BTreeMap::new();
    };
    let account = active.account();
    if account.provider != Provider::Dot
        || account
            .remote_profile
            .as_deref()
            .is_none_or(|p| !crate::dot::valid_id(p))
        || account
            .remote_room
            .as_deref()
            .is_none_or(|r| !crate::dot::valid_id(r))
        || state
            .accounts
            .iter()
            .any(|other| crate::room_dispatch_fence::dot_alias(account, other))
        || state.schedules.len() > MAX_SCHEDULES
        || !state
            .schedules
            .iter()
            .any(|job| job.target == *account && !job.history.is_empty())
        || state
            .schedules
            .iter()
            .any(|job| job.history.len() > HISTORY_LIMIT)
    {
        return BTreeMap::new();
    }
    let Some(conversation) = state.conversations.get(&id) else {
        return BTreeMap::new();
    };
    if conversation.account != id || conversation.messages.len() > 10_000 {
        return BTreeMap::new();
    }

    let mut schedule_counts = BTreeMap::new();
    let mut run_counts = BTreeMap::new();
    for job in &state.schedules {
        let count = schedule_counts.entry(job.id).or_insert(0u8);
        *count = (*count + 1).min(2);
        for run in &job.history {
            let count = run_counts.entry(run.id).or_insert(0u8);
            *count = (*count + 1).min(2);
        }
    }
    let runs: BTreeMap<_, _> = state
        .schedules
        .iter()
        .filter(|job| {
            job.target == *account
                && !job.id.is_nil()
                && schedule_counts.get(&job.id) == Some(&1)
                && provenance_history_valid(job)
        })
        .flat_map(|job| {
            job.history
                .iter()
                .filter(|run| run_counts.get(&run.id) == Some(&1))
        })
        .map(|run| (run.id, run))
        .collect();
    if runs.is_empty() {
        return BTreeMap::new();
    }

    let deleted = state.dot_direct_deletion_index(id);
    let mut seen = BTreeSet::new();
    let mut labels = BTreeMap::new();
    for row in &conversation.messages {
        let Some(run) = runs.get(&row.id) else {
            continue;
        };
        if !seen.insert(row.id) {
            labels.remove(&row.id);
            continue;
        }
        if row
            .remote_id
            .as_deref()
            .is_some_and(|remote| deleted.contains(remote))
        {
            continue;
        }
        if let Some(label) = claim_provenance(run, row) {
            labels.insert(row.id, label);
        }
    }
    labels
}

/// Explicit authoring units for the existing relative repeat-minute field.
/// This converts a period only; it does not pick a first slot or epoch phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntervalUnit {
    Minutes,
    Hours,
}

/// Convert a bounded whole-number amount to canonical repeat minutes.
/// No implicit units, rounding, whitespace or signed/fractional input.
pub fn interval_minutes(amount: &str, unit: IntervalUnit) -> Result<u32> {
    if amount.is_empty() || amount.len() > 6 || !amount.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::Invalid("whole interval amount"));
    }
    let amount: u32 = amount
        .parse()
        .map_err(|_| Error::Invalid("interval amount"))?;
    let multiplier = match unit {
        IntervalUnit::Minutes => 1,
        IntervalUnit::Hours => 60,
    };
    amount
        .checked_mul(multiplier)
        .filter(|minutes| (1..=MAX_MINUTES).contains(minutes))
        .ok_or(Error::Invalid("interval amount out of range"))
}

fn is_false(v: &bool) -> bool {
    !*v
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Claimed,
    Accepted,
    Failed,
    Unknown,
    Missed,
    Busy,
    MissingCredential,
    TargetChanged,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    pub id: Id,
    pub slot_ms: u64,
    /// Actual local claim/skip decision time from the scheduler's now
    /// input. This is not a remote send, acceptance or reply timestamp.
    /// Legacy records lack this observation; do not infer it from slot
    /// or finish times.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision_at_ms: Option<u64>,
    pub finished_ms: Option<u64>,
    pub outcome: Outcome,
    #[serde(default, skip_serializing_if = "is_false")]
    pub manual: bool,
    /// Present only after this terminal run's recurrence was replaced.
    /// It describes historical cadence, not the prompt or credentials.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived_rule: Option<ArchivedRecurrence>,
}
impl Run {
    /// For timed runs this is the planned canonical slot, not an invented
    /// actual firing time. Manual runs retain their recorded trigger instant.
    pub fn history_slot_label(&self) -> String {
        format!(
            "{:?} • {}: {}",
            self.outcome,
            if self.manual {
                "Manual run"
            } else {
                "Scheduled slot"
            },
            slot_label(self.slot_ms),
        )
    }
    pub fn history_decision_label(&self) -> String {
        self.decision_at_ms.map_or_else(
            || "Local decision time not recorded".into(),
            |ms| format!("Local decision: {}", slot_label(ms)),
        )
    }
    pub fn history_finished_label(&self) -> String {
        self.finished_ms.map_or_else(
            || "Finish not recorded".into(),
            |ms| format!("Finished: {}", slot_label(ms)),
        )
    }
    pub fn archived_recurrence_label(&self) -> Option<String> {
        self.archived_rule.as_ref().map(ArchivedRecurrence::label)
    }
}
/// UTC is intentional: no locale/DST assumptions or secret-dependent timezone
/// lookup. A calendar rule is different from an interval measured from "now".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Weekday {
    Mon,
    Tue,
    Wed,
    Thu,
    Fri,
    Sat,
    Sun,
}
impl Weekday {
    fn index(self) -> u64 {
        match self {
            Self::Mon => 0,
            Self::Tue => 1,
            Self::Wed => 2,
            Self::Thu => 3,
            Self::Fri => 4,
            Self::Sat => 5,
            Self::Sun => 6,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Mon => "Mon",
            Self::Tue => "Tue",
            Self::Wed => "Wed",
            Self::Thu => "Thu",
            Self::Fri => "Fri",
            Self::Sat => "Sat",
            Self::Sun => "Sun",
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CalendarRule {
    DailyUtc {
        hour: u8,
        minute: u8,
    },
    /// BotArk's weekdays preset, explicitly restricted to UTC in Conclave.
    WeekdaysUtc {
        hour: u8,
        minute: u8,
    },
    WeeklyUtc {
        weekday: Weekday,
        hour: u8,
        minute: u8,
    },
}
impl CalendarRule {
    /// Explicit formats for CLI/GUI: daily@HH:MMZ, weekdays@HH:MMZ,
    /// or weekly@mon@HH:MMZ. UTC is mandatory to avoid ambient timezone/DST.
    pub fn parse_utc(raw: &str) -> Result<Self> {
        let invalid =
            || Error::Invalid("calendar rule (daily@HH:MMZ, weekdays@HH:MMZ or weekly@mon@HH:MMZ)");
        let (kind, clock) = raw.rsplit_once('@').ok_or_else(invalid)?;
        let clock = clock.as_bytes();
        if clock.len() != 6
            || clock[2] != b':'
            || clock[5] != b'Z'
            || ![clock[0], clock[1], clock[3], clock[4]]
                .iter()
                .all(u8::is_ascii_digit)
        {
            return Err(invalid());
        }
        let hour = (clock[0] - b'0') * 10 + clock[1] - b'0';
        let minute = (clock[3] - b'0') * 10 + clock[4] - b'0';
        let rule = match kind {
            "daily" => Self::DailyUtc { hour, minute },
            "weekdays" => Self::WeekdaysUtc { hour, minute },
            _ => {
                let weekday = match kind.strip_prefix("weekly@").ok_or_else(invalid)? {
                    "mon" => Weekday::Mon,
                    "tue" => Weekday::Tue,
                    "wed" => Weekday::Wed,
                    "thu" => Weekday::Thu,
                    "fri" => Weekday::Fri,
                    "sat" => Weekday::Sat,
                    "sun" => Weekday::Sun,
                    _ => return Err(invalid()),
                };
                Self::WeeklyUtc {
                    weekday,
                    hour,
                    minute,
                }
            }
        };
        rule.validate()?;
        Ok(rule)
    }
    fn clock(self) -> (u8, u8) {
        match self {
            Self::DailyUtc { hour, minute }
            | Self::WeekdaysUtc { hour, minute }
            | Self::WeeklyUtc { hour, minute, .. } => (hour, minute),
        }
    }
    fn validate(self) -> Result<()> {
        let (hour, minute) = self.clock();
        if hour >= 24 || minute >= 60 {
            return Err(Error::Invalid("UTC schedule time"));
        }
        Ok(())
    }
    fn clock_offset(self) -> u64 {
        let (hour, minute) = self.clock();
        (u64::from(hour) * 60 + u64::from(minute)) * MINUTE
    }
    /// Fixed period and offset since the Unix epoch (a Thursday).
    /// Weekdays deliberately do not have a uniform period.
    fn alignment(self) -> Option<(u64, u64)> {
        match self {
            Self::DailyUtc { .. } => Some((DAY, self.clock_offset())),
            Self::WeeklyUtc { weekday, .. } => Some((
                WEEK,
                (weekday.index() + 7 - 3) % 7 * DAY + self.clock_offset(),
            )),
            Self::WeekdaysUtc { .. } => None,
        }
    }
    fn weekday_index(day: u64) -> u64 {
        // Mon=0, Sun=6. The Unix epoch was Thu=3.
        (day % 7 + 3) % 7
    }
    fn aligned(self, slot: u64) -> bool {
        if let Some((period, offset)) = self.alignment() {
            slot % period == offset
        } else {
            slot % DAY == self.clock_offset() && Self::weekday_index(slot / DAY) < 5
        }
    }
    /// Never returns the current instant, even at an exact boundary.
    /// Weekdays seek the next Mon–Fri slot in constant time (no backlog or
    /// unbounded iteration across elapsed calendar days).
    pub fn next_after(self, now: u64) -> Result<u64> {
        self.validate()?;
        let delta = if let Some((period, offset)) = self.alignment() {
            let rem = now % period;
            if offset > rem {
                offset - rem
            } else {
                period - (rem - offset)
            }
        } else {
            let offset = self.clock_offset();
            let day = now / DAY;
            let rem = now % DAY;
            if Self::weekday_index(day) < 5 && offset > rem {
                offset - rem
            } else {
                let tomorrow = Self::weekday_index(day + 1);
                let skip = match tomorrow {
                    5 => 2, // Saturday -> Monday
                    6 => 1, // Sunday -> Monday
                    _ => 0,
                };
                DAY - rem + skip * DAY + offset
            }
        };
        now.checked_add(delta).ok_or(Error::Limit)
    }
    pub fn label(self) -> String {
        match self {
            Self::DailyUtc { hour, minute } => format!("Daily {hour:02}:{minute:02} UTC"),
            Self::WeekdaysUtc { hour, minute } => {
                format!("Weekdays Mon–Fri {hour:02}:{minute:02} UTC")
            }
            Self::WeeklyUtc {
                weekday,
                hour,
                minute,
            } => format!("Weekly {} {hour:02}:{minute:02} UTC", weekday.label()),
        }
    }
}
/// Exact historical recurrence of a terminal run before a reviewed timing
/// replacement. Relative interval phase was not historically recorded;
/// the period is retained without claiming canonical interval alignment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "rule",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum ArchivedRecurrence {
    Interval(u32),
    Calendar(CalendarRule),
    Zoned(ZonedCalendarRule),
    Cron(CronRule),
}
impl ArchivedRecurrence {
    pub fn label(&self) -> String {
        match self {
            Self::Interval(n) => format!("Every {n} min"),
            Self::Calendar(rule) => rule.label(),
            Self::Zoned(rule) => rule.label(),
            Self::Cron(rule) => rule.label(),
        }
    }
    fn validate_slots(&self, mut slots: impl Iterator<Item = u64>) -> Result<()> {
        match self {
            Self::Interval(n) => {
                if !(1..=MAX_MINUTES).contains(n) {
                    return Err(Error::Invalid("archived schedule interval"));
                }
            }
            Self::Calendar(rule) => {
                rule.validate()?;
                if slots.any(|slot| !rule.aligned(slot)) {
                    return Err(Error::Conflict);
                }
            }
            Self::Zoned(rule) => rule.validate_slots(slots)?,
            Self::Cron(rule) => rule.validate_slots(slots)?,
        }
        Ok(())
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Schedule {
    pub id: Id,
    pub name: String,
    /// Pin the exact provider, route, model and remote selection. No secret.
    pub target: Account,
    pub prompt: String,
    pub repeat_minutes: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calendar: Option<CalendarRule>,
    /// Separate backward-compatible IANA recurrence. Exactly one of
    /// repeat_minutes, calendar, zoned_calendar may be present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zoned_calendar: Option<ZonedCalendarRule>,
    /// Original absolute one-time instant remains recorded when paused or
    /// consumed; legacy relative once has no such fixed instant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub absolute_once: Option<AbsoluteOnce>,
    /// Bounded five-field cron with explicit pinned IANA zone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cron: Option<CronRule>,
    pub next_at_ms: Option<u64>,
    pub history: Vec<Run>,
}
pub fn can_schedule(a: &Account) -> bool {
    match a.provider {
        Provider::Hermes => a.hermes_session.is_none(),
        Provider::Dot => a.remote_room.is_some() && a.remote_profile.is_some(),
        Provider::Hark => a.hark_project.is_some(),
        Provider::GrokBot => a.grok_agent.is_some(),
        Provider::GeminiApi
        | Provider::GrokApi
        | Provider::OpenAiCompatible
        | Provider::Qwen
        | Provider::Doubao => true,
        _ => false,
    }
}
impl Schedule {
    pub fn new(
        target: Account,
        name: &str,
        prompt: &str,
        now: u64,
        delay: u32,
        repeat_minutes: Option<u32>,
    ) -> Result<Self> {
        if !(1..=MAX_MINUTES).contains(&delay) {
            return Err(Error::Invalid("schedule delay"));
        }
        let next_at_ms = now
            .checked_add(u64::from(delay) * MINUTE)
            .ok_or(Error::Limit)?;
        let schedule = Self {
            id: Uuid::new_v4(),
            name: name.trim().into(),
            target,
            prompt: prompt.trim().into(),
            repeat_minutes,
            calendar: None,
            zoned_calendar: None,
            absolute_once: None,
            cron: None,
            next_at_ms: Some(next_at_ms),
            history: vec![],
        };
        schedule.validate()?;
        Ok(schedule)
    }
    pub fn new_calendar(
        target: Account,
        name: &str,
        prompt: &str,
        now: u64,
        calendar: CalendarRule,
    ) -> Result<Self> {
        let schedule = Self {
            id: Uuid::new_v4(),
            name: name.trim().into(),
            target,
            prompt: prompt.trim().into(),
            repeat_minutes: None,
            calendar: Some(calendar),
            zoned_calendar: None,
            absolute_once: None,
            cron: None,
            next_at_ms: Some(calendar.next_after(now)?),
            history: vec![],
        };
        schedule.validate()?;
        Ok(schedule)
    }
    pub fn new_zoned_calendar(
        target: Account,
        name: &str,
        prompt: &str,
        now: u64,
        calendar: ZonedCalendarRule,
    ) -> Result<Self> {
        let next = calendar.next_after(now)?;
        let schedule = Self {
            id: Uuid::new_v4(),
            name: name.trim().into(),
            target,
            prompt: prompt.trim().into(),
            repeat_minutes: None,
            calendar: None,
            zoned_calendar: Some(calendar),
            absolute_once: None,
            cron: None,
            next_at_ms: Some(next),
            history: vec![],
        };
        schedule.validate()?;
        Ok(schedule)
    }
    pub fn new_absolute_once(
        target: Account,
        name: &str,
        prompt: &str,
        now: u64,
        instant: AbsoluteOnce,
    ) -> Result<Self> {
        instant.validate()?;
        if instant.timestamp_ms() <= now {
            return Err(Error::Invalid("absolute once must be in the future"));
        }
        let schedule = Self {
            id: Uuid::new_v4(),
            name: name.trim().into(),
            target,
            prompt: prompt.trim().into(),
            repeat_minutes: None,
            calendar: None,
            zoned_calendar: None,
            absolute_once: Some(instant),
            cron: None,
            next_at_ms: Some(instant.timestamp_ms()),
            history: vec![],
        };
        schedule.validate()?;
        Ok(schedule)
    }
    pub fn new_cron(
        target: Account,
        name: &str,
        prompt: &str,
        now: u64,
        cron: CronRule,
    ) -> Result<Self> {
        let next = cron.next_after(now)?;
        let schedule = Self {
            id: Uuid::new_v4(),
            name: name.trim().into(),
            target,
            prompt: prompt.trim().into(),
            repeat_minutes: None,
            calendar: None,
            zoned_calendar: None,
            absolute_once: None,
            cron: Some(cron),
            next_at_ms: Some(next),
            history: vec![],
        };
        schedule.validate()?;
        Ok(schedule)
    }
    /// Unconsumed paused absolute once can be reauthorized only for the
    /// unchanged future instant; never rearm it by relative delay.
    pub fn can_resume_absolute(&self, now: u64) -> bool {
        self.absolute_once
            .is_some_and(|instant| instant.timestamp_ms() > now)
            && self.next_at_ms.is_none()
            && self.history.is_empty()
    }
    pub fn is_recurring(&self) -> bool {
        self.repeat_minutes.is_some()
            || self.calendar.is_some()
            || self.zoned_calendar.is_some()
            || self.cron.is_some()
    }
    /// Timing review may replace a paused, currently valid recurrence.
    /// A previously used schedule can only be changed recurring→recurring.
    /// Pending/consumed once cannot be converted or replayed.
    pub fn timing_edit_eligible(&self) -> bool {
        self.next_at_ms.is_none()
            && !self.pending()
            && self.calendar_available()
            && (self.history.is_empty() || self.is_recurring())
    }
    fn historical_recurrence(&self) -> Option<ArchivedRecurrence> {
        if let Some(rule) = &self.cron {
            Some(ArchivedRecurrence::Cron(rule.clone()))
        } else if let Some(rule) = &self.zoned_calendar {
            Some(ArchivedRecurrence::Zoned(rule.clone()))
        } else if let Some(rule) = self.calendar {
            Some(ArchivedRecurrence::Calendar(rule))
        } else {
            self.repeat_minutes.map(ArchivedRecurrence::Interval)
        }
    }
    /// A future bundled TZDB upgrade must not silently reauthorize an old
    /// civil rule. Retain local history; require a new explicit schedule.
    pub fn calendar_available(&self) -> bool {
        self.zoned_calendar
            .as_ref()
            .is_none_or(ZonedCalendarRule::database_current)
            && self.cron.as_ref().is_none_or(CronRule::database_current)
    }
    pub fn recurrence_label(&self) -> String {
        if let Some(instant) = self.absolute_once {
            format!("Once at {}", instant.label())
        } else if let Some(rule) = &self.cron {
            rule.label()
        } else if let Some(rule) = &self.zoned_calendar {
            rule.label()
        } else if let Some(rule) = self.calendar {
            rule.label()
        } else if let Some(n) = self.repeat_minutes {
            format!("Every {n} min")
        } else {
            "Once".into()
        }
    }
    /// Advance a recurring schedule past a floor, preserving a distant
    /// already-authorized slot. Calendar rules are not all fixed intervals
    /// (weekends are skipped). Overflow/exhaustion leaves no future slot.
    fn advance_past(&self, old_slot: u64, floor: u64) -> Option<u64> {
        if !self.is_recurring() || !self.calendar_available() {
            return None;
        }
        if old_slot > floor {
            return Some(old_slot);
        }
        if let Some(rule) = &self.cron {
            return rule.next_after(floor).ok();
        }
        if let Some(rule) = &self.zoned_calendar {
            return rule.next_after(floor).ok();
        }
        if let Some(rule) = self.calendar {
            return rule.next_after(floor).ok();
        }
        let period = u64::from(self.repeat_minutes?) * MINUTE;
        let steps = (floor - old_slot).checked_div(period)?.checked_add(1)?;
        steps
            .checked_mul(period)
            .and_then(|delta| old_slot.checked_add(delta))
    }
    pub fn validate(&self) -> Result<()> {
        self.target.validate()?;
        let modes = usize::from(self.repeat_minutes.is_some())
            + usize::from(self.calendar.is_some())
            + usize::from(self.zoned_calendar.is_some())
            + usize::from(self.absolute_once.is_some())
            + usize::from(self.cron.is_some());
        if modes > 1 {
            return Err(Error::Conflict);
        }
        // Bound and structurally validate the history before resolving any
        // civil slots. A malformed local snapshot can contain far more than
        // HISTORY_LIMIT within the store byte cap; TZif/cron verification must
        // never iterate those unbounded rows.
        if !can_schedule(&self.target)
            || self.name.is_empty()
            || self.name.len() > 120
            || self.name.chars().any(char::is_control)
            || self.prompt.is_empty()
            || self.prompt.len() > 8000
            || self
                .repeat_minutes
                .is_some_and(|n| !(1..=MAX_MINUTES).contains(&n))
            || self.history.len() > HISTORY_LIMIT
        {
            return Err(Error::Invalid("schedule"));
        }
        let mut ids = BTreeSet::new();
        let mut previous = None;
        let mut pending = 0;
        let mut active_history = false;
        for run in &self.history {
            if run.archived_rule.is_some() {
                if active_history || !self.is_recurring() || run.outcome == Outcome::Claimed {
                    return Err(Error::Conflict);
                }
            } else {
                active_history = true;
            }
            if !ids.insert(run.id)
                || previous.is_some_and(|s| s >= run.slot_ms)
                || (run.outcome == Outcome::Claimed) != run.finished_ms.is_none()
                || run.finished_ms.is_some_and(|t| t < run.slot_ms)
                || run.decision_at_ms.is_some_and(|decision| {
                    decision < run.slot_ms
                        || (run.manual && decision != run.slot_ms)
                        || (matches!(
                            run.outcome,
                            Outcome::Missed
                                | Outcome::Busy
                                | Outcome::MissingCredential
                                | Outcome::TargetChanged
                        ) && run.finished_ms != Some(decision))
                })
            {
                return Err(Error::Conflict);
            }
            previous = Some(run.slot_ms);
            pending += usize::from(run.outcome == Outcome::Claimed);
        }
        if pending > 1
            || self
                .next_at_ms
                .is_some_and(|next| previous.is_some_and(|slot| next <= slot))
        {
            return Err(Error::Conflict);
        }
        // At most HISTORY_LIMIT rows after the cheap checks above. Reuse
        // parsed TZif/cron data for contiguous equal historical cadences.
        for group in self
            .history
            .chunk_by(|a, b| a.archived_rule == b.archived_rule)
        {
            if let Some(rule) = &group[0].archived_rule {
                rule.validate_slots(group.iter().filter(|r| !r.manual).map(|r| r.slot_ms))?;
            }
        }
        if let Some(instant) = self.absolute_once {
            instant.validate()?;
            let slot = instant.timestamp_ms();
            if self.next_at_ms.is_some_and(|next| next != slot)
                || self.history.len() > 1
                || (!self.history.is_empty() && self.next_at_ms.is_some())
                || self.history.iter().any(|r| r.manual || r.slot_ms != slot)
            {
                return Err(Error::Conflict);
            }
        }
        if let Some(cron) = &self.cron {
            cron.validate_slots(
                self.next_at_ms.into_iter().chain(
                    self.history
                        .iter()
                        .filter(|r| !r.manual && r.archived_rule.is_none())
                        .map(|r| r.slot_ms),
                ),
            )?;
        }
        if let Some(calendar) = &self.zoned_calendar {
            calendar.validate_slots(
                self.next_at_ms.into_iter().chain(
                    self.history
                        .iter()
                        .filter(|r| !r.manual && r.archived_rule.is_none())
                        .map(|r| r.slot_ms),
                ),
            )?;
        }
        if let Some(calendar) = self.calendar {
            calendar.validate()?;
            if self.repeat_minutes.is_some()
                || self.next_at_ms.is_some_and(|slot| !calendar.aligned(slot))
                || self.history.iter().any(|run| {
                    !run.manual && run.archived_rule.is_none() && !calendar.aligned(run.slot_ms)
                })
            {
                return Err(Error::Conflict);
            }
        }
        Ok(())
    }
    /// Show only the persisted next slot, never recompute recurrence or
    /// imply that an elapsed slot is eligible to send. UTC is canonical.
    pub fn recorded_next_slot_label(&self, now: u64) -> String {
        match self.next_at_ms {
            Some(slot) => {
                let status = match slot.cmp(&now) {
                    std::cmp::Ordering::Less => "Overdue".into(),
                    std::cmp::Ordering::Equal => "Due now".into(),
                    std::cmp::Ordering::Greater => {
                        format!("Future (in {} min)", (slot - now).div_ceil(MINUTE))
                    }
                };
                format!("Recorded next slot: {} • {status}", slot_label(slot))
            }
            None if !self.is_recurring() && !self.history.is_empty() => {
                "One-time slot consumed • No upcoming run".into()
            }
            None => "Paused • No upcoming run".into(),
        }
    }
    pub fn due(&self, now: u64) -> bool {
        self.next_at_ms.is_some_and(|t| t <= now)
    }
    pub fn pending(&self) -> bool {
        self.history.iter().any(|r| r.outcome == Outcome::Claimed)
    }
    pub fn pause(&mut self) {
        self.next_at_ms = None;
    }
    /// Resume only recurring schedules; a consumed once slot cannot be replayed.
    pub fn resume(&mut self, now: u64) -> Result<()> {
        if self.next_at_ms.is_some() || self.pending() || !self.calendar_available() {
            return Err(Error::Conflict);
        }
        if let Some(instant) = self.absolute_once {
            if !self.can_resume_absolute(now) {
                return Err(Error::Conflict);
            }
            self.next_at_ms = Some(instant.timestamp_ms());
            return Ok(());
        }
        let floor = self.history.last().map_or(now, |r| now.max(r.slot_ms));
        self.next_at_ms = Some(if let Some(rule) = &self.cron {
            rule.next_after(floor)?
        } else if let Some(rule) = &self.zoned_calendar {
            rule.next_after(floor)?
        } else if let Some(rule) = self.calendar {
            rule.next_after(floor)?
        } else {
            let repeat = self
                .repeat_minutes
                .ok_or(Error::Invalid("one-time schedules cannot be resumed"))?;
            floor
                .checked_add(u64::from(repeat) * MINUTE)
                .ok_or(Error::Limit)?
        });
        Ok(())
    }
    fn consume(&mut self, now: u64, decision: Outcome) -> Result<Run> {
        let slot = self
            .next_at_ms
            .filter(|t| *t <= now)
            .ok_or(Error::Conflict)?;
        if !matches!(
            decision,
            Outcome::Claimed | Outcome::Busy | Outcome::MissingCredential | Outcome::TargetChanged
        ) {
            return Err(Error::Invalid("schedule claim"));
        }
        let outcome = if decision == Outcome::TargetChanged {
            // An exact changed route must retire its authorization even
            // when this slot is late or another old claim is pending.
            // Otherwise Missed/Busy would advance an invalid route and
            // mask the reason that it requires explicit review.
            Outcome::TargetChanged
        } else if now - slot > GRACE {
            Outcome::Missed
        } else if self.pending() {
            Outcome::Busy
        } else {
            decision
        };
        self.next_at_ms = self.advance_past(slot, now);
        let run = Run {
            id: Uuid::new_v4(),
            slot_ms: slot,
            decision_at_ms: Some(now),
            finished_ms: if outcome == Outcome::Claimed {
                None
            } else {
                Some(now)
            },
            outcome,
            manual: false,
            archived_rule: None,
        };
        self.push_run(run.clone())?;
        Ok(run)
    }
    fn push_run(&mut self, run: Run) -> Result<()> {
        if self.history.len() == HISTORY_LIMIT {
            let i = self
                .history
                .iter()
                .position(|r| r.outcome != Outcome::Claimed)
                .ok_or(Error::Conflict)?;
            self.history.remove(i);
        }
        self.history.push(run);
        Ok(())
    }
    pub fn finish(&mut self, run: Id, outcome: Outcome, now: u64) -> Result<()> {
        if !matches!(
            outcome,
            Outcome::Accepted | Outcome::Failed | Outcome::Unknown
        ) {
            return Err(Error::Invalid("schedule outcome"));
        }
        let row = self
            .history
            .iter_mut()
            .find(|r| r.id == run && r.outcome == Outcome::Claimed)
            .ok_or(Error::Conflict)?;
        row.outcome = outcome;
        row.finished_ms = Some(now.max(row.slot_ms));
        Ok(())
    }
    pub fn recover(&mut self, now: u64) {
        if !self.calendar_available() {
            self.pause();
        }
        for run in &mut self.history {
            if run.outcome == Outcome::Claimed {
                run.outcome = Outcome::Unknown;
                run.finished_ms = Some(now.max(run.slot_ms));
            }
        }
    }
}

/// The current GUI editor's explicit inputs. Parsed into a closed existing
/// recurrence mode; no ambient timezone or implicit target selection.
pub struct ScheduleForm<'a> {
    pub target: Id,
    pub name: &'a str,
    pub prompt: &'a str,
    pub delay: &'a str,
    pub repeat: &'a str,
}
#[derive(Clone, PartialEq, Eq)]
enum ScheduleMode {
    Delay { minutes: u32, repeat: Option<u32> },
    Calendar(CalendarRule),
    Zoned(ZonedCalendarRule),
    Absolute(AbsoluteOnce),
    Cron(CronRule),
}
impl ScheduleMode {
    fn parse(delay: &str, repeat: &str) -> Result<Self> {
        let repeat = repeat.trim();
        if repeat.starts_with("once@") {
            Ok(Self::Absolute(AbsoluteOnce::parse(repeat)?))
        } else if repeat.starts_with("cron@") {
            Ok(Self::Cron(CronRule::parse(repeat)?))
        } else if repeat.contains('[') {
            Ok(Self::Zoned(ZonedCalendarRule::parse(repeat)?))
        } else if repeat.contains('@') {
            Ok(Self::Calendar(CalendarRule::parse_utc(repeat)?))
        } else {
            let minutes = delay
                .trim()
                .parse()
                .map_err(|_| Error::Invalid("delay minutes"))?;
            let repeat = if repeat.is_empty() {
                None
            } else {
                Some(
                    repeat
                        .parse()
                        .map_err(|_| Error::Invalid("repeat minutes"))?,
                )
            };
            Ok(Self::Delay { minutes, repeat })
        }
    }
    fn candidate(&self, account: Account, name: &str, prompt: &str, now: u64) -> Result<Schedule> {
        match self {
            ScheduleMode::Delay { minutes, repeat } => {
                Schedule::new(account, name, prompt, now, *minutes, *repeat)
            }
            ScheduleMode::Calendar(rule) => {
                Schedule::new_calendar(account, name, prompt, now, *rule)
            }
            ScheduleMode::Zoned(rule) => {
                Schedule::new_zoned_calendar(account, name, prompt, now, rule.clone())
            }
            ScheduleMode::Absolute(instant) => {
                Schedule::new_absolute_once(account, name, prompt, now, *instant)
            }
            ScheduleMode::Cron(rule) => {
                Schedule::new_cron(account, name, prompt, now, rule.clone())
            }
        }
    }
}
pub(crate) fn slot_label(ms: u64) -> String {
    time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000)
        .map(|t| {
            format!(
                "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03} UTC",
                t.year(),
                t.month() as u8,
                t.day(),
                t.hour(),
                t.minute(),
                t.second(),
                t.millisecond()
            )
        })
        .unwrap_or_else(|_| format!("{ms} ms since Unix epoch (UTC)"))
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum ScheduleCreateDisposition {
    Enabled,
    Paused,
}

/// Session-only preview of the exact local automation. Captures current
/// account ownership and opaque credential generation, never the secret.
/// For enabled creation the next slot is fixed; for paused creation no
/// slot is armed. A fresh review is required if scope or inputs change.
pub struct ScheduleCreateReview {
    candidate: Schedule,
    mode: ScheduleMode,
    disposition: ScheduleCreateDisposition,
    credential_generation: Option<Id>,
    lifecycle_revision: Option<Id>,
}
impl ScheduleCreateReview {
    pub fn prepare(
        state: &Snapshot,
        credentials: &Credentials,
        form: &ScheduleForm<'_>,
        now: u64,
    ) -> Result<Self> {
        let account = state
            .active_account(form.target, RouteUse::Direct)?
            .account()
            .clone();
        let mode = ScheduleMode::parse(form.delay, form.repeat)?;
        let candidate = mode.candidate(account, form.name, form.prompt, now)?;
        if state.schedules.len() >= MAX_SCHEDULES {
            return Err(Error::Limit);
        }
        Ok(Self {
            candidate,
            mode,
            disposition: ScheduleCreateDisposition::Enabled,
            credential_generation: credentials.generation(form.target),
            lifecycle_revision: state.account_lifecycle_revision(form.target)?,
        })
    }
    /// A distinct local review for a recurring or future absolute-once
    /// schedule that must remain paused. A relative once has no durable
    /// instant/phase when paused, so it must be authored separately.
    pub fn prepare_paused(
        state: &Snapshot,
        credentials: &Credentials,
        form: &ScheduleForm<'_>,
        now: u64,
    ) -> Result<Self> {
        let mut review = Self::prepare(state, credentials, form, now)?;
        if !review.candidate.is_recurring() && review.candidate.absolute_once.is_none() {
            return Err(Error::Invalid(
                "paused creation requires recurring or absolute once",
            ));
        }
        // No slot is ever armed in the reviewed or persisted snapshot.
        review.candidate.pause();
        review.candidate.validate()?;
        review.disposition = ScheduleCreateDisposition::Paused;
        Ok(review)
    }
    pub fn is_paused(&self) -> bool {
        self.disposition == ScheduleCreateDisposition::Paused
    }
    pub fn candidate(&self) -> &Schedule {
        &self.candidate
    }
    pub fn credential_available(&self) -> bool {
        self.credential_generation.is_some()
    }
    pub fn first_slot_label(&self) -> String {
        // The candidate's fields cannot be changed through the review API.
        self.candidate
            .next_at_ms
            .map_or_else(|| "No upcoming run (paused)".into(), slot_label)
    }
    /// The UI calls this after route/ownership/credential mutations and
    /// permanently drops a stale review, even if the route later returns.
    pub fn scope_current(&self, state: &Snapshot, credentials: &Credentials) -> bool {
        let target = &self.candidate.target;
        state.active_account_for(target, RouteUse::Direct).is_ok()
            && credentials.generation(target.id) == self.credential_generation
            && state
                .account_lifecycle_revision(target.id)
                .is_ok_and(|r| r == self.lifecycle_revision)
    }
    pub fn current(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        form: &ScheduleForm<'_>,
        now: u64,
    ) -> bool {
        form.target == self.candidate.target.id
            && form.name.trim() == self.candidate.name
            && form.prompt.trim() == self.candidate.prompt
            && ScheduleMode::parse(form.delay, form.repeat).is_ok_and(|mode| mode == self.mode)
            && match self.disposition {
                ScheduleCreateDisposition::Enabled => {
                    self.candidate.next_at_ms.is_some_and(|slot| slot > now)
                }
                ScheduleCreateDisposition::Paused => {
                    self.candidate.next_at_ms.is_none()
                        && (self.candidate.is_recurring()
                            || self.candidate.can_resume_absolute(now))
                }
            }
            && self.scope_current(state, credentials)
            && state.schedules.len() < MAX_SCHEDULES
            && !state.schedules.iter().any(|s| s.id == self.candidate.id)
    }
}
impl Store {
    /// Confirm exactly the previewed automatic prompt and first slot in one
    /// durable local transaction. No transport, credential lookup, remote
    /// task creation or automatic retry occurs here.
    pub fn confirm_schedule_create(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        review: ScheduleCreateReview,
        form: &ScheduleForm<'_>,
        now: u64,
        explicit_confirm: bool,
    ) -> Result<Id> {
        if !explicit_confirm || review.is_paused() || !review.current(state, credentials, form, now)
        {
            return Err(Error::Conflict);
        }
        self.persist_schedule_create(state, review)
    }
    /// Save a reviewed paused candidate in one durable local transaction.
    /// The enabled confirmation API cannot accept this mode, and vice versa.
    /// Resuming is a separate explicit action using the existing fresh-slot
    /// rules; no reviewed relative interval phase/delay is persisted.
    pub fn confirm_schedule_create_paused(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        review: ScheduleCreateReview,
        form: &ScheduleForm<'_>,
        now: u64,
        explicit_confirm: bool,
    ) -> Result<Id> {
        if !explicit_confirm
            || !review.is_paused()
            || !review.current(state, credentials, form, now)
        {
            return Err(Error::Conflict);
        }
        self.persist_schedule_create(state, review)
    }
    fn persist_schedule_create(
        &self,
        state: &mut Snapshot,
        review: ScheduleCreateReview,
    ) -> Result<Id> {
        let mut candidate = state.clone();
        let id = candidate.add_schedule(review.candidate)?;
        self.save(&candidate)?;
        *state = candidate;
        Ok(id)
    }
}

/// Timing-only edit input. Target, prompt and name cannot be changed here.
pub struct ScheduleTimingForm<'a> {
    pub id: Id,
    pub delay: &'a str,
    pub repeat: &'a str,
}
/// Re-time an explicitly paused schedule. Existing terminal rows remain
/// intact; recurring→recurring replacement archives their previous cadence.
/// Pending or consumed one-time runs cannot be converted or replayed.
/// Preview is session-only; explicit confirmation enables the exact slot.
pub struct ScheduleTimingEditReview {
    review_id: Id,
    original: Schedule,
    candidate: Schedule,
    mode: ScheduleMode,
    credential_generation: Option<Id>,
    lifecycle_revision: Option<Id>,
    reviewed_at_ms: u64,
}
impl ScheduleTimingEditReview {
    pub fn prepare(
        state: &Snapshot,
        credentials: &Credentials,
        form: &ScheduleTimingForm<'_>,
        now: u64,
    ) -> Result<Self> {
        let original = state
            .schedules
            .iter()
            .find(|s| s.id == form.id)
            .ok_or(Error::NotFound)?;
        original.validate()?;
        state.active_account_for(&original.target, RouteUse::Direct)?;
        if !original.timing_edit_eligible()
            || original.history.iter().any(|run| {
                run.slot_ms > now || run.finished_ms.is_some_and(|finished| finished > now)
            })
        {
            return Err(Error::Conflict);
        }
        let mode = ScheduleMode::parse(form.delay, form.repeat)?;
        let mut candidate = mode.candidate(
            original.target.clone(),
            &original.name,
            &original.prompt,
            now,
        )?;
        candidate.id = original.id;
        // Constructors trim new user inputs; timing edits preserve old text
        // byte-for-byte, including valid legacy local rows.
        candidate.name = original.name.clone();
        candidate.prompt = original.prompt.clone();
        if !original.history.is_empty() {
            // Once history exists, only recurring→recurring is supported.
            // Preserve existing archived rows exactly, annotate only the
            // previous active suffix with its exact old recurrence.
            let archived_rule = original.historical_recurrence().ok_or(Error::Conflict)?;
            if !candidate.is_recurring() {
                return Err(Error::Conflict);
            }
            candidate.history = original.history.clone();
            for run in &mut candidate.history {
                if run.archived_rule.is_none() {
                    run.archived_rule = Some(archived_rule.clone());
                }
            }
        }
        candidate.validate()?;
        Ok(Self {
            review_id: Uuid::new_v4(),
            original: original.clone(),
            candidate,
            mode,
            credential_generation: credentials.generation(original.target.id),
            lifecycle_revision: state.account_lifecycle_revision(original.target.id)?,
            reviewed_at_ms: now,
        })
    }
    /// A unique nonpersistent authorization even when the schedule ID,
    /// proposed timing and first slot are identical to an earlier review.
    pub fn review_id(&self) -> Id {
        self.review_id
    }
    pub fn original(&self) -> &Schedule {
        &self.original
    }
    pub fn candidate(&self) -> &Schedule {
        &self.candidate
    }
    pub fn first_slot_label(&self) -> String {
        slot_label(
            self.candidate
                .next_at_ms
                .expect("review has an initial slot"),
        )
    }
    pub fn credential_available(&self) -> bool {
        self.credential_generation.is_some()
    }
    /// Reconcile on local route, credential and schedule changes. Drop a
    /// stale review, even if the same route later returns.
    pub fn scope_current(&self, state: &Snapshot, credentials: &Credentials) -> bool {
        state.schedules.iter().find(|s| s.id == self.original.id) == Some(&self.original)
            && state
                .active_account_for(&self.original.target, RouteUse::Direct)
                .is_ok()
            && credentials.generation(self.original.target.id) == self.credential_generation
            && state
                .account_lifecycle_revision(self.original.target.id)
                .is_ok_and(|r| r == self.lifecycle_revision)
            && self.candidate.calendar_available()
    }
    pub fn current(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        form: &ScheduleTimingForm<'_>,
        now: u64,
    ) -> bool {
        form.id == self.original.id
            && now >= self.reviewed_at_ms
            && self.scope_current(state, credentials)
            && ScheduleMode::parse(form.delay, form.repeat).is_ok_and(|mode| mode == self.mode)
            && self.candidate.next_at_ms.is_some_and(|slot| slot > now)
    }
}
impl Store {
    /// Replace the same paused schedule with the exact reviewed future slot
    /// and historical cadence, enabling in one durable transaction. Cancel/no confirmation
    /// leaves the original paused. No network or auto-retry.
    pub fn confirm_schedule_timing_edit(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        review: ScheduleTimingEditReview,
        form: &ScheduleTimingForm<'_>,
        now: u64,
        explicit_confirm: bool,
    ) -> Result<()> {
        if !explicit_confirm || !review.current(state, credentials, form, now) {
            return Err(Error::Conflict);
        }
        let mut candidate = state.clone();
        let schedule = candidate
            .schedules
            .iter_mut()
            .find(|s| s.id == form.id)
            .ok_or(Error::NotFound)?;
        *schedule = review.candidate;
        self.save(&candidate)?;
        *state = candidate;
        Ok(())
    }
}

/// Session-local review of a destructive operation on one exact inactive
/// schedule. This is not a remote deletion or a credential-scoped action;
/// stale historical routes may still be removed explicitly unless the
/// target or its retained remote identity is archived.
pub struct ScheduleDeleteReview {
    original: Schedule,
    // Only an exact live target carries this pin. A legacy missing or
    // changed historical target remains eligible for the same local cleanup.
    lifecycle_revision: Option<Option<Id>>,
}
impl ScheduleDeleteReview {
    pub fn prepare(state: &Snapshot, id: Id) -> Result<Self> {
        let mut rows = state.schedules.iter().filter(|s| s.id == id);
        let original = rows.next().ok_or(Error::NotFound)?;
        if rows.next().is_some() || original.next_at_ms.is_some() || original.pending() {
            return Err(Error::Conflict);
        }
        state.require_schedule_history_writable(&original.target)?;
        original.validate()?;
        Ok(Self {
            original: original.clone(),
            lifecycle_revision: if state.account(original.target.id).ok() == Some(&original.target)
            {
                Some(state.account_lifecycle_revision(original.target.id)?)
            } else {
                None
            },
        })
    }
    pub fn schedule(&self) -> &Schedule {
        &self.original
    }
    pub fn current(&self, state: &Snapshot) -> bool {
        let mut rows = state.schedules.iter().filter(|s| s.id == self.original.id);
        rows.next() == Some(&self.original)
            && rows.next().is_none()
            && self.original.next_at_ms.is_none()
            && !self.original.pending()
            && self.lifecycle_revision.is_none_or(|revision| {
                state
                    .account_lifecycle_revision(self.original.target.id)
                    .is_ok_and(|current| current == revision)
            })
            && state
                .require_schedule_history_writable(&self.original.target)
                .is_ok()
    }
}
impl Store {
    /// Delete only the reviewed inactive local schedule and its retained run
    /// history. Preserve chats/accounts and write before replacing live state.
    /// Cancel, stale history or failed persistence cannot mutate live state.
    pub fn confirm_schedule_delete(
        &self,
        state: &mut Snapshot,
        review: ScheduleDeleteReview,
        explicit_confirm: bool,
    ) -> Result<()> {
        if !explicit_confirm || !review.current(state) {
            return Err(Error::Conflict);
        }
        let mut candidate = state.clone();
        candidate.delete_schedule(review.original.id)?;
        self.save(&candidate)?;
        *state = candidate;
        Ok(())
    }
}

/// Session-only consent to a *single manual run* of an exact paused
/// recurring schedule. Captures the entire original history, route and
/// credential generation. It never arms a timed slot or retries a run.
pub struct PausedScheduleRunReview {
    id: Id,
    original: Schedule,
    credential_generation: Option<Id>,
    lifecycle_revision: Option<Id>,
    reviewed_at_ms: u64,
}
impl PausedScheduleRunReview {
    pub fn prepare(
        state: &Snapshot,
        credentials: &Credentials,
        schedule: Id,
        now: u64,
        route_busy: bool,
    ) -> Result<Self> {
        let original = state
            .schedules
            .iter()
            .find(|s| s.id == schedule)
            .ok_or(Error::NotFound)?;
        require_paused_manual_scope(state, original, now, route_busy)?;
        let credential_generation = credentials.generation(original.target.id);
        if credential_generation.is_none() && !local_schedule_hermes(&original.target) {
            return Err(Error::MissingCredential);
        }
        Ok(Self {
            id: Uuid::new_v4(),
            original: original.clone(),
            credential_generation,
            lifecycle_revision: state.account_lifecycle_revision(original.target.id)?,
            reviewed_at_ms: now,
        })
    }
    pub fn id(&self) -> Id {
        self.id
    }
    pub fn original(&self) -> &Schedule {
        &self.original
    }
    pub fn current(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        now: u64,
        route_busy: bool,
    ) -> bool {
        now >= self.reviewed_at_ms
            && credentials.generation(self.original.target.id) == self.credential_generation
            && state
                .account_lifecycle_revision(self.original.target.id)
                .is_ok_and(|r| r == self.lifecycle_revision)
            && state
                .schedules
                .iter()
                .filter(|s| s.id == self.original.id)
                .eq(std::iter::once(&self.original))
            && require_paused_manual_scope(state, &self.original, now, route_busy).is_ok()
    }
}
/// Explicit admission inputs from the UI/session (including its live
/// observer/vault/proxy busy state, not only the worker-lease map).
pub struct PausedScheduleRunConfirm {
    pub now_ms: u64,
    pub route_busy: bool,
    pub explicit_confirm: bool,
}
fn local_schedule_hermes(account: &Account) -> bool {
    account.provider == Provider::Hermes && account.base_url.starts_with("http://127.0.0.1:")
}
fn require_paused_manual_scope(
    state: &Snapshot,
    schedule: &Schedule,
    now: u64,
    route_busy: bool,
) -> Result<()> {
    state.active_account_for(&schedule.target, RouteUse::Direct)?;
    if route_busy
        || schedule.next_at_ms.is_some()
        || !schedule.is_recurring()
        || schedule.absolute_once.is_some()
        || !schedule.calendar_available()
        || schedule.pending()
        || schedule_route_pending(state, &schedule.target, None)
        || schedule
            .history
            .last()
            .is_some_and(|r| r.slot_ms >= now || r.finished_ms.is_some_and(|t| t > now))
    {
        return Err(Error::Conflict);
    }
    schedule.validate()
}

#[derive(Debug)]
pub struct Dispatch {
    pub schedule: Id,
    pub run: Id,
    pub account: Account,
    pub message: Message,
}
impl Dispatch {
    /// Correlate the complete claimed message and the original schedule pin,
    /// not merely a local UUID. This allows safe historical retirement
    /// even if the account is no longer active, without changing routes.
    fn require_exact_claim(&self, state: &Snapshot) -> Result<()> {
        let mut schedules = state.schedules.iter().filter(|s| s.id == self.schedule);
        let schedule = schedules.next().ok_or(Error::NotFound)?;
        if schedules.next().is_some()
            || schedule.target != self.account
            || schedule.prompt != self.message.text
            || !schedule
                .history
                .iter()
                .any(|r| r.id == self.run && r.outcome == Outcome::Claimed)
            || self.message.id != self.run
            || self.message.role != Role::User
            || self.message.delivery != Delivery::Sending
            || self.message.member.is_some()
            || self.message.remote_id.is_some()
        {
            return Err(Error::Conflict);
        }
        let mut rows = state
            .messages(self.account.id)
            .iter()
            .filter(|m| m.id == self.run);
        if rows.next() != Some(&self.message) || rows.next().is_some() {
            return Err(Error::Conflict);
        }
        Ok(())
    }
}

/// Local UUIDs can intentionally pin the same Dot profile or room while
/// both are direct-owned. They must still serialize durable dispatch claims.
fn same_schedule_route(target: &Account, other: &Account) -> bool {
    target.id == other.id || crate::room_dispatch_fence::dot_alias(target, other)
}
fn schedule_route_pending(state: &Snapshot, target: &Account, admitted: Option<&Dispatch>) -> bool {
    state
        .accounts
        .iter()
        .filter(|other| same_schedule_route(target, other))
        .any(|other| {
            // Before claim there is no exception. At worker admission only
            // the exact already-correlated claim we are consuming is excluded.
            let Some(own) = admitted.filter(|own| own.account.id == other.id) else {
                return crate::room_dispatch_fence::pending_account(state, other.id);
            };
            let pending = |m: &Message| matches!(m.delivery, Delivery::Pending | Delivery::Sending);
            crate::room_dispatch_fence::active_wire_claim(state, other.id)
                || state
                    .messages(other.id)
                    .iter()
                    .any(|m| pending(m) && m != &own.message)
                || state
                    .saved_sessions
                    .values()
                    .any(|c| c.account == other.id && c.messages.iter().any(pending))
                || state.schedules.iter().any(|job| {
                    job.target.id == other.id
                        && job.history.iter().any(|run| {
                            run.outcome == Outcome::Claimed
                                && !(job.id == own.schedule && run.id == own.run)
                        })
                })
        })
}
/// Single-use session worker for one *already durable* schedule claim. It
/// owns the exact route/credential-generation/lease witness. Credentials
/// are zeroized immediately when the one transport attempt finishes and
/// are never carried into a completion or persisted.
pub struct ScheduleWorker {
    dispatch: Dispatch,
    pin: WorkerRoutePin,
    secret: Option<zeroize::Zeroizing<String>>,
}
pub struct ScheduleCompletion {
    dispatch: Dispatch,
    pin: WorkerRoutePin,
    result: Result<SendOutcome>,
}
/// Durable completion report. A challenge account is present only after
/// the exact current callback and its complete local transaction succeeded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScheduleCompletionReport {
    pub outcome: Outcome,
    pub challenge_account: Option<Id>,
}

impl ScheduleCompletion {
    fn current(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        leases: &BTreeMap<Id, Arc<AtomicBool>>,
    ) -> bool {
        state
            .schedules
            .iter()
            .any(|s| s.id == self.dispatch.schedule && s.calendar_available())
            && self.pin.account() == &self.dispatch.account
            && self
                .pin
                .require_current_callback(state, credentials, leases.get(&self.dispatch.account.id))
                .is_ok()
    }

    fn challenge_account_if_current(&self, current: bool) -> Option<Id> {
        (current
            && self.dispatch.account.provider == Provider::Dot
            && matches!(&self.result, Err(Error::DotChallenge)))
        .then_some(self.dispatch.account.id)
    }

    /// Session-only evidence for the UI to stop automatic admission before
    /// retiring the worker, even if the subsequent save fails. It is not a
    /// receipt or proof of durable schedule pausing.
    pub fn current_dot_challenge_account(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        leases: &BTreeMap<Id, Arc<AtomicBool>>,
    ) -> Option<Id> {
        let account =
            self.challenge_account_if_current(self.current(state, credentials, leases))?;
        self.dispatch.require_exact_claim(state).ok()?;
        Some(account)
    }
}

impl ScheduleWorker {
    pub fn send(self) -> ScheduleCompletion {
        let Self {
            dispatch,
            pin,
            secret,
        } = self;
        let result = pin.adapter().and_then(|adapter| {
            adapter.send(
                pin.account(),
                secret.as_ref().map(|value| value.as_str()),
                std::slice::from_ref(&dispatch.message),
                dispatch.run,
                &pin.cancellation(),
            )
        });
        drop(secret);
        ScheduleCompletion {
            dispatch,
            pin,
            result,
        }
    }
}
impl Store {
    /// Explicitly confirm one exact paused recurring run. Persist the manual
    /// Sending claim before any worker is returned. Admission happens in
    /// the same borrow of state and credentials, so no later generation
    /// can be substituted between the review and worker registration.
    pub fn confirm_paused_schedule_run(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        leases: &mut BTreeMap<Id, Arc<AtomicBool>>,
        review: PausedScheduleRunReview,
        confirm: PausedScheduleRunConfirm,
    ) -> Result<Option<ScheduleWorker>> {
        if !confirm.explicit_confirm
            || !review.current(state, credentials, confirm.now_ms, confirm.route_busy)
            || state.accounts.iter().any(|other| {
                same_schedule_route(&review.original.target, other)
                    && leases.contains_key(&other.id)
            })
        {
            return Err(Error::Conflict);
        }
        let mut next = state.clone();
        let index = next
            .schedules
            .iter()
            .position(|s| s.id == review.original.id)
            .ok_or(Error::Conflict)?;
        let schedule = &mut next.schedules[index];
        // No temporary next_at_ms even in the scratch snapshot. The run
        // is manual provenance, not a synthetic scheduled civil slot.
        let run = Run {
            id: Uuid::new_v4(),
            slot_ms: confirm.now_ms,
            decision_at_ms: Some(confirm.now_ms),
            finished_ms: None,
            outcome: Outcome::Claimed,
            manual: true,
            archived_rule: None,
        };
        let mut message =
            Message::new(Role::User, schedule.prompt.clone(), None, Delivery::Sending)?;
        message.id = run.id;
        let dispatch = Dispatch {
            schedule: schedule.id,
            run: run.id,
            account: schedule.target.clone(),
            message,
        };
        schedule.push_run(run)?;
        next.append(dispatch.account.id, dispatch.message.clone())?;
        next.validate()?;
        self.save(&next)?;
        *state = next;
        self.admit_schedule_worker(state, credentials, leases, dispatch, confirm.now_ms)
    }
    /// Register one GUI worker only after Store::claim_due/claim_manual
    /// persisted the exact Dispatch. No network or secret read occurs until
    /// the active-route gate and nonconflicting session lease have passed.
    /// If admission becomes stale after the claim, conservatively retire
    /// that original slot Unknown and pause for review, never retry.
    pub fn admit_schedule_worker(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        leases: &mut BTreeMap<Id, Arc<AtomicBool>>,
        dispatch: Dispatch,
        now: u64,
    ) -> Result<Option<ScheduleWorker>> {
        dispatch.require_exact_claim(state)?;
        let id = dispatch.account.id;
        let admitted = (|| {
            if !state
                .schedules
                .iter()
                .any(|s| s.id == dispatch.schedule && s.calendar_available())
                || leases.contains_key(&id)
                || state.accounts.iter().any(|other| {
                    same_schedule_route(&dispatch.account, other) && leases.contains_key(&other.id)
                })
                || schedule_route_pending(state, &dispatch.account, Some(&dispatch))
            {
                return Err(Error::Conflict);
            }
            state.active_account_for(&dispatch.account, RouteUse::Direct)?;
            let pin = WorkerRoutePin::capture(state, credentials, id, RouteUse::Direct)?;
            let secret = pin.credential(state, credentials)?;
            if secret.is_none() && !local_schedule_hermes(&dispatch.account) {
                return Err(Error::MissingCredential);
            }
            Ok((pin, secret))
        })();
        let Ok((pin, secret)) = admitted else {
            self.finish_exact_schedule_dispatch(
                state,
                &dispatch,
                Err(Error::Cancelled),
                now,
                false,
            )?;
            return Ok(None);
        };
        leases.insert(id, pin.cancellation());
        Ok(Some(ScheduleWorker {
            dispatch,
            pin,
            secret,
        }))
    }

    /// Correlate the callback with both the exact durable claim and its
    /// current registered worker, account, owner and credential generation.
    /// A stale/missing/replaced/cancelled worker may only retire its original
    /// claim Unknown. Never project the stale result or remove another
    /// worker's lease. Persist before releasing our own lease; on save
    /// failure the durable Sending journal remains recoverable on restart.
    pub fn complete_schedule_worker(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        leases: &mut BTreeMap<Id, Arc<AtomicBool>>,
        completion: ScheduleCompletion,
        now: u64,
    ) -> Result<Outcome> {
        self.complete_schedule_worker_report(state, credentials, leases, completion, now)
            .map(|report| report.outcome)
    }

    pub fn complete_schedule_worker_report(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        leases: &mut BTreeMap<Id, Arc<AtomicBool>>,
        completion: ScheduleCompletion,
        now: u64,
    ) -> Result<ScheduleCompletionReport> {
        let current = completion.current(state, credentials, leases);
        let challenge_account = completion.challenge_account_if_current(current);
        let ScheduleCompletion {
            dispatch,
            pin,
            result,
        } = completion;
        let id = dispatch.account.id;
        let owns = pin.owns_lease(leases.get(&id));
        let outcome =
            self.finish_exact_schedule_dispatch(state, &dispatch, result, now, current)?;
        if owns {
            leases.remove(&id);
        }
        Ok(ScheduleCompletionReport {
            outcome,
            challenge_account,
        })
    }
    /// Synchronous CLI completion of the exact claim from this locked
    /// workspace. The CLI holds the captured account and credential for the
    /// duration of one attempt; no background worker or credential change
    /// is interleaved. The complete durable claim is still rechecked.
    pub fn complete_cli_schedule_dispatch(
        &self,
        state: &mut Snapshot,
        dispatch: Dispatch,
        result: Result<SendOutcome>,
        now: u64,
    ) -> Result<Outcome> {
        let current = state
            .schedules
            .iter()
            .any(|s| s.id == dispatch.schedule && s.calendar_available())
            && state
                .active_account_for(&dispatch.account, RouteUse::Direct)
                .is_ok();
        self.finish_exact_schedule_dispatch(state, &dispatch, result, now, current)
    }

    /// Retire only future automatic slots after an exact current Dot
    /// challenge callback from an admitted worker. Keep every in-flight
    /// claim, message, or run history intact. A stale account, ownership,
    /// credential, lease, or durable prior cannot pause another route.
    pub fn pause_dot_challenge_schedules(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        pin: &WorkerRoutePin,
        lease: Option<&Arc<AtomicBool>>,
        error: &Error,
    ) -> Result<usize> {
        let account = pin.account();
        if !matches!(error, Error::DotChallenge)
            || account.provider != Provider::Dot
            || !credentials.contains(account.id)
        {
            return Err(Error::Conflict);
        }
        pin.require_current_callback(state, credentials, lease)?;
        let mut next = state.clone();
        let count = next.pause_enabled_dot_schedules(account);
        if count == 0 {
            self.require_challenge_prior(state)?;
        } else {
            self.save_dot_challenge_pause_exact(state, &next)?;
            *state = next;
        }
        Ok(count)
    }

    fn finish_exact_schedule_dispatch(
        &self,
        state: &mut Snapshot,
        dispatch: &Dispatch,
        result: Result<SendOutcome>,
        now: u64,
        current: bool,
    ) -> Result<Outcome> {
        dispatch.require_exact_claim(state)?;
        // The original typed Dot marker requires an exact prior even if
        // its worker is stale and can retire only the old claim Unknown.
        let reported_challenge = dispatch.account.provider == Provider::Dot
            && matches!(&result, Err(Error::DotChallenge));
        let mut next = state.clone();
        let outcome = next.finish_schedule(
            dispatch.schedule,
            dispatch.run,
            if current {
                result
            } else {
                Err(Error::Cancelled)
            },
            now,
        )?;
        if !current {
            next.pause_schedule(dispatch.schedule)?;
        }
        if reported_challenge {
            // Never fall back to an ordinary save after a typed marker.
            // Stale callbacks cannot pause other same-account slots, nor
            // overwrite unrelated newer workspace bytes from stale memory.
            self.save_schedule_challenge_exact(state, &next)?;
        } else {
            self.save(&next)?;
        }
        *state = next;
        Ok(outcome)
    }
}
impl Snapshot {
    // Call only after the exact local Dot account and current challenge
    // evidence are established. Pause future slots, never in-flight claims,
    // and do not extend a challenge to another local UUID or provider.
    pub(crate) fn pause_enabled_dot_schedules(&mut self, account: &Account) -> usize {
        debug_assert_eq!(account.provider, Provider::Dot);
        let mut paused = 0;
        for job in &mut self.schedules {
            if job.target.id == account.id
                && job.target.provider == Provider::Dot
                && job.next_at_ms.is_some()
            {
                job.pause();
                paused += 1;
            }
        }
        paused
    }

    /// Complete precisely one pending scheduled message. A duplicate or
    /// changed schedule/run reference cannot alter another conversation.
    pub fn finish_schedule(
        &mut self,
        schedule: Id,
        run: Id,
        result: Result<SendOutcome>,
        now: u64,
    ) -> Result<Outcome> {
        let index = self
            .schedules
            .iter()
            .position(|s| s.id == schedule)
            .ok_or(Error::NotFound)?;
        let expected = self.schedules[index].target.clone();
        let target = expected.id;
        if !self.schedules[index]
            .history
            .iter()
            .any(|r| r.id == run && r.outcome == Outcome::Claimed)
            || !self
                .messages(target)
                .iter()
                .any(|m| m.id == run && m.delivery == Delivery::Sending)
        {
            return Err(Error::Conflict);
        }
        // A callback is not fresh authorization. If the previously pinned
        // account or ownership changed, never project a successful reply or
        // remote receipt onto the new route. Retire only the exact old local
        // Sending claim as Unknown, so it cannot be retried.
        let route_current = self.schedules[index].calendar_available()
            && self.active_account_for(&expected, RouteUse::Direct).is_ok();
        let challenge = route_current
            && expected.provider == Provider::Dot
            && matches!(&result, Err(Error::DotChallenge));
        let (outcome, delivery, reply, remote) = if !route_current {
            (Outcome::Unknown, Delivery::Unknown, None, None)
        } else {
            match result {
                Ok(SendOutcome::Reply(text)) => {
                    (Outcome::Accepted, Delivery::Accepted, Some(text), None)
                }
                Ok(SendOutcome::Accepted { remote_id }) => {
                    (Outcome::Accepted, Delivery::Accepted, None, remote_id)
                }
                Err(e) => {
                    let ambiguous = challenge
                        || matches!(
                            e,
                            Error::Transport
                                | Error::Protocol
                                | Error::Cancelled
                                | Error::Limit
                                | Error::Http(500..=599)
                        );
                    if ambiguous {
                        (Outcome::Unknown, Delivery::Unknown, None, None)
                    } else {
                        (Outcome::Failed, Delivery::Failed, None, None)
                    }
                }
            }
        };
        self.transition(target, run, delivery)?;
        if let Some(m) = self
            .conversations
            .get_mut(&target)
            .and_then(|c| c.messages.iter_mut().find(|m| m.id == run))
        {
            m.remote_id = remote;
        }
        if let Some(text) = reply
            && let Ok(m) = Message::new(Role::Assistant, text, Some(target), Delivery::Accepted)
        {
            // A full transcript must not turn an accepted response into a retry.
            let _ = self.append(target, m);
        }
        self.schedules[index].finish(run, outcome, now)?;
        if !route_current {
            self.schedules[index].pause();
        } else if challenge {
            self.pause_enabled_dot_schedules(&expected);
        }
        Ok(outcome)
    }
    /// Explicit manual trigger of an enabled schedule. A near pending slot is
    /// consumed with the manual request; a distant recurring slot is preserved.
    /// Unlike timed ticks, a blocked manual request does not consume any slot.
    pub fn claim_manual_schedule(
        &mut self,
        id: Id,
        now: u64,
        busy: bool,
        credential: bool,
    ) -> Result<Dispatch> {
        let index = self
            .schedules
            .iter()
            .position(|s| s.id == id)
            .ok_or(Error::NotFound)?;
        let original = self.schedules[index].clone();
        self.active_account_for(&original.target, RouteUse::Direct)?;
        let next = original.next_at_ms.ok_or(Error::Conflict)?;
        if !original.calendar_available()
            || original.absolute_once.is_some()
            || busy
            || schedule_route_pending(self, &original.target, None)
            || original.pending()
            || original.history.last().is_some_and(|r| r.slot_ms >= now)
        {
            return Err(Error::Conflict);
        }
        if !credential {
            return Err(Error::MissingCredential);
        }
        let next_after = original.advance_past(next, now.saturating_add(GRACE));
        // Work on a scratch state so a failure cannot mutate the caller.
        let mut prepared = self.clone();
        prepared.schedules[index].next_at_ms = Some(now);
        let dispatch = prepared
            .claim_schedule(id, now, false, true)?
            .ok_or(Error::Conflict)?;
        prepared.schedules[index].next_at_ms = next_after;
        prepared.schedules[index]
            .history
            .last_mut()
            .ok_or(Error::Conflict)?
            .manual = true;
        prepared.validate()?;
        *self = prepared;
        Ok(dispatch)
    }
    pub fn add_schedule(&mut self, schedule: Schedule) -> Result<Id> {
        schedule.validate()?;
        self.active_account_for(&schedule.target, RouteUse::Direct)?;
        if !schedule.calendar_available()
            || self.schedules.len() >= MAX_SCHEDULES
            || self.schedules.iter().any(|s| s.id == schedule.id)
        {
            return Err(Error::Conflict);
        }
        let id = schedule.id;
        self.schedules.push(schedule);
        Ok(id)
    }
    /// Edit only presentation and prompt. The pinned routing and calendar
    /// rule cannot be changed here, and completed run history is retained.
    /// Every successful edit leaves the schedule paused for explicit review.
    /// Never edit a pending claim, because its completion belongs to the
    /// original dispatch. A consumed one-time job is immutable.
    pub fn edit_schedule(&mut self, id: Id, name: &str, prompt: &str) -> Result<()> {
        let i = self
            .schedules
            .iter()
            .position(|s| s.id == id)
            .ok_or(Error::NotFound)?;
        let original = &self.schedules[i];
        // Editing pauses the job; valid group owner administration remains
        // possible, but an ambiguous or inactive target cannot be repinned.
        self.active_account_for(&original.target, RouteUse::Management)?;
        if original.pending() || (!original.is_recurring() && !original.history.is_empty()) {
            return Err(Error::Conflict);
        }
        let mut candidate = original.clone();
        candidate.name = name.trim().into();
        candidate.prompt = prompt.trim().into();
        candidate.pause();
        candidate.validate()?;
        self.schedules[i] = candidate;
        Ok(())
    }
    /// Historical cleanup does not require a present or matching active
    /// route, but an archived account's retained schedule records are
    /// read-only. Compare the historical remote pin too: it can belong
    /// to a retired profile/room even after its local UUID was repointed.
    pub(crate) fn require_schedule_history_writable(&self, target: &Account) -> Result<()> {
        self.require_active_lifecycle(target.id)?;
        self.require_no_archived_alias(target)
    }

    /// Explicit pause can stop future slots even during a pending claim.
    /// It cannot cancel or alter a dispatch that is already in flight.
    pub fn pause_schedule(&mut self, id: Id) -> Result<()> {
        let index = self
            .schedules
            .iter()
            .position(|s| s.id == id)
            .ok_or(Error::NotFound)?;
        self.require_schedule_history_writable(&self.schedules[index].target)?;
        self.schedules[index].pause();
        Ok(())
    }
    /// Reauthorize the exact pinned target and seek a fresh future slot;
    /// no elapsed calendar/interval slot will be replayed.
    pub fn resume_schedule(&mut self, id: Id, now: u64) -> Result<()> {
        let i = self
            .schedules
            .iter()
            .position(|s| s.id == id)
            .ok_or(Error::NotFound)?;
        let original = &self.schedules[i];
        self.active_account_for(&original.target, RouteUse::Direct)?;
        let mut candidate = original.clone();
        candidate.resume(now)?;
        candidate.validate()?;
        self.schedules[i] = candidate;
        Ok(())
    }
    /// Explicitly assign a new future delay to an unconsumed, paused
    /// one-time schedule. Even an Unknown run is consumed and is never
    /// eligible for this operation.
    pub fn rearm_once_schedule(&mut self, id: Id, now: u64, delay: u32) -> Result<()> {
        if !(1..=MAX_MINUTES).contains(&delay) {
            return Err(Error::Invalid("schedule delay"));
        }
        let i = self
            .schedules
            .iter()
            .position(|s| s.id == id)
            .ok_or(Error::NotFound)?;
        let original = &self.schedules[i];
        self.active_account_for(&original.target, RouteUse::Direct)?;
        if original.is_recurring()
            || original.absolute_once.is_some()
            || original.next_at_ms.is_some()
            || !original.history.is_empty()
        {
            return Err(Error::Conflict);
        }
        let mut candidate = original.clone();
        candidate.next_at_ms = Some(
            now.checked_add(u64::from(delay) * MINUTE)
                .ok_or(Error::Limit)?,
        );
        candidate.validate()?;
        self.schedules[i] = candidate;
        Ok(())
    }
    /// Delete only explicitly paused/consumed schedules without an active
    /// claim. Local conversation messages remain untouched.
    pub fn delete_schedule(&mut self, id: Id) -> Result<()> {
        let i = self
            .schedules
            .iter()
            .position(|s| s.id == id)
            .ok_or(Error::NotFound)?;
        let schedule = &self.schedules[i];
        self.require_schedule_history_writable(&schedule.target)?;
        if schedule.next_at_ms.is_some() || schedule.pending() {
            return Err(Error::Conflict);
        }
        self.schedules.remove(i);
        Ok(())
    }
    /// Returns a fully prepared message and claimed slot. The caller must
    /// atomically persist this snapshot before any network dispatch.
    pub fn claim_schedule(
        &mut self,
        id: Id,
        now: u64,
        busy: bool,
        credential_available: bool,
    ) -> Result<Option<Dispatch>> {
        let i = self
            .schedules
            .iter()
            .position(|s| s.id == id)
            .ok_or(Error::NotFound)?;
        let target = self.schedules[i].target.clone();
        if !self.schedules[i].calendar_available() {
            self.schedules[i].pause();
            return Ok(None);
        }
        // Legacy forbidden ownership remains a silent safe pause, not a
        // consumed slot or a new dispatch. A still-active but changed exact
        // pin retains the existing TargetChanged history behavior.
        if self.active_account(target.id, RouteUse::Direct).is_err() {
            self.schedules[i].pause();
            return Ok(None);
        }
        let decision = if self.active_account_for(&target, RouteUse::Direct).is_err() {
            Outcome::TargetChanged
        } else if busy || schedule_route_pending(self, &target, None) {
            Outcome::Busy
        } else if !credential_available {
            Outcome::MissingCredential
        } else {
            Outcome::Claimed
        };
        let mut next = self.schedules[i].clone();
        let run = next.consume(now, decision)?;
        if run.outcome == Outcome::TargetChanged {
            next.pause();
        }
        if run.outcome != Outcome::Claimed {
            self.schedules[i] = next;
            return Ok(None);
        }
        let mut message = Message::new(Role::User, next.prompt.clone(), None, Delivery::Sending)?;
        message.id = run.id;
        self.append(target.id, message.clone())?;
        self.schedules[i] = next;
        Ok(Some(Dispatch {
            schedule: id,
            run: run.id,
            account: target,
            message,
        }))
    }
}
#[cfg(test)]
#[path = "schedule_alias_tests.rs"]
mod alias_tests;
#[cfg(test)]
mod tests {
    use super::*;
    fn state(repeat: Option<u32>) -> (Snapshot, Id, Id) {
        let a = Account::new(
            "fixture",
            Provider::OpenAiCompatible,
            "http://127.0.0.1:1/v1",
            "mock",
        )
        .unwrap();
        let aid = a.id;
        let mut s = Snapshot::default();
        s.add_account(a.clone()).unwrap();
        let id = s
            .add_schedule(Schedule::new(a, "job", "prompt", 0, 1, repeat).unwrap())
            .unwrap();
        (s, id, aid)
    }
    fn worker_fixture() -> (tempfile::TempDir, Store, Snapshot, Credentials, Id, Id) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let (state, sid, aid) = state(Some(10));
        store.save(&state).unwrap();
        let mut credentials = Credentials::default();
        credentials
            .set(aid, "synthetic-worker-token".into())
            .unwrap();
        (dir, store, state, credentials, sid, aid)
    }
    /// Test-only synthetic provider result with the exact single-use worker.
    fn synthetic_completion(
        worker: ScheduleWorker,
        result: Result<SendOutcome>,
    ) -> ScheduleCompletion {
        let ScheduleWorker {
            dispatch,
            pin,
            secret,
        } = worker;
        drop(secret);
        ScheduleCompletion {
            dispatch,
            pin,
            result,
        }
    }

    fn confirm_paused(now_ms: u64) -> PausedScheduleRunConfirm {
        PausedScheduleRunConfirm {
            now_ms,
            route_busy: false,
            explicit_confirm: true,
        }
    }

    #[test]
    fn paused_manual_review_claim_completion_and_restart_never_arm_slot() {
        for scenario in 0..4 {
            let (_dir, store, mut s, mut credentials, sid, aid) = worker_fixture();
            s.pause_schedule(sid).unwrap();
            store.save(&s).unwrap();
            let original = s.schedules[0].clone();
            let baseline = std::fs::read(store.path()).unwrap();
            let review =
                PausedScheduleRunReview::prepare(&s, &credentials, sid, MINUTE, false).unwrap();
            assert_eq!(review.original(), &original);
            assert_eq!(std::fs::read(store.path()).unwrap(), baseline);
            let mut leases = BTreeMap::new();
            let worker = store
                .confirm_paused_schedule_run(
                    &mut s,
                    &credentials,
                    &mut leases,
                    review,
                    confirm_paused(MINUTE + 1),
                )
                .unwrap()
                .unwrap();
            let run = worker.dispatch.run;
            assert_eq!(s.schedules[0].next_at_ms, None);
            assert_eq!(s.schedules[0].repeat_minutes, original.repeat_minutes);
            assert!(s.schedules[0].pending());
            assert!(s.schedules[0].history[0].manual);
            assert_eq!(s.schedules[0].history[0].decision_at_ms, Some(MINUTE + 1));
            assert_eq!(s.messages(aid)[0].delivery, Delivery::Sending);
            let durable: Snapshot =
                serde_json::from_slice(&std::fs::read(store.path()).unwrap()).unwrap();
            assert_eq!(durable.schedules[0], s.schedules[0]);
            assert_eq!(durable.messages(aid), s.messages(aid));
            assert!(s.resume_schedule(sid, MINUTE + 2).is_err());
            assert!(
                PausedScheduleRunReview::prepare(&s, &credentials, sid, MINUTE + 2, false).is_err()
            );
            if scenario == 3 {
                // Simulate restart without ever invoking transport.
                drop(worker);
                let recovered = store.load().unwrap();
                assert_eq!(recovered.schedules[0].history[0].outcome, Outcome::Unknown);
                assert_eq!(recovered.messages(aid)[0].delivery, Delivery::Unknown);
                assert_eq!(recovered.schedules[0].next_at_ms, None);
                assert!(!recovered.schedules[0].due(u64::MAX));
                continue;
            }
            if scenario == 2 {
                credentials.set(aid, "replacement".into()).unwrap();
            }
            let result = if scenario == 1 {
                Err(Error::Transport)
            } else {
                Ok(SendOutcome::Reply("synthetic reply".into()))
            };
            let completion = synthetic_completion(worker, result);
            let expected = if scenario == 0 {
                Outcome::Accepted
            } else {
                Outcome::Unknown
            };
            assert_eq!(
                store
                    .complete_schedule_worker(
                        &mut s,
                        &credentials,
                        &mut leases,
                        completion,
                        MINUTE + 2
                    )
                    .unwrap(),
                expected
            );
            assert!(leases.is_empty());
            let loaded = store.load().unwrap();
            assert_eq!(loaded.schedules[0].next_at_ms, None);
            assert!(!loaded.schedules[0].due(u64::MAX));
            assert_eq!(loaded.schedules[0].history[0].id, run);
            assert_eq!(loaded.schedules[0].history[0].outcome, expected);
            assert_eq!(loaded.schedules[0].repeat_minutes, original.repeat_minutes);
            assert_eq!(
                loaded.messages(aid).len(),
                if scenario == 0 { 2 } else { 1 }
            );
        }
    }

    #[test]
    fn paused_manual_review_all_calendar_modes_keep_exact_rule_and_manual_provenance() {
        for rule in [
            "daily@09:00Z",
            "weekly@mon@09:00[Europe/Berlin]",
            "cron@0 9 * * *[UTC]",
        ] {
            let (_dir, store, mut s, credentials, _, aid) = worker_fixture();
            let account = s.account(aid).unwrap().clone();
            let mut schedule = ScheduleMode::parse("unused", rule)
                .unwrap()
                .candidate(account, "calendar", "exact prompt", MINUTE)
                .unwrap();
            schedule.pause();
            let sid = schedule.id;
            s.schedules.clear();
            s.add_schedule(schedule.clone()).unwrap();
            store.save(&s).unwrap();
            let review =
                PausedScheduleRunReview::prepare(&s, &credentials, sid, MINUTE, false).unwrap();
            let mut leases = BTreeMap::new();
            let worker = store
                .confirm_paused_schedule_run(
                    &mut s,
                    &credentials,
                    &mut leases,
                    review,
                    confirm_paused(MINUTE + 1),
                )
                .unwrap()
                .unwrap();
            assert_eq!(s.schedules[0].next_at_ms, None);
            assert!(s.schedules[0].history[0].manual);
            let completion =
                synthetic_completion(worker, Ok(SendOutcome::Accepted { remote_id: None }));
            store
                .complete_schedule_worker(&mut s, &credentials, &mut leases, completion, MINUTE + 2)
                .unwrap();
            let mut reloaded = store.load().unwrap().schedules.remove(0);
            assert_eq!(reloaded.history[0].slot_ms, MINUTE + 1);
            assert_eq!(reloaded.history[0].outcome, Outcome::Accepted);
            reloaded.history.clear();
            assert_eq!(reloaded, schedule);
        }
    }

    #[test]
    fn paused_manual_review_rejects_stale_inputs_busy_clock_and_no_confirmation() {
        for scenario in 0..10 {
            let (_dir, store, mut s, mut credentials, sid, aid) = worker_fixture();
            s.pause_schedule(sid).unwrap();
            store.save(&s).unwrap();
            let review =
                PausedScheduleRunReview::prepare(&s, &credentials, sid, MINUTE, false).unwrap();
            let mut confirm = confirm_paused(MINUTE + 1);
            let mut leases = BTreeMap::new();
            match scenario {
                0 => confirm.explicit_confirm = false,
                1 => confirm.route_busy = true,
                2 => confirm.now_ms = MINUTE - 1,
                3 => {
                    s.resume_schedule(sid, MINUTE).unwrap();
                }
                4 => {
                    s.schedules[0].prompt = "edited".into();
                }
                5 => {
                    s.account_mut(aid).unwrap().model = "new model".into();
                }
                6 => {
                    credentials.set(aid, "other".into()).unwrap();
                    credentials
                        .set(aid, "synthetic-worker-token".into())
                        .unwrap();
                }
                7 => {
                    s.create_owned_room("group", vec![aid], crate::RoomMode::Manual)
                        .unwrap();
                }
                8 => {
                    leases.insert(aid, Arc::new(AtomicBool::new(false)));
                }
                _ => {
                    // Another explicit manual run changed exact history even
                    // though the original schedule remains paused.
                    let current =
                        PausedScheduleRunReview::prepare(&s, &credentials, sid, MINUTE, false)
                            .unwrap();
                    let worker = store
                        .confirm_paused_schedule_run(
                            &mut s,
                            &credentials,
                            &mut leases,
                            current,
                            confirm_paused(MINUTE + 1),
                        )
                        .unwrap()
                        .unwrap();
                    let completion = synthetic_completion(worker, Err(Error::Transport));
                    store
                        .complete_schedule_worker(
                            &mut s,
                            &credentials,
                            &mut leases,
                            completion,
                            MINUTE + 2,
                        )
                        .unwrap();
                    confirm.now_ms = MINUTE + 3;
                }
            }
            store.save(&s).unwrap();
            let before = std::fs::read(store.path()).unwrap();
            let prior = s.schedules[0].clone();
            assert!(matches!(
                store.confirm_paused_schedule_run(
                    &mut s,
                    &credentials,
                    &mut leases,
                    review,
                    confirm
                ),
                Err(Error::Conflict)
            ));
            assert_eq!(s.schedules[0], prior);
            assert_eq!(std::fs::read(store.path()).unwrap(), before);
        }
        // Once, enabled recurrence, absent credentials and stale clock
        // cannot even produce a review.
        let (_dir, _store, mut s, mut credentials, sid, aid) = worker_fixture();
        assert!(PausedScheduleRunReview::prepare(&s, &credentials, sid, MINUTE, false).is_err());
        s.pause_schedule(sid).unwrap();
        s.schedules[0].repeat_minutes = None;
        assert!(PausedScheduleRunReview::prepare(&s, &credentials, sid, MINUTE, false).is_err());
        s.schedules[0].absolute_once =
            Some(AbsoluteOnce::parse("once@2027-01-04T09:30:00Z").unwrap());
        assert!(PausedScheduleRunReview::prepare(&s, &credentials, sid, MINUTE, false).is_err());
        s.schedules[0].absolute_once = None;
        s.schedules[0].repeat_minutes = Some(10);
        credentials.remove(aid);
        assert!(matches!(
            PausedScheduleRunReview::prepare(&s, &credentials, sid, MINUTE, false),
            Err(Error::MissingCredential)
        ));
    }

    fn challenge_fixture(
        repeat: Option<u32>,
    ) -> (
        tempfile::TempDir,
        Store,
        Snapshot,
        Credentials,
        Id,
        Id,
        Vec<Id>,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("challenge.json"))
            .lock()
            .unwrap();
        let dot = |name: &str, profile: &str, room: &str| {
            let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(profile.into());
            a.remote_room = Some(room.into());
            a
        };
        let a = dot("Fixture", "profile-a", "room-a");
        let alias = dot("Other local UUID", "profile-a", "room-alias");
        let independent = dot("Independent", "profile-b", "room-b");
        let mut state = Snapshot::default();
        let mut credentials = Credentials::default();
        for account in [&a, &alias, &independent] {
            state.add_account(account.clone()).unwrap();
            credentials
                .set(account.id, "synthetic-only-token".into())
                .unwrap();
        }
        let first = state
            .add_schedule(Schedule::new(a.clone(), "first", "first prompt", 0, 1, repeat).unwrap())
            .unwrap();
        let mut same = Vec::new();
        same.push(
            state
                .add_schedule(
                    Schedule::new(a.clone(), "other interval", "next prompt", 0, 1, Some(20))
                        .unwrap(),
                )
                .unwrap(),
        );
        same.push(
            state
                .add_schedule(
                    Schedule::new(a.clone(), "relative once", "once", 0, 2, None).unwrap(),
                )
                .unwrap(),
        );
        let absolute = AbsoluteOnce::parse("once@2027-01-01T00:00:00Z").unwrap();
        same.push(
            state
                .add_schedule(
                    Schedule::new_absolute_once(
                        a.clone(),
                        "absolute",
                        "absolute prompt",
                        0,
                        absolute,
                    )
                    .unwrap(),
                )
                .unwrap(),
        );
        let stale_target = state
            .add_schedule(
                Schedule::new(a.clone(), "old route", "old prompt", 0, 4, Some(10)).unwrap(),
            )
            .unwrap();
        state
            .schedules
            .iter_mut()
            .find(|s| s.id == stale_target)
            .unwrap()
            .target
            .remote_room = Some("old-room".into());
        same.push(stale_target);
        let already_paused = state
            .add_schedule(Schedule::new(a.clone(), "paused", "preserve", 0, 5, Some(5)).unwrap())
            .unwrap();
        state.pause_schedule(already_paused).unwrap();
        for other in [alias, independent] {
            state
                .add_schedule(
                    Schedule::new(other, "unaffected", "other prompt", 0, 1, Some(10)).unwrap(),
                )
                .unwrap();
        }
        store.save(&state).unwrap();
        (dir, store, state, credentials, first, a.id, same)
    }

    #[test]
    fn typed_challenge_pause_preserves_live_claim_and_requires_exact_callback() {
        let (_dir, store, mut state, credentials, sid, aid, _same) = challenge_fixture(Some(10));
        let dispatch = store
            .claim_due(&mut state, sid, MINUTE, false, true)
            .unwrap()
            .unwrap();
        let mut leases = BTreeMap::new();
        let worker = store
            .admit_schedule_worker(&mut state, &credentials, &mut leases, dispatch, MINUTE)
            .unwrap()
            .unwrap();
        let original = state.clone();
        let bytes = std::fs::read(store.path()).unwrap();
        let actual = worker.pin.cancellation();
        let replacement = Arc::new(AtomicBool::new(false));
        for e in [
            Error::Http(401),
            Error::Http(403),
            Error::Http(429),
            Error::Protocol,
            Error::Transport,
        ] {
            assert!(
                store
                    .pause_dot_challenge_schedules(
                        &mut state,
                        &credentials,
                        &worker.pin,
                        leases.get(&aid),
                        &e
                    )
                    .is_err()
            );
        }
        assert!(
            store
                .pause_dot_challenge_schedules(
                    &mut state,
                    &credentials,
                    &worker.pin,
                    Some(&replacement),
                    &Error::DotChallenge
                )
                .is_err()
        );
        assert!(
            store
                .pause_dot_challenge_schedules(
                    &mut state,
                    &credentials,
                    &worker.pin,
                    None,
                    &Error::DotChallenge
                )
                .is_err()
        );
        let mut changed_credentials = credentials.clone();
        changed_credentials.set(aid, "changed".into()).unwrap();
        assert!(
            store
                .pause_dot_challenge_schedules(
                    &mut state,
                    &changed_credentials,
                    &worker.pin,
                    leases.get(&aid),
                    &Error::DotChallenge
                )
                .is_err()
        );

        assert_eq!(std::fs::read(store.path()).unwrap(), bytes);
        let count = store
            .pause_dot_challenge_schedules(
                &mut state,
                &credentials,
                &worker.pin,
                leases.get(&aid),
                &Error::DotChallenge,
            )
            .unwrap();
        assert_eq!(count, 5);
        for old in &original.schedules {
            let mut expected = old.clone();
            if old.target.id == aid {
                expected.pause();
            }
            assert_eq!(
                state.schedules.iter().find(|s| s.id == old.id).unwrap(),
                &expected
            );
        }
        assert_eq!(state.messages(aid), original.messages(aid));
        assert_eq!(state.messages(aid)[0].delivery, Delivery::Sending);
        assert!(
            state
                .schedules
                .iter()
                .find(|s| s.id == sid)
                .unwrap()
                .pending()
        );
        assert!(Arc::ptr_eq(leases.get(&aid).unwrap(), &actual));
        assert!(!actual.load(std::sync::atomic::Ordering::Acquire));
        // Original active worker's actual completion remains authoritative.
        let completion = synthetic_completion(worker, Err(Error::DotChallenge));
        assert_eq!(
            completion.current_dot_challenge_account(&state, &credentials, &leases),
            Some(aid)
        );
        let report = store
            .complete_schedule_worker_report(
                &mut state,
                &credentials,
                &mut leases,
                completion,
                MINUTE + 1,
            )
            .unwrap();
        assert_eq!(
            report,
            ScheduleCompletionReport {
                outcome: Outcome::Unknown,
                challenge_account: Some(aid)
            }
        );
        assert_eq!(state.messages(aid)[0].delivery, Delivery::Unknown);
        assert!(leases.is_empty());
    }

    #[test]
    fn schedule_challenge_report_distinguishes_current_evidence_stale_and_save_failure() {
        for scenario in 0..4 {
            let (_dir, store, mut state, mut credentials, sid, aid, _same) =
                challenge_fixture(Some(10));
            let dispatch = store
                .claim_due(&mut state, sid, MINUTE, false, true)
                .unwrap()
                .unwrap();
            let mut leases = BTreeMap::new();
            let worker = store
                .admit_schedule_worker(&mut state, &credentials, &mut leases, dispatch, MINUTE)
                .unwrap()
                .unwrap();
            let own = worker.pin.cancellation();
            let mut completion = synthetic_completion(
                worker,
                if scenario == 1 {
                    Err(Error::Http(403))
                } else {
                    Err(Error::DotChallenge)
                },
            );
            match scenario {
                0 => credentials.set(aid, "new-generation".into()).unwrap(),
                2 => completion.dispatch.message.text = "forged claim".into(),
                3 => {
                    let mut newer = state.clone();
                    newer
                        .accounts
                        .iter_mut()
                        .find(|a| a.id != aid)
                        .unwrap()
                        .name = "newer".into();
                    store.save(&newer).unwrap();
                }
                _ => {}
            }
            let bytes = std::fs::read(store.path()).unwrap();
            assert_eq!(
                completion.current_dot_challenge_account(&state, &credentials, &leases),
                (scenario == 3).then_some(aid)
            );
            let report = store.complete_schedule_worker_report(
                &mut state,
                &credentials,
                &mut leases,
                completion,
                MINUTE + 1,
            );
            if scenario >= 2 {
                assert!(report.is_err());
                assert_eq!(std::fs::read(store.path()).unwrap(), bytes);
                assert!(Arc::ptr_eq(leases.get(&aid).unwrap(), &own));
            } else {
                assert_eq!(
                    report.unwrap(),
                    ScheduleCompletionReport {
                        outcome: if scenario == 0 {
                            Outcome::Unknown
                        } else {
                            Outcome::Failed
                        },
                        challenge_account: None
                    }
                );
                assert!(leases.is_empty());
            }
        }
    }

    #[test]
    fn initial_loaded_prior_challenge_pause_and_zero_count_do_not_rewrite_stale_disk() {
        let (_dir, store, mut state, credentials, sid, aid, _same) = challenge_fixture(Some(10));
        let dispatch = store
            .claim_due(&mut state, sid, MINUTE, false, true)
            .unwrap()
            .unwrap();
        let raw_state = state;
        drop(dispatch);
        let path = store.path().to_owned();
        drop(store);
        let store = Store::new(path.clone()).lock().unwrap();
        let mut recovered = store.load().unwrap();
        assert_eq!(recovered.messages(aid)[0].delivery, Delivery::Unknown);
        let pin = WorkerRoutePin::capture(&recovered, &credentials, aid, RouteUse::Direct).unwrap();
        let lease = pin.cancellation();
        let before = std::fs::read(&path).unwrap();
        let mut stale = raw_state;
        assert!(
            store
                .pause_dot_challenge_schedules(
                    &mut stale,
                    &credentials,
                    &pin,
                    Some(&lease),
                    &Error::DotChallenge
                )
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let count = store
            .pause_dot_challenge_schedules(
                &mut recovered,
                &credentials,
                &pin,
                Some(&lease),
                &Error::DotChallenge,
            )
            .unwrap();
        assert_eq!(count, 5);
        assert_eq!(recovered.messages(aid)[0].delivery, Delivery::Unknown);
        assert_eq!(
            recovered
                .schedules
                .iter()
                .find(|s| s.id == sid)
                .unwrap()
                .history[0]
                .outcome,
            Outcome::Unknown
        );
        let now = std::fs::read(&path).unwrap();
        let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
        assert_eq!(
            store
                .pause_dot_challenge_schedules(
                    &mut recovered,
                    &credentials,
                    &pin,
                    Some(&lease),
                    &Error::DotChallenge
                )
                .unwrap(),
            0
        );
        assert_eq!(std::fs::read(&path).unwrap(), now);
        assert_eq!(
            std::fs::metadata(&path).unwrap().modified().unwrap(),
            modified
        );
        let mut newer = recovered.clone();
        newer.resume_schedule(sid, MINUTE + 1).unwrap();
        store.save(&newer).unwrap();
        let after = std::fs::read(&path).unwrap();
        assert!(
            store
                .pause_dot_challenge_schedules(
                    &mut recovered,
                    &credentials,
                    &pin,
                    Some(&lease),
                    &Error::DotChallenge
                )
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), after);
        assert!(
            newer
                .schedules
                .iter()
                .find(|s| s.id == sid)
                .unwrap()
                .next_at_ms
                .is_some()
        );
    }

    #[test]
    fn typed_challenge_pause_rejects_wrong_provider_missing_credentials_and_changed_route() {
        let (_dir, store, mut state, credentials, _sid, aid, _same) = challenge_fixture(Some(10));
        let without = Credentials::default();
        let pin = WorkerRoutePin::capture(&state, &without, aid, RouteUse::Direct).unwrap();
        let lease = pin.cancellation();
        let bytes = std::fs::read(store.path()).unwrap();
        assert!(
            store
                .pause_dot_challenge_schedules(
                    &mut state,
                    &without,
                    &pin,
                    Some(&lease),
                    &Error::DotChallenge
                )
                .is_err()
        );
        assert_eq!(std::fs::read(store.path()).unwrap(), bytes);
        let canceled =
            WorkerRoutePin::capture(&state, &credentials, aid, RouteUse::Direct).unwrap();
        let canceled_lease = canceled.cancellation();
        canceled_lease.store(true, std::sync::atomic::Ordering::Release);
        assert!(
            store
                .pause_dot_challenge_schedules(
                    &mut state,
                    &credentials,
                    &canceled,
                    Some(&canceled_lease),
                    &Error::DotChallenge
                )
                .is_err()
        );
        assert_eq!(std::fs::read(store.path()).unwrap(), bytes);
        let pin = WorkerRoutePin::capture(&state, &credentials, aid, RouteUse::Direct).unwrap();
        let lease = pin.cancellation();
        state.account_mut(aid).unwrap().remote_room = Some("changed-route".into());
        store.save(&state).unwrap();
        let bytes = std::fs::read(store.path()).unwrap();
        assert!(
            store
                .pause_dot_challenge_schedules(
                    &mut state,
                    &credentials,
                    &pin,
                    Some(&lease),
                    &Error::DotChallenge
                )
                .is_err()
        );
        assert_eq!(std::fs::read(store.path()).unwrap(), bytes);
        let (_dir, store, mut state, credentials, _sid, aid) = worker_fixture();
        let pin = WorkerRoutePin::capture(&state, &credentials, aid, RouteUse::Direct).unwrap();
        let lease = pin.cancellation();
        let bytes = std::fs::read(store.path()).unwrap();
        assert!(
            store
                .pause_dot_challenge_schedules(
                    &mut state,
                    &credentials,
                    &pin,
                    Some(&lease),
                    &Error::DotChallenge
                )
                .is_err()
        );
        assert_eq!(std::fs::read(store.path()).unwrap(), bytes);
    }

    #[test]
    fn current_dot_challenge_retires_exact_claim_unknown_and_pauses_only_local_account() {
        let (_dir, store, mut state, credentials, sid, aid, same) = challenge_fixture(Some(10));
        let dispatch = store
            .claim_due(&mut state, sid, MINUTE, false, true)
            .unwrap()
            .unwrap();
        let run = dispatch.run;
        let prior = state.schedules.clone();
        let mut leases = BTreeMap::new();
        let worker = store
            .admit_schedule_worker(&mut state, &credentials, &mut leases, dispatch, MINUTE)
            .unwrap()
            .unwrap();
        let completion = synthetic_completion(worker, Err(Error::DotChallenge));
        assert_eq!(
            store
                .complete_schedule_worker(
                    &mut state,
                    &credentials,
                    &mut leases,
                    completion,
                    MINUTE + 1
                )
                .unwrap(),
            Outcome::Unknown
        );
        assert!(leases.is_empty());
        let completed = state.schedules.iter().find(|s| s.id == sid).unwrap();
        assert!(completed.next_at_ms.is_none());
        assert_eq!(completed.history.len(), 1);
        assert_eq!(completed.history[0].id, run);
        assert_eq!(completed.history[0].outcome, Outcome::Unknown);
        assert_eq!(state.messages(aid).len(), 1);
        assert_eq!(state.messages(aid)[0].id, run);
        assert_eq!(state.messages(aid)[0].delivery, Delivery::Unknown);
        assert!(state.messages(aid)[0].remote_id.is_none());
        for old in prior.iter().filter(|s| s.id != sid) {
            let current = state.schedules.iter().find(|s| s.id == old.id).unwrap();
            let mut expected = old.clone();
            if same.contains(&old.id) {
                expected.pause();
            }
            assert_eq!(current, &expected);
        }
        for local in state.schedules.iter().filter(|s| s.target.id == aid) {
            assert!(!local.due(u64::MAX));
        }
        drop(store);
        let store = Store::new(_dir.path().join("challenge.json"))
            .lock()
            .unwrap();
        let mut loaded = store.load().unwrap();
        assert_eq!(loaded.schedules, state.schedules);
        assert_eq!(loaded.messages(aid), state.messages(aid));
        // Explicitly resuming a recurrence seeks a new future slot, never
        // the challenged run; untouched unconsumed one-shots remain paused.
        loaded.resume_schedule(sid, MINUTE + 1).unwrap();
        let resumed = loaded.schedules.iter().find(|s| s.id == sid).unwrap();
        assert!(resumed.next_at_ms.unwrap() > MINUTE + 1);
        assert_eq!(resumed.history[0].id, run);
        assert_eq!(resumed.history[0].outcome, Outcome::Unknown);
        let relative = same[1];
        loaded.rearm_once_schedule(relative, MINUTE + 1, 2).unwrap();
        let absolute = same[2];
        loaded.resume_schedule(absolute, MINUTE + 1).unwrap();
        assert_eq!(
            loaded
                .schedules
                .iter()
                .find(|s| s.id == absolute)
                .unwrap()
                .next_at_ms,
            prior.iter().find(|s| s.id == absolute).unwrap().next_at_ms
        );
    }

    #[test]
    fn stale_dot_challenge_or_generic_http_never_pauses_other_schedules() {
        for scenario in 0..6 {
            let (_dir, store, mut state, mut credentials, sid, aid, same) =
                challenge_fixture(Some(10));
            let dispatch = store
                .claim_due(&mut state, sid, MINUTE, false, true)
                .unwrap()
                .unwrap();
            let mut leases = BTreeMap::new();
            let worker = store
                .admit_schedule_worker(&mut state, &credentials, &mut leases, dispatch, MINUTE)
                .unwrap()
                .unwrap();
            let other = state
                .schedules
                .iter()
                .filter(|s| same.contains(&s.id))
                .cloned()
                .collect::<Vec<_>>();
            let replacement = Arc::new(AtomicBool::new(false));
            match scenario {
                0 => {
                    credentials.set(aid, "rotated".into()).unwrap();
                    credentials.set(aid, "synthetic-only-token".into()).unwrap();
                }
                1 => {
                    state.account_mut(aid).unwrap().remote_room = Some("changed-room".into());
                    store.save(&state).unwrap();
                }
                2 => {
                    leases.insert(aid, replacement.clone());
                }
                3 => {
                    leases.remove(&aid);
                }
                4 => worker
                    .pin
                    .cancellation()
                    .store(true, std::sync::atomic::Ordering::Release),
                _ => {}
            }
            let result = if scenario == 5 {
                Err(Error::Http(403))
            } else {
                Err(Error::DotChallenge)
            };
            let outcome = store
                .complete_schedule_worker(
                    &mut state,
                    &credentials,
                    &mut leases,
                    synthetic_completion(worker, result),
                    MINUTE + 1,
                )
                .unwrap();
            let current = state.schedules.iter().find(|s| s.id == sid).unwrap();
            if scenario == 5 {
                assert_eq!(outcome, Outcome::Failed);
                assert!(current.next_at_ms.is_some());
            } else {
                assert_eq!(outcome, Outcome::Unknown);
                assert!(current.next_at_ms.is_none());
            }
            for old in &other {
                assert_eq!(
                    state.schedules.iter().find(|s| s.id == old.id).unwrap(),
                    old
                );
            }
            if scenario == 2 {
                assert!(Arc::ptr_eq(leases.get(&aid).unwrap(), &replacement));
            } else {
                assert!(leases.is_empty());
            }
        }
    }

    #[test]
    fn challenge_completion_cannot_cascade_from_stale_disk_prior() {
        let (_dir, store, mut stale, credentials, sid, aid, _same) = challenge_fixture(Some(10));
        let dispatch = store
            .claim_due(&mut stale, sid, MINUTE, false, true)
            .unwrap()
            .unwrap();
        let mut leases = BTreeMap::new();
        let worker = store
            .admit_schedule_worker(&mut stale, &credentials, &mut leases, dispatch, MINUTE)
            .unwrap()
            .unwrap();
        let own = worker.pin.cancellation();
        let mut newer = stale.clone();
        let other = newer.accounts.iter_mut().find(|a| a.id != aid).unwrap();
        other.name = "newer local change".into();
        store.save(&newer).unwrap();
        let before = std::fs::read(store.path()).unwrap();
        let previous = serde_json::to_vec(&stale).unwrap();
        let completion = synthetic_completion(worker, Err(Error::DotChallenge));
        assert!(
            store
                .complete_schedule_worker(
                    &mut stale,
                    &credentials,
                    &mut leases,
                    completion,
                    MINUTE + 1
                )
                .is_err()
        );
        assert_eq!(serde_json::to_vec(&stale).unwrap(), previous);
        assert_eq!(std::fs::read(store.path()).unwrap(), before);
        assert!(Arc::ptr_eq(leases.get(&aid).unwrap(), &own));
        assert_eq!(newer.messages(aid)[0].delivery, Delivery::Sending);
        assert!(
            newer
                .schedules
                .iter()
                .find(|s| s.id == sid)
                .unwrap()
                .next_at_ms
                .is_some()
        );
    }

    #[test]
    fn stale_typed_schedule_marker_requires_exact_prior_for_original_only_retirement() {
        for scenario in 0..5 {
            for newer_prior in [false, true] {
                let (_dir, store, mut state, mut credentials, sid, aid, _) =
                    challenge_fixture(Some(10));
                let dispatch = store
                    .claim_due(&mut state, sid, MINUTE, false, true)
                    .unwrap()
                    .unwrap();
                let run = dispatch.run;
                let mut leases = BTreeMap::new();
                let worker = store
                    .admit_schedule_worker(&mut state, &credentials, &mut leases, dispatch, MINUTE)
                    .unwrap()
                    .unwrap();
                let own = worker.pin.cancellation();
                let replacement = Arc::new(AtomicBool::new(false));
                match scenario {
                    0 => {
                        credentials
                            .set(aid, "different-fixture-token".into())
                            .unwrap();
                    }
                    1 => {
                        state.account_mut(aid).unwrap().remote_room = Some("different-room".into());
                        store.save(&state).unwrap();
                    }
                    2 => {
                        leases.insert(aid, replacement.clone());
                    }
                    3 => own.store(true, std::sync::atomic::Ordering::Release),
                    4 => {
                        leases.remove(&aid);
                    }
                    _ => unreachable!(),
                }
                if newer_prior {
                    let mut newer = state.clone();
                    newer
                        .accounts
                        .iter_mut()
                        .find(|account| account.id != aid)
                        .unwrap()
                        .name = "newer unrelated fixture".into();
                    store.save(&newer).unwrap();
                }
                let prior = serde_json::to_vec(&state).unwrap();
                let before = std::fs::read(store.path()).unwrap();
                let schedules = state.schedules.clone();
                let completion = synthetic_completion(worker, Err(Error::DotChallenge));
                assert_eq!(
                    completion.current_dot_challenge_account(&state, &credentials, &leases),
                    None
                );
                let result = store.complete_schedule_worker_report(
                    &mut state,
                    &credentials,
                    &mut leases,
                    completion,
                    MINUTE + 1,
                );
                if newer_prior {
                    assert!(result.is_err(), "scenario {scenario}");
                    assert_eq!(serde_json::to_vec(&state).unwrap(), prior);
                    assert_eq!(std::fs::read(store.path()).unwrap(), before);
                    assert_eq!(state.messages(aid)[0].delivery, Delivery::Sending);
                    if scenario == 2 {
                        assert!(Arc::ptr_eq(leases.get(&aid).unwrap(), &replacement));
                    } else if scenario == 4 {
                        assert!(!leases.contains_key(&aid));
                    } else {
                        assert!(Arc::ptr_eq(leases.get(&aid).unwrap(), &own));
                    }
                } else {
                    let report = result.unwrap();
                    assert_eq!(report.outcome, Outcome::Unknown);
                    assert_eq!(report.challenge_account, None);
                    assert_eq!(state.messages(aid)[0].id, run);
                    assert_eq!(state.messages(aid)[0].delivery, Delivery::Unknown);
                    let slot = state.schedules.iter().find(|slot| slot.id == sid).unwrap();
                    assert!(slot.next_at_ms.is_none());
                    assert_eq!(slot.history[0].outcome, Outcome::Unknown);
                    for original in schedules.iter().filter(|slot| slot.id != sid) {
                        assert_eq!(
                            state
                                .schedules
                                .iter()
                                .find(|slot| slot.id == original.id)
                                .unwrap(),
                            original
                        );
                    }
                    let disk: Snapshot =
                        serde_json::from_slice(&std::fs::read(store.path()).unwrap()).unwrap();
                    assert_eq!(disk.schedules, state.schedules);
                    assert_eq!(disk.messages(aid), state.messages(aid));
                    if scenario == 2 {
                        assert!(Arc::ptr_eq(leases.get(&aid).unwrap(), &replacement));
                    } else {
                        assert!(leases.is_empty());
                    }
                }
            }
        }
    }

    #[test]
    fn synchronous_cli_exact_challenge_consumes_once_and_rechecks_frozen_due_rows() {
        let (_dir, store, mut state, _credentials, sid, aid, same) = challenge_fixture(None);
        let frozen = state
            .schedules
            .iter()
            .filter(|s| s.target.id == aid && s.due(MINUTE))
            .map(|s| s.id)
            .collect::<Vec<_>>();
        assert!(frozen.contains(&sid));
        assert!(frozen.contains(&same[0]));
        let dispatch = store
            .claim_due(&mut state, sid, MINUTE, false, true)
            .unwrap()
            .unwrap();
        let run = dispatch.run;
        assert_eq!(
            store
                .complete_cli_schedule_dispatch(
                    &mut state,
                    dispatch,
                    Err(Error::DotChallenge),
                    MINUTE + 1
                )
                .unwrap(),
            Outcome::Unknown
        );
        assert!(frozen.iter().all(|id| {
            !state
                .schedules
                .iter()
                .find(|s| s.id == *id)
                .unwrap()
                .due(MINUTE + 1)
        }));
        assert_eq!(state.messages(aid)[0].id, run);
        assert_eq!(state.messages(aid)[0].delivery, Delivery::Unknown);
        assert!(state.rearm_once_schedule(sid, MINUTE + 2, 3).is_err());
        assert!(state.resume_schedule(sid, MINUTE + 2).is_err());
        let loaded = store.load().unwrap();
        assert_eq!(loaded.schedules, state.schedules);
    }

    #[test]
    fn schedule_worker_exact_current_callback_preserves_future_slot() {
        let (_dir, store, mut s, credentials, sid, aid) = worker_fixture();
        let dispatch = store
            .claim_due(&mut s, sid, MINUTE, false, true)
            .unwrap()
            .unwrap();
        let run = dispatch.run;
        let next = s.schedules[0].next_at_ms;
        let mut leases = BTreeMap::new();
        let worker = store
            .admit_schedule_worker(&mut s, &credentials, &mut leases, dispatch, MINUTE)
            .unwrap()
            .unwrap();
        assert!(worker.pin.owns_lease(leases.get(&aid)));
        let completion = synthetic_completion(worker, Ok(SendOutcome::Reply("exact reply".into())));
        assert_eq!(
            store
                .complete_schedule_worker(&mut s, &credentials, &mut leases, completion, MINUTE + 1)
                .unwrap(),
            Outcome::Accepted
        );
        assert!(leases.is_empty());
        let loaded = store.load().unwrap();
        assert_eq!(loaded.schedules[0].next_at_ms, next);
        assert_eq!(loaded.schedules[0].history[0].id, run);
        assert_eq!(loaded.schedules[0].history[0].outcome, Outcome::Accepted);
        assert_eq!(loaded.messages(aid)[0].delivery, Delivery::Accepted);
        assert_eq!(loaded.messages(aid)[1].text, "exact reply");
    }

    #[test]
    fn schedule_worker_stale_callback_retires_only_exact_claim_and_preserves_replacement() {
        for scenario in 0..5 {
            let (_dir, store, mut s, mut credentials, sid, aid) = worker_fixture();
            let dispatch = store
                .claim_due(&mut s, sid, MINUTE, false, true)
                .unwrap()
                .unwrap();
            let run = dispatch.run;
            let mut leases = BTreeMap::new();
            let worker = store
                .admit_schedule_worker(&mut s, &credentials, &mut leases, dispatch, MINUTE)
                .unwrap()
                .unwrap();
            let replacement = Arc::new(AtomicBool::new(false));
            match scenario {
                0 => {
                    credentials.set(aid, "rotated".into()).unwrap();
                    credentials
                        .set(aid, "synthetic-worker-token".into())
                        .unwrap();
                }
                1 => s.account_mut(aid).unwrap().model = "changed".into(),
                2 => {
                    leases.insert(aid, replacement.clone());
                }
                3 => {
                    leases.remove(&aid);
                }
                _ => worker
                    .pin
                    .cancellation()
                    .store(true, std::sync::atomic::Ordering::Release),
            }
            let completion = synthetic_completion(
                worker,
                Ok(SendOutcome::Accepted {
                    remote_id: Some("never-promote".into()),
                }),
            );
            assert_eq!(
                store
                    .complete_schedule_worker(
                        &mut s,
                        &credentials,
                        &mut leases,
                        completion,
                        MINUTE + 2
                    )
                    .unwrap(),
                Outcome::Unknown
            );
            if scenario == 2 {
                assert!(Arc::ptr_eq(leases.get(&aid).unwrap(), &replacement));
            } else {
                assert!(leases.is_empty());
            }
            let loaded = store.load().unwrap();
            assert_eq!(loaded.schedules[0].history[0].id, run);
            assert_eq!(loaded.schedules[0].history[0].outcome, Outcome::Unknown);
            assert!(loaded.schedules[0].next_at_ms.is_none());
            assert_eq!(loaded.messages(aid).len(), 1);
            assert_eq!(loaded.messages(aid)[0].delivery, Delivery::Unknown);
            assert!(loaded.messages(aid)[0].remote_id.is_none());
        }
    }

    #[test]
    fn schedule_worker_post_claim_admission_failure_never_reads_or_replaces_lease() {
        for scenario in 0..3 {
            let (_dir, store, mut s, mut credentials, sid, aid) = worker_fixture();
            let dispatch = store
                .claim_due(&mut s, sid, MINUTE, false, true)
                .unwrap()
                .unwrap();
            let mut leases = BTreeMap::new();
            let replacement = Arc::new(AtomicBool::new(false));
            match scenario {
                0 => credentials.remove(aid),
                1 => s.account_mut(aid).unwrap().name = "changed".into(),
                _ => {
                    leases.insert(aid, replacement.clone());
                }
            }
            assert!(
                store
                    .admit_schedule_worker(&mut s, &credentials, &mut leases, dispatch, MINUTE + 1)
                    .unwrap()
                    .is_none()
            );
            if scenario == 2 {
                assert!(Arc::ptr_eq(leases.get(&aid).unwrap(), &replacement));
            } else {
                assert!(leases.is_empty());
            }
            let loaded = store.load().unwrap();
            assert_eq!(loaded.schedules[0].history[0].outcome, Outcome::Unknown);
            assert!(loaded.schedules[0].next_at_ms.is_none());
            assert_eq!(loaded.messages(aid)[0].delivery, Delivery::Unknown);
        }
    }

    #[test]
    fn schedule_worker_forged_claim_and_failed_save_do_not_commit_or_release() {
        let (dir, store, mut s, credentials, sid, aid) = worker_fixture();
        let mut dispatch = store
            .claim_due(&mut s, sid, MINUTE, false, true)
            .unwrap()
            .unwrap();
        let durable = std::fs::read(store.path()).unwrap();
        let original = dispatch.message.clone();
        dispatch.message.text = "forged".into();
        let mut leases = BTreeMap::new();
        assert!(
            store
                .admit_schedule_worker(&mut s, &credentials, &mut leases, dispatch, MINUTE)
                .is_err()
        );
        assert_eq!(std::fs::read(store.path()).unwrap(), durable);
        assert!(leases.is_empty());
        let dispatch = Dispatch {
            schedule: sid,
            run: original.id,
            account: s.account(aid).unwrap().clone(),
            message: original,
        };
        let worker = store
            .admit_schedule_worker(&mut s, &credentials, &mut leases, dispatch, MINUTE)
            .unwrap()
            .unwrap();
        let own = worker.pin.cancellation();
        let completion =
            synthetic_completion(worker, Ok(SendOutcome::Reply("not durably saved".into())));
        let before = serde_json::to_vec(&s).unwrap();
        let backup = dir.path().join("original.json");
        std::fs::rename(store.path(), &backup).unwrap();
        std::fs::create_dir(store.path()).unwrap();
        assert!(
            store
                .complete_schedule_worker(&mut s, &credentials, &mut leases, completion, MINUTE + 2)
                .is_err()
        );
        assert_eq!(serde_json::to_vec(&s).unwrap(), before);
        assert!(Arc::ptr_eq(leases.get(&aid).unwrap(), &own));
        assert_eq!(std::fs::read(&backup).unwrap(), durable);
        std::fs::remove_dir(store.path()).unwrap();
        std::fs::rename(backup, store.path()).unwrap();
        let recovered = store.load().unwrap();
        assert_eq!(recovered.schedules[0].history[0].outcome, Outcome::Unknown);
        assert_eq!(recovered.messages(aid)[0].delivery, Delivery::Unknown);
        assert_eq!(recovered.messages(aid).len(), 1);
    }

    #[test]
    fn weekdays_utc_strict_format_weekend_and_epoch_boundaries() {
        let rule = CalendarRule::parse_utc("weekdays@09:30Z").unwrap();
        let time = (9 * 60 + 30) * MINUTE;
        assert_eq!(rule.label(), "Weekdays Mon–Fri 09:30 UTC");
        // Unix epoch Thu, day1 Fri, day2 Sat, day3 Sun, day4 Mon.
        assert_eq!(rule.next_after(0).unwrap(), time);
        assert_eq!(rule.next_after(time).unwrap(), DAY + time);
        assert_eq!(rule.next_after(DAY + time - 1).unwrap(), DAY + time);
        for now in [
            DAY + time,
            DAY + time + 1,
            2 * DAY,
            2 * DAY + time,
            3 * DAY,
            3 * DAY + time,
            4 * DAY + time - 1,
        ] {
            assert_eq!(rule.next_after(now).unwrap(), 4 * DAY + time);
        }
        assert_eq!(rule.next_after(4 * DAY + time).unwrap(), 5 * DAY + time);
        assert!(rule.aligned(DAY + time));
        assert!(!rule.aligned(2 * DAY + time));
        assert!(!rule.aligned(3 * DAY + time));
        assert!(rule.aligned(4 * DAY + time));
        assert!(!rule.aligned(4 * DAY + time + 1));
        assert!(rule.next_after(u64::MAX).is_err());
        for invalid in [
            "weekdays@9:30Z",
            "weekdays@09:30",
            "weekdays@09:30+00:00",
            "weekdays@24:00Z",
            "weekdays@09:60Z",
            "weekdays@09:30z",
            "weekdays@mon@09:30Z",
            "weekdays@٠٩:٣٠Z",
            "weekdays@09:30Z ",
            "Weekdays@09:30Z",
            "weekday@09:30Z",
            "cron@0 9 * * 1-5",
        ] {
            assert!(CalendarRule::parse_utc(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn weekdays_next_slot_matches_independent_utc_date_oracle_across_leap_and_year() {
        use time::{Date, Month, Time, Weekday as DayOfWeek};
        let rule = CalendarRule::parse_utc("weekdays@23:59Z").unwrap();
        let first = Date::from_calendar_date(2023, Month::December, 28).unwrap();
        let mut day = first;
        for _ in 0..400 {
            for delta in [0_i64, 86_339, 86_340, 86_399] {
                let now = (day.midnight().assume_utc().unix_timestamp() + delta) as u64 * 1000;
                let mut candidate = day;
                let expected = loop {
                    let slot = candidate
                        .with_time(Time::from_hms(23, 59, 0).unwrap())
                        .assume_utc()
                        .unix_timestamp() as u64
                        * 1000;
                    if !matches!(candidate.weekday(), DayOfWeek::Saturday | DayOfWeek::Sunday)
                        && slot > now
                    {
                        break slot;
                    }
                    candidate = candidate.next_day().unwrap();
                };
                assert_eq!(rule.next_after(now).unwrap(), expected, "{day} + {delta}");
                assert!(rule.aligned(expected));
            }
            day = day.next_day().unwrap();
        }
    }

    #[test]
    fn weekdays_missed_and_manual_near_slot_skip_weekend_without_backlog() {
        let (_dir, store, mut s, credentials, old_sid, aid) = worker_fixture();
        s.pause_schedule(old_sid).unwrap();
        s.delete_schedule(old_sid).unwrap();
        let rule = CalendarRule::parse_utc("weekdays@09:30Z").unwrap();
        let account = s.account(aid).unwrap().clone();
        let friday = DAY + (9 * 60 + 30) * MINUTE;
        let monday = 4 * DAY + (9 * 60 + 30) * MINUTE;
        let sid = s
            .add_schedule(
                Schedule::new_calendar(account, "weekday", "fixture", friday - 2 * MINUTE, rule)
                    .unwrap(),
            )
            .unwrap();
        store.save(&s).unwrap();
        // Friday missed while sleeping until Saturday: exactly one missed
        // history row, no Saturday/Sunday pseudo-slots, next Monday.
        assert!(
            store
                .claim_due(&mut s, sid, 2 * DAY, false, true)
                .unwrap()
                .is_none()
        );
        assert_eq!(s.schedules[0].history.len(), 1);
        assert_eq!(s.schedules[0].history[0].slot_ms, friday);
        assert_eq!(s.schedules[0].history[0].outcome, Outcome::Missed);
        assert_eq!(s.schedules[0].next_at_ms, Some(monday));
        assert!(!s.schedules[0].due(3 * DAY + DAY - 1));
        assert!(s.messages(aid).is_empty());
        // Explicit weekend manual operation preserves distant Monday slot.
        let dispatch = store
            .claim_manual(&mut s, sid, 3 * DAY, false, true)
            .unwrap();
        assert_eq!(s.schedules[0].next_at_ms, Some(monday));
        assert!(s.schedules[0].history[1].manual);
        let mut leases = BTreeMap::new();
        let worker = store
            .admit_schedule_worker(&mut s, &credentials, &mut leases, dispatch, 3 * DAY)
            .unwrap()
            .unwrap();
        let completion =
            synthetic_completion(worker, Ok(SendOutcome::Reply("weekend manual".into())));
        assert_eq!(
            store
                .complete_schedule_worker(
                    &mut s,
                    &credentials,
                    &mut leases,
                    completion,
                    3 * DAY + 1
                )
                .unwrap(),
            Outcome::Accepted
        );
        assert_eq!(store.load().unwrap().schedules[0].next_at_ms, Some(monday));
        // A manual operation within the grace window consumes the intended
        // slot once. The next future weekday is Tuesday, not another Monday.
        let dispatch = store
            .claim_manual(&mut s, sid, monday - 30_000, false, true)
            .unwrap();
        assert_eq!(s.schedules[0].next_at_ms, Some(monday + DAY));
        assert!(s.schedules[0].history.last().unwrap().manual);
        let worker = store
            .admit_schedule_worker(&mut s, &credentials, &mut leases, dispatch, monday - 30_000)
            .unwrap()
            .unwrap();
        let completion = synthetic_completion(worker, Ok(SendOutcome::Reply("near slot".into())));
        store
            .complete_schedule_worker(
                &mut s,
                &credentials,
                &mut leases,
                completion,
                monday - 29_999,
            )
            .unwrap();
        let persisted = store.load().unwrap();
        assert_eq!(persisted.schedules[0].history.len(), 3);
        assert_eq!(persisted.schedules[0].next_at_ms, Some(monday + DAY));
        assert!(!persisted.schedules[0].due(monday));
    }

    #[test]
    fn weekdays_friday_near_manual_and_resume_reject_weekend_timed_rows() {
        let (mut s, _, aid) = state(None);
        s.schedules.clear();
        let rule = CalendarRule::parse_utc("weekdays@09:30Z").unwrap();
        let account = s.account(aid).unwrap().clone();
        let friday = DAY + (9 * 60 + 30) * MINUTE;
        let monday = 4 * DAY + (9 * 60 + 30) * MINUTE;
        let job = Schedule::new_calendar(account, "weekdays", "fixture", friday - 2 * MINUTE, rule)
            .unwrap();
        let mut forged = job.clone();
        forged.next_at_ms = Some(friday + DAY);
        assert!(forged.validate().is_err());
        forged = job.clone();
        forged.history.push(Run {
            id: Id::new_v4(),
            slot_ms: friday + DAY,
            decision_at_ms: None,
            finished_ms: Some(friday + DAY),
            outcome: Outcome::Missed,
            manual: false,
            archived_rule: None,
        });
        forged.next_at_ms = Some(monday);
        assert!(forged.validate().is_err());
        let sid = s.add_schedule(job).unwrap();
        let d = s
            .claim_manual_schedule(sid, friday - 30_000, false, true)
            .unwrap();
        assert_eq!(s.schedules[0].next_at_ms, Some(monday));
        s.finish_schedule(sid, d.run, Err(Error::Cancelled), friday - 29_999)
            .unwrap();
        s.pause_schedule(sid).unwrap();
        s.resume_schedule(sid, 3 * DAY).unwrap();
        assert_eq!(s.schedules[0].next_at_ms, Some(monday));
    }

    #[test]
    fn calendar_strict_utc_and_epoch_alignment() {
        let daily = CalendarRule::parse_utc("daily@09:30Z").unwrap();
        let morning = 570 * MINUTE;
        assert_eq!(daily.next_after(0).unwrap(), morning);
        assert_eq!(daily.next_after(morning - 1).unwrap(), morning);
        assert_eq!(daily.next_after(morning).unwrap(), DAY + morning);
        let monday = CalendarRule::parse_utc("weekly@mon@00:00Z").unwrap();
        assert_eq!(monday.next_after(0).unwrap(), 4 * DAY);
        assert_eq!(monday.next_after(4 * DAY).unwrap(), 11 * DAY);
        let thursday = CalendarRule::parse_utc("weekly@thu@00:00Z").unwrap();
        assert_eq!(thursday.next_after(0).unwrap(), WEEK);
        for raw in [
            "daily@9:30Z",
            "daily@09:30",
            "daily@24:00Z",
            "daily@00:60Z",
            "weekly@Mon@09:30Z",
            "weekly@moo@09:30Z",
            "weekly@mon@09:30+01:00",
            "daily@٠٩:٣٠Z",
        ] {
            assert!(CalendarRule::parse_utc(raw).is_err(), "{raw}");
        }
        assert!(daily.next_after(u64::MAX).is_err());
    }
    #[test]
    fn calendar_manual_resume_recovery_and_stale_scope() {
        let (mut state, _, aid) = state(None);
        state.schedules.clear();
        let a = state.account(aid).unwrap().clone();
        let rule = CalendarRule::parse_utc("daily@00:10Z").unwrap();
        let job = Schedule::new_calendar(a, "daily", "utc", 0, rule).unwrap();
        let sid = state.add_schedule(job).unwrap();
        assert_eq!(state.schedules[0].next_at_ms, Some(10 * MINUTE));
        let run = state
            .claim_manual_schedule(sid, 2 * MINUTE, false, true)
            .unwrap();
        assert_eq!(state.schedules[0].next_at_ms, Some(10 * MINUTE));
        state
            .finish_schedule(
                sid,
                run.run,
                Ok(SendOutcome::Reply("manual".into())),
                2 * MINUTE + 1,
            )
            .unwrap();
        let run = state
            .claim_manual_schedule(sid, 9 * MINUTE, false, true)
            .unwrap();
        assert_eq!(state.schedules[0].next_at_ms, Some(DAY + 10 * MINUTE));
        let dir = tempfile::tempdir().unwrap();
        let store = crate::Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(&state).unwrap();
        let mut recovered = store.load().unwrap();
        assert_eq!(
            recovered.schedules[0].history.last().unwrap().outcome,
            Outcome::Unknown
        );
        assert!(
            recovered
                .messages(aid)
                .iter()
                .any(|m| m.id == run.run && m.delivery == Delivery::Unknown)
        );
        assert!(!recovered.schedules[0].due(10 * MINUTE));
        recovered.schedules[0].pause();
        recovered.schedules[0].resume(2 * DAY + 5 * MINUTE).unwrap();
        assert_eq!(
            recovered.schedules[0].next_at_ms,
            Some(2 * DAY + 10 * MINUTE)
        );
        recovered.account_mut(aid).unwrap().model = "different".into();
        assert!(
            recovered
                .claim_schedule(sid, 2 * DAY + 10 * MINUTE, false, true)
                .unwrap()
                .is_none()
        );
        assert_eq!(
            recovered.schedules[0].history.last().unwrap().outcome,
            Outcome::TargetChanged
        );
        assert_eq!(recovered.schedules[0].next_at_ms, None);
    }
    #[test]
    fn calendar_schema_rejects_mutually_exclusive_or_unaligned_state() {
        let (state, _, aid) = state(None);
        let a = state.account(aid).unwrap().clone();
        let old = serde_json::to_value(&state.schedules[0]).unwrap();
        assert!(old.get("calendar").is_none());
        let decoded: Schedule = serde_json::from_value(old).unwrap();
        assert_eq!(decoded.calendar, None);
        let mut new = Schedule::new_calendar(
            a,
            "job",
            "prompt",
            0,
            CalendarRule::parse_utc("weekly@fri@04:20Z").unwrap(),
        )
        .unwrap();
        new.repeat_minutes = Some(10);
        assert!(new.validate().is_err());
        new.repeat_minutes = None;
        new.next_at_ms = Some(new.next_at_ms.unwrap() + MINUTE);
        assert!(new.validate().is_err());
    }
    #[test]
    fn claim_advances_without_duplicate_or_crash_replay() {
        let (mut s, id, aid) = state(Some(1));
        assert!(s.claim_schedule(id, MINUTE - 1, false, true).is_err());
        let d = s.claim_schedule(id, MINUTE, false, true).unwrap().unwrap();
        assert_eq!(s.messages(aid)[0].id, d.run);
        assert_eq!(s.schedules[0].next_at_ms, Some(2 * MINUTE));
        assert!(s.claim_schedule(id, MINUTE, false, true).is_err());
        let dir = tempfile::tempdir().unwrap();
        let store = crate::Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(&s).unwrap();
        let recovered = store.load().unwrap();
        assert_eq!(recovered.messages(aid)[0].delivery, Delivery::Unknown);
        assert_eq!(recovered.schedules[0].history[0].outcome, Outcome::Unknown);
        assert!(!recovered.schedules[0].due(MINUTE));
    }
    #[test]
    fn missed_busy_missing_credential_and_changed_target_never_dispatch() {
        let (mut s, id, aid) = state(Some(2));
        assert!(
            s.claim_schedule(id, 4 * MINUTE, false, true)
                .unwrap()
                .is_none()
        );
        assert_eq!(s.schedules[0].history[0].outcome, Outcome::Missed);
        assert_eq!(s.schedules[0].next_at_ms, Some(5 * MINUTE));
        assert!(
            s.claim_schedule(id, 5 * MINUTE, true, true)
                .unwrap()
                .is_none()
        );
        assert_eq!(s.schedules[0].history[1].outcome, Outcome::Busy);
        assert!(
            s.claim_schedule(id, 7 * MINUTE, false, false)
                .unwrap()
                .is_none()
        );
        assert_eq!(
            s.schedules[0].history[2].outcome,
            Outcome::MissingCredential
        );
        s.account_mut(aid).unwrap().model = "changed".into();
        assert!(
            s.claim_schedule(id, 9 * MINUTE, false, true)
                .unwrap()
                .is_none()
        );
        assert_eq!(s.schedules[0].history[3].outcome, Outcome::TargetChanged);
        assert_eq!(s.schedules[0].next_at_ms, None);
        assert!(s.messages(aid).is_empty());
    }
    #[test]
    fn stale_exact_target_retires_due_slot_even_when_late_or_pending() {
        // More than the finite one-minute grace: a valid route skips as
        // Missed, while a changed exact route must pause, not retain an
        // armed future slot.
        for (busy, credential) in [(false, true), (true, false)] {
            let (mut s, sid, aid) = state(Some(2));
            let now = MINUTE + GRACE + 1;
            s.account_mut(aid).unwrap().model = "replacement model".into();
            let dir = tempfile::tempdir().unwrap();
            let store = Store::new(dir.path().join("workspace.json"))
                .lock()
                .unwrap();
            store.save(&s).unwrap();
            assert!(
                store
                    .claim_due(&mut s, sid, now, busy, credential)
                    .unwrap()
                    .is_none()
            );
            let row = &s.schedules[0];
            assert_eq!(row.next_at_ms, None);
            assert_eq!(row.history.len(), 1);
            assert_eq!(row.history[0].outcome, Outcome::TargetChanged);
            assert_eq!(row.history[0].slot_ms, MINUTE);
            assert_eq!(row.history[0].decision_at_ms, Some(now));
            assert!(s.messages(aid).is_empty());
            assert_eq!(store.load().unwrap().schedules, s.schedules);
            let bytes = std::fs::read(store.path()).unwrap();
            assert!(!s.schedules[0].due(u64::MAX));
            assert!(s.resume_schedule(sid, now).is_err());
            assert_eq!(std::fs::read(store.path()).unwrap(), bytes);
        }

        let (mut current, sid, _) = state(Some(2));
        assert!(
            current
                .claim_schedule(sid, MINUTE + GRACE + 1, false, true)
                .unwrap()
                .is_none()
        );
        assert_eq!(current.schedules[0].history[0].outcome, Outcome::Missed);
        assert_eq!(current.schedules[0].next_at_ms, Some(3 * MINUTE));

        // An earlier exact dispatch may already be in flight. Target drift
        // must still pause all future slots and retain the original claim;
        // it must not cancel it by changing its history or add a new send.
        let (mut s, sid, aid) = state(Some(2));
        let first = s.claim_schedule(sid, MINUTE, false, true).unwrap().unwrap();
        let prior = s.schedules[0].history[0].clone();
        s.account_mut(aid).unwrap().model = "replacement model".into();
        let slot = s.schedules[0].next_at_ms.unwrap();
        assert!(s.claim_schedule(sid, slot, true, true).unwrap().is_none());
        assert_eq!(s.schedules[0].next_at_ms, None);
        assert_eq!(s.schedules[0].history.len(), 2);
        assert_eq!(s.schedules[0].history[0], prior);
        assert_eq!(s.schedules[0].history[1].outcome, Outcome::TargetChanged);
        assert_eq!(s.messages(aid).len(), 1);
        assert_eq!(s.messages(aid)[0].id, first.run);
        assert_eq!(s.messages(aid)[0].delivery, Delivery::Sending);
        assert_eq!(
            s.finish_schedule(sid, first.run, Err(Error::Cancelled), slot)
                .unwrap(),
            Outcome::Unknown
        );
        assert_eq!(s.schedules[0].history[0].outcome, Outcome::Unknown);
        assert_eq!(s.schedules[0].history[1].outcome, Outcome::TargetChanged);
        assert_eq!(s.schedules[0].next_at_ms, None);
        assert_eq!(s.messages(aid).len(), 1);
        assert_eq!(s.messages(aid)[0].delivery, Delivery::Unknown);
        s.validate().unwrap();
    }

    #[test]
    fn local_decision_timestamp_distinguishes_claim_grace_skip_and_reload() {
        for (now, busy, credential, expected) in [
            (MINUTE, false, true, Outcome::Claimed),
            (2 * MINUTE, false, true, Outcome::Claimed),
            (2 * MINUTE + 1, false, true, Outcome::Missed),
            (MINUTE + 7, true, true, Outcome::Busy),
            (MINUTE + 8, false, false, Outcome::MissingCredential),
        ] {
            let (mut state, sid, aid) = state(Some(10));
            let dir = tempfile::tempdir().unwrap();
            let store = Store::new(dir.path().join("workspace.json"))
                .lock()
                .unwrap();
            store.save(&state).unwrap();
            let dispatch = store
                .claim_due(&mut state, sid, now, busy, credential)
                .unwrap();
            let run = &state.schedules[0].history[0];
            assert_eq!(run.slot_ms, MINUTE);
            assert_eq!(run.decision_at_ms, Some(now));
            assert_eq!(run.outcome, expected);
            assert_eq!(
                run.finished_ms,
                if expected == Outcome::Claimed {
                    None
                } else {
                    Some(now)
                }
            );
            assert_eq!(dispatch.is_some(), expected == Outcome::Claimed);
            assert_eq!(
                run.history_decision_label(),
                format!("Local decision: {}", slot_label(now))
            );
            let stored: Snapshot =
                serde_json::from_slice(&std::fs::read(store.path()).unwrap()).unwrap();
            assert_eq!(stored.schedules, state.schedules);
            let recovered = store.load().unwrap();
            let recovered_run = &recovered.schedules[0].history[0];
            assert_eq!(recovered_run.id, run.id);
            assert_eq!(recovered_run.decision_at_ms, Some(now));
            assert_eq!(recovered_run.slot_ms, MINUTE);
            assert_eq!(
                recovered.schedules[0].next_at_ms,
                state.schedules[0].next_at_ms
            );
            if expected == Outcome::Claimed {
                assert_eq!(recovered_run.outcome, Outcome::Unknown);
                assert_eq!(recovered.messages(aid)[0].delivery, Delivery::Unknown);
                assert!(!recovered.schedules[0].due(now));
            } else {
                assert_eq!(recovered_run, run);
                assert!(recovered.messages(aid).is_empty());
            }
        }
    }

    #[test]
    fn local_decision_legacy_and_clock_rollback_do_not_invent_timestamp_or_rearm() {
        let (mut state, sid, _) = state(Some(10));
        let decision = MINUTE + 10_000;
        let dispatch = state
            .claim_schedule(sid, decision, false, true)
            .unwrap()
            .unwrap();
        let next = state.schedules[0].next_at_ms;
        // Wall clock may move backwards between claim and completion. Keep
        // the exact local decision rather than clamping it or changing the
        // existing finish and future-slot behavior.
        assert_eq!(
            state
                .finish_schedule(sid, dispatch.run, Err(Error::Cancelled), MINUTE - 1)
                .unwrap(),
            Outcome::Unknown
        );
        let run = &state.schedules[0].history[0];
        assert_eq!(run.decision_at_ms, Some(decision));
        assert_eq!(run.finished_ms, Some(MINUTE));
        assert_eq!(state.schedules[0].next_at_ms, next);
        state.validate().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(&state).unwrap();
        assert_eq!(store.load().unwrap().schedules, state.schedules);

        let mut legacy = serde_json::to_value(&state).unwrap();
        legacy["schedules"][0]["history"][0]
            .as_object_mut()
            .unwrap()
            .remove("decision_at_ms");
        let old: Snapshot = serde_json::from_value(legacy).unwrap();
        old.validate().unwrap();
        let historical = &old.schedules[0].history[0];
        assert_eq!(historical.decision_at_ms, None);
        assert_eq!(
            historical.history_decision_label(),
            "Local decision time not recorded"
        );
        assert_eq!(historical.slot_ms, run.slot_ms);
        assert_eq!(historical.finished_ms, run.finished_ms);
        assert!(
            serde_json::to_value(historical)
                .unwrap()
                .get("decision_at_ms")
                .is_none()
        );

        let mut malformed = state.schedules[0].clone();
        malformed.history[0].decision_at_ms = Some(MINUTE - 1);
        assert!(malformed.validate().is_err());
        malformed = state.schedules[0].clone();
        malformed.history[0].manual = true;
        assert!(malformed.validate().is_err());
        malformed = state.schedules[0].clone();
        malformed.history[0].outcome = Outcome::Missed;
        assert!(malformed.validate().is_err());
    }

    #[test]
    fn recorded_next_slot_label_observes_exact_persisted_utc_and_state() {
        let (mut recurring, id, _) = state(Some(10));
        let row = &recurring.schedules[0];
        let original = row.clone();
        let prefix = "Recorded next slot: 1970-01-01 00:01:00.000 UTC";
        assert_eq!(
            row.recorded_next_slot_label(0),
            format!("{prefix} • Future (in 1 min)")
        );
        assert_eq!(
            row.recorded_next_slot_label(MINUTE - 1),
            format!("{prefix} • Future (in 1 min)")
        );
        assert_eq!(
            row.recorded_next_slot_label(MINUTE),
            format!("{prefix} • Due now")
        );
        assert_eq!(
            row.recorded_next_slot_label(MINUTE + 1),
            format!("{prefix} • Overdue")
        );
        assert_eq!(
            row.recorded_next_slot_label(u64::MAX),
            format!("{prefix} • Overdue")
        );
        assert_eq!(row, &original);
        // Display does not silently move an elapsed slot or imply a claim.
        assert_eq!(recurring.schedules[0].next_at_ms, Some(MINUTE));
        recurring.pause_schedule(id).unwrap();
        assert_eq!(
            recurring.schedules[0].recorded_next_slot_label(MINUTE),
            "Paused • No upcoming run"
        );
        let (mut once, id, _) = state(None);
        let before = once.schedules[0].clone();
        once.pause_schedule(id).unwrap();
        assert_eq!(
            once.schedules[0].recorded_next_slot_label(MINUTE),
            "Paused • No upcoming run"
        );
        once.schedules[0] = before;
        assert!(
            once.claim_schedule(id, MINUTE, true, false)
                .unwrap()
                .is_none()
        );
        assert_eq!(
            once.schedules[0].recorded_next_slot_label(MINUTE),
            "One-time slot consumed • No upcoming run"
        );
    }
    #[test]
    fn once_is_consumed_and_history_finalization_is_exact() {
        let (mut s, id, _) = state(None);
        let d = s.claim_schedule(id, MINUTE, false, true).unwrap().unwrap();
        assert!(s.schedules[0].resume(MINUTE).is_err());
        assert!(
            s.schedules[0]
                .finish(Id::new_v4(), Outcome::Accepted, MINUTE)
                .is_err()
        );
        s.schedules[0]
            .finish(d.run, Outcome::Accepted, MINUTE + 1)
            .unwrap();
        assert!(
            s.schedules[0]
                .finish(d.run, Outcome::Failed, MINUTE + 2)
                .is_err()
        );
        assert_eq!(s.schedules[0].next_at_ms, None);
    }
    #[test]
    fn manual_run_preserves_distant_slot_but_consumes_imminent_slot() {
        let (mut s, id, _) = state(Some(5));
        s.schedules[0].next_at_ms = Some(10 * MINUTE);
        let first = s.claim_manual_schedule(id, MINUTE, false, true).unwrap();
        assert!(s.schedules[0].history[0].manual);
        assert_eq!(s.schedules[0].history[0].decision_at_ms, Some(MINUTE));
        assert_eq!(s.schedules[0].next_at_ms, Some(10 * MINUTE));
        assert!(
            s.claim_manual_schedule(id, 2 * MINUTE, false, true)
                .is_err()
        );
        s.finish_schedule(
            id,
            first.run,
            Ok(SendOutcome::Reply("one".into())),
            MINUTE + 1,
        )
        .unwrap();
        assert!(s.claim_manual_schedule(id, 9 * MINUTE, true, true).is_err());
        let second = s
            .claim_manual_schedule(id, 9 * MINUTE, false, true)
            .unwrap();
        assert_eq!(s.schedules[0].next_at_ms, Some(15 * MINUTE));
        s.finish_schedule(
            id,
            second.run,
            Ok(SendOutcome::Reply("two".into())),
            9 * MINUTE + 1,
        )
        .unwrap();
        assert!(s.claim_schedule(id, 10 * MINUTE, false, true).is_err());
        let (mut once, oid, _) = state(None);
        once.claim_manual_schedule(oid, 10, false, true).unwrap();
        assert!(once.schedules[0].next_at_ms.is_none());
    }
}

#[cfg(test)]
mod direct_run_provenance_tests {
    use super::*;

    fn fixture() -> (Snapshot, Account, Id) {
        let mut account = Account::new(
            "Scheduled fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.remote_profile = Some("schedule-profile".into());
        account.remote_room = Some("schedule-room".into());
        let mut snapshot = Snapshot::default();
        snapshot.add_account(account.clone()).unwrap();
        let sid = snapshot
            .add_schedule(
                Schedule::new(
                    account.clone(),
                    "Job fixture",
                    "Canonical prompt",
                    0,
                    1,
                    Some(2),
                )
                .unwrap(),
            )
            .unwrap();
        (snapshot, account, sid)
    }
    fn claim_accepted(state: &mut Snapshot, sid: Id, now: u64, remote: &str) -> Id {
        let dispatch = state
            .claim_schedule(sid, now, false, true)
            .unwrap()
            .unwrap();
        assert_eq!(dispatch.run, dispatch.message.id);
        state
            .finish_schedule(
                sid,
                dispatch.run,
                Ok(SendOutcome::Accepted {
                    remote_id: Some(remote.into()),
                }),
                now + 1,
            )
            .unwrap();
        dispatch.run
    }
    #[test]
    fn direct_run_provenance_exact_claim_outcomes_and_trigger_types() {
        let (mut state, account, sid) = fixture();
        let timed = state
            .claim_schedule(sid, MINUTE, false, true)
            .unwrap()
            .unwrap();
        assert_eq!(timed.message.id, timed.run);
        assert_eq!(
            direct_run_provenance(&state, account.id),
            BTreeMap::from([(timed.run, DirectRunProvenance::Scheduled)])
        );
        state
            .finish_schedule(
                sid,
                timed.run,
                Ok(SendOutcome::Accepted {
                    remote_id: Some("scheduled-receipt".into()),
                }),
                MINUTE + 1,
            )
            .unwrap();
        let manual = state
            .claim_manual_schedule(sid, 2 * MINUTE, false, true)
            .unwrap();
        assert_eq!(
            direct_run_provenance(&state, account.id).get(&manual.run),
            Some(&DirectRunProvenance::Manual)
        );
        state
            .finish_schedule(sid, manual.run, Err(Error::Transport), 2 * MINUTE + 1)
            .unwrap();
        let failed = state
            .claim_manual_schedule(sid, 3 * MINUTE, false, true)
            .unwrap();
        state
            .finish_schedule(
                sid,
                failed.run,
                Err(Error::Invalid("fixture")),
                3 * MINUTE + 1,
            )
            .unwrap();
        assert_eq!(
            state.messages(account.id).last().unwrap().delivery,
            Delivery::Failed
        );
        assert_eq!(
            direct_run_provenance(&state, account.id),
            BTreeMap::from([
                (timed.run, DirectRunProvenance::Scheduled),
                (manual.run, DirectRunProvenance::Manual),
                (failed.run, DirectRunProvenance::Manual)
            ])
        );
        // Exact same text/time is insufficient; historical prompt edits are
        // unrelated to the source attribution of the existing claims.
        let unrelated = state
            .append(
                account.id,
                Message::new(
                    Role::User,
                    "Canonical prompt".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        assert!(!direct_run_provenance(&state, account.id).contains_key(&unrelated));
        state
            .edit_schedule(sid, "Renamed job", "New prompt")
            .unwrap();
        assert_eq!(direct_run_provenance(&state, account.id).len(), 3);
        // Existing claim outcome/delivery are distinct from remote completion.
        assert!(
            state
                .messages(account.id)
                .iter()
                .any(|m| m.id == manual.run && m.delivery == Delivery::Unknown)
        );
        assert!(
            state
                .messages(account.id)
                .iter()
                .any(|m| m.id == timed.run && m.delivery == Delivery::Accepted)
        );
        state.validate().unwrap();
    }
    #[test]
    fn direct_run_provenance_skips_non_claim_runs_and_exact_malformed_ledger() {
        for (now, busy, credential, outcome) in [
            (3 * MINUTE, false, true, Outcome::Missed),
            (MINUTE, true, true, Outcome::Busy),
            (MINUTE, false, false, Outcome::MissingCredential),
        ] {
            let (mut state, account, sid) = fixture();
            assert!(
                state
                    .claim_schedule(sid, now, busy, credential)
                    .unwrap()
                    .is_none()
            );
            let run = state.schedules[0].history[0].clone();
            assert_eq!(run.outcome, outcome);
            let mut fabricated = Message::new(
                Role::User,
                "Canonical prompt".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap();
            fabricated.id = run.id;
            state.append(account.id, fabricated).unwrap();
            assert!(direct_run_provenance(&state, account.id).is_empty());
        }
        let (mut state, account, sid) = fixture();
        let mid = claim_accepted(&mut state, sid, MINUTE, "receipt");
        let pristine = state.clone();
        for mutation in 0..13 {
            let mut s = pristine.clone();
            match mutation {
                0 => s.schedules[0].history[0].decision_at_ms = None,
                1 => s.schedules[0].history[0].decision_at_ms = Some(0),
                2 => s.schedules[0].history[0].finished_ms = None,
                3 => s.schedules[0].history[0].outcome = Outcome::Failed,
                4 => s.schedules[0].history.clear(),
                5 => s.schedules.clear(),
                6 => {
                    s.conversations.get_mut(&account.id).unwrap().messages[0].role = Role::Assistant
                }
                7 => {
                    s.conversations.get_mut(&account.id).unwrap().messages[0].member =
                        Some(account.id)
                }
                8 => {
                    s.conversations.get_mut(&account.id).unwrap().messages[0].delivery =
                        Delivery::Unknown
                }
                9 => s
                    .conversations
                    .get_mut(&account.id)
                    .unwrap()
                    .messages
                    .push(pristine.messages(account.id)[0].clone()),
                10 => s.schedules.push(pristine.schedules[0].clone()),
                11 => s.conversations.get_mut(&account.id).unwrap().account = Id::new_v4(),
                12 => {
                    s.schedules[0].history[0].manual = true;
                    s.schedules[0].history[0].decision_at_ms = Some(MINUTE + 1);
                }
                _ => unreachable!(),
            }
            assert!(
                !direct_run_provenance(&s, account.id).contains_key(&mid),
                "mutation {mutation}"
            );
        }
        // A duplicate run UUID in another target (even a different otherwise
        // valid job identity) defeats attribution in the original selected DM.
        let mut other = account.clone();
        other.id = Id::new_v4();
        other.remote_profile = Some("other-profile".into());
        other.remote_room = Some("other-room".into());
        state.add_account(other.clone()).unwrap();
        // Local message UUIDs are scoped to the selected conversation.
        // The same local ID in another owner cannot acquire this badge.
        state
            .append(other.id, pristine.messages(account.id)[0].clone())
            .unwrap();
        assert_eq!(
            direct_run_provenance(&state, account.id).get(&mid),
            Some(&DirectRunProvenance::Scheduled)
        );
        assert!(direct_run_provenance(&state, other.id).is_empty());
        let mut foreign = pristine.schedules[0].clone();
        foreign.id = Id::new_v4();
        foreign.target = other;
        state.schedules.push(foreign);
        assert!(direct_run_provenance(&state, account.id).is_empty());
        assert_eq!(state.messages(account.id), pristine.messages(account.id));
    }
    #[test]
    fn direct_run_provenance_current_direct_owner_exact_route_and_tombstone() {
        let (mut state, account, sid) = fixture();
        let mid = claim_accepted(&mut state, sid, MINUTE, "receipt");
        let pristine = state.clone();
        assert_eq!(
            direct_run_provenance(&state, account.id).get(&mid),
            Some(&DirectRunProvenance::Scheduled)
        );
        state.account_lifecycle = serde_json::from_value(
            serde_json::json!([{"account":account.id,"revision":Id::new_v4(),"state":"archived"}]),
        )
        .unwrap();
        assert!(direct_run_provenance(&state, account.id).is_empty());
        // Historical ledger has no lifecycle generation; current exact
        // restored Direct route is eligible for read-only provenance again.
        state.account_lifecycle = serde_json::from_value(
            serde_json::json!([{"account":account.id,"revision":Id::new_v4(),"state":"active"}]),
        )
        .unwrap();
        assert_eq!(
            direct_run_provenance(&state, account.id).get(&mid),
            Some(&DirectRunProvenance::Scheduled)
        );
        state = pristine.clone();
        state.account_mut(account.id).unwrap().remote_room = Some("changed-room".into());
        assert!(direct_run_provenance(&state, account.id).is_empty());
        state = pristine.clone();
        let mut alias = account.clone();
        alias.id = Id::new_v4();
        state.add_account(alias).unwrap();
        assert!(direct_run_provenance(&state, account.id).is_empty());
        state = pristine.clone();
        state
            .create_owned_room("Group fixture", vec![account.id], crate::RoomMode::Manual)
            .unwrap();
        assert!(direct_run_provenance(&state, account.id).is_empty());
        state = pristine.clone();
        let tombstone=crate::dot_tombstone::RemoteTombstone::from_wire(&account,&serde_json::json!({"id":"receipt","room_id":"schedule-room","deleted_at":"2026-01-02T00:00:00Z"})).unwrap().unwrap();
        state.dot_tombstones.insert(&account, tombstone).unwrap();
        assert!(direct_run_provenance(&state, account.id).is_empty());
    }
}
