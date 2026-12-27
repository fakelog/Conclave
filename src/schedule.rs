//! Persistent, locally clocked prompt schedules, adapted from the claim-before-
//! dispatch design in BotArk schedules (MIT). No unattended provider login.
use crate::{
    Account, Credentials, Delivery, Error, Id, Message, Provider, Result, Role, SendOutcome,
    Snapshot, Store,
    active_route::{RouteUse, WorkerRoutePin},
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
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    pub id: Id,
    pub slot_ms: u64,
    pub finished_ms: Option<u64>,
    pub outcome: Outcome,
    #[serde(default, skip_serializing_if = "is_false")]
    pub manual: bool,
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
    WeeklyUtc {
        weekday: Weekday,
        hour: u8,
        minute: u8,
    },
}
impl CalendarRule {
    /// Explicit format for CLI/GUI: daily@HH:MMZ or weekly@mon@HH:MMZ.
    /// UTC is mandatory to prevent ambiguous wall-clock scheduling.
    pub fn parse_utc(raw: &str) -> Result<Self> {
        let invalid = || Error::Invalid("calendar rule (daily@HH:MMZ or weekly@mon@HH:MMZ)");
        let (weekday, clock) = if let Some(clock) = raw.strip_prefix("daily@") {
            (None, clock)
        } else if let Some(value) = raw.strip_prefix("weekly@") {
            let (day, clock) = value.split_once('@').ok_or_else(invalid)?;
            let day = match day {
                "mon" => Weekday::Mon,
                "tue" => Weekday::Tue,
                "wed" => Weekday::Wed,
                "thu" => Weekday::Thu,
                "fri" => Weekday::Fri,
                "sat" => Weekday::Sat,
                "sun" => Weekday::Sun,
                _ => return Err(invalid()),
            };
            (Some(day), clock)
        } else {
            return Err(invalid());
        };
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
        let rule = match weekday {
            Some(weekday) => Self::WeeklyUtc {
                weekday,
                hour,
                minute,
            },
            None => Self::DailyUtc { hour, minute },
        };
        rule.validate()?;
        Ok(rule)
    }
    fn validate(self) -> Result<()> {
        let (hour, minute) = match self {
            Self::DailyUtc { hour, minute } | Self::WeeklyUtc { hour, minute, .. } => {
                (hour, minute)
            }
        };
        if hour >= 24 || minute >= 60 {
            return Err(Error::Invalid("UTC schedule time"));
        }
        Ok(())
    }
    /// Period and offset since the Unix epoch (a Thursday), in milliseconds.
    fn alignment(self) -> (u64, u64) {
        match self {
            Self::DailyUtc { hour, minute } => {
                (DAY, (u64::from(hour) * 60 + u64::from(minute)) * MINUTE)
            }
            Self::WeeklyUtc {
                weekday,
                hour,
                minute,
            } => (
                WEEK,
                (weekday.index() + 7 - 3) % 7 * DAY
                    + (u64::from(hour) * 60 + u64::from(minute)) * MINUTE,
            ),
        }
    }
    fn aligned(self, slot: u64) -> bool {
        let (period, offset) = self.alignment();
        slot % period == offset
    }
    /// Never returns the current instant, even at an exact boundary.
    pub fn next_after(self, now: u64) -> Result<u64> {
        self.validate()?;
        let (period, offset) = self.alignment();
        let rem = now % period;
        let delta = if offset > rem {
            offset - rem
        } else {
            period - (rem - offset)
        };
        now.checked_add(delta).ok_or(Error::Limit)
    }
    pub fn label(self) -> String {
        match self {
            Self::DailyUtc { hour, minute } => format!("Daily {hour:02}:{minute:02} UTC"),
            Self::WeeklyUtc {
                weekday,
                hour,
                minute,
            } => format!("Weekly {} {hour:02}:{minute:02} UTC", weekday.label()),
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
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
            next_at_ms: Some(calendar.next_after(now)?),
            history: vec![],
        };
        schedule.validate()?;
        Ok(schedule)
    }
    pub fn is_recurring(&self) -> bool {
        self.repeat_minutes.is_some() || self.calendar.is_some()
    }
    pub fn recurrence_label(&self) -> String {
        if let Some(rule) = self.calendar {
            rule.label()
        } else if let Some(n) = self.repeat_minutes {
            format!("Every {n} min")
        } else {
            "Once".into()
        }
    }
    fn period_ms(&self) -> Option<u64> {
        self.calendar
            .map(|rule| rule.alignment().0)
            .or_else(|| self.repeat_minutes.map(|n| u64::from(n) * MINUTE))
    }
    pub fn validate(&self) -> Result<()> {
        self.target.validate()?;
        if let Some(calendar) = self.calendar {
            calendar.validate()?;
            if self.repeat_minutes.is_some()
                || self.next_at_ms.is_some_and(|slot| !calendar.aligned(slot))
                || self
                    .history
                    .iter()
                    .any(|run| !run.manual && !calendar.aligned(run.slot_ms))
            {
                return Err(Error::Conflict);
            }
        }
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
        for run in &self.history {
            if !ids.insert(run.id)
                || previous.is_some_and(|s| s >= run.slot_ms)
                || (run.outcome == Outcome::Claimed) != run.finished_ms.is_none()
                || run.finished_ms.is_some_and(|t| t < run.slot_ms)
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
        Ok(())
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
        if self.next_at_ms.is_some() || self.pending() {
            return Err(Error::Conflict);
        }
        let floor = self.history.last().map_or(now, |r| now.max(r.slot_ms));
        self.next_at_ms = Some(if let Some(rule) = self.calendar {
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
        let outcome = if now - slot > GRACE {
            Outcome::Missed
        } else if self.pending() {
            Outcome::Busy
        } else {
            decision
        };
        self.next_at_ms = if let Some(period) = self.period_ms() {
            let steps = (now - slot) / period + 1;
            steps.checked_mul(period).and_then(|n| slot.checked_add(n))
        } else {
            None
        };
        let run = Run {
            id: Uuid::new_v4(),
            slot_ms: slot,
            finished_ms: if outcome == Outcome::Claimed {
                None
            } else {
                Some(now)
            },
            outcome,
            manual: false,
        };
        if self.history.len() == HISTORY_LIMIT {
            let i = self
                .history
                .iter()
                .position(|r| r.outcome != Outcome::Claimed)
                .ok_or(Error::Conflict)?;
            self.history.remove(i);
        }
        self.history.push(run.clone());
        Ok(run)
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
#[derive(Clone, Copy, PartialEq, Eq)]
enum ScheduleMode {
    Delay { minutes: u32, repeat: Option<u32> },
    Calendar(CalendarRule),
}
impl ScheduleMode {
    fn parse(form: &ScheduleForm<'_>) -> Result<Self> {
        let repeat = form.repeat.trim();
        if repeat.contains('@') {
            Ok(Self::Calendar(CalendarRule::parse_utc(repeat)?))
        } else {
            let minutes = form
                .delay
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
}
/// Session-only preview of the exact local automation. Captures current
/// account ownership and opaque credential generation, never the secret.
/// The absolute next slot is fixed now and is never silently moved on
/// confirmation. A fresh review is required if it expires or inputs change.
pub struct ScheduleCreateReview {
    candidate: Schedule,
    mode: ScheduleMode,
    credential_generation: Option<Id>,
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
        let mode = ScheduleMode::parse(form)?;
        let candidate = match mode {
            ScheduleMode::Delay { minutes, repeat } => {
                Schedule::new(account, form.name, form.prompt, now, minutes, repeat)?
            }
            ScheduleMode::Calendar(rule) => {
                Schedule::new_calendar(account, form.name, form.prompt, now, rule)?
            }
        };
        if state.schedules.len() >= MAX_SCHEDULES {
            return Err(Error::Limit);
        }
        Ok(Self {
            candidate,
            mode,
            credential_generation: credentials.generation(form.target),
        })
    }
    pub fn candidate(&self) -> &Schedule {
        &self.candidate
    }
    pub fn credential_available(&self) -> bool {
        self.credential_generation.is_some()
    }
    pub fn first_slot_label(&self) -> String {
        // The candidate is created with a future slot and its fields cannot
        // be changed through the review API. Retain the exact millisecond.
        let ms = self
            .candidate
            .next_at_ms
            .expect("review has an initial slot");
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
    /// The UI calls this after route/ownership/credential mutations and
    /// permanently drops a stale review, even if the route later returns.
    pub fn scope_current(&self, state: &Snapshot, credentials: &Credentials) -> bool {
        let target = &self.candidate.target;
        state.active_account_for(target, RouteUse::Direct).is_ok()
            && credentials.generation(target.id) == self.credential_generation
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
            && ScheduleMode::parse(form).is_ok_and(|mode| mode == self.mode)
            && self.candidate.next_at_ms.is_some_and(|slot| slot > now)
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
        if !explicit_confirm || !review.current(state, credentials, form, now) {
            return Err(Error::Conflict);
        }
        let mut candidate = state.clone();
        let id = candidate.add_schedule(review.candidate)?;
        self.save(&candidate)?;
        *state = candidate;
        Ok(id)
    }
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
            if leases.contains_key(&id) {
                return Err(Error::Conflict);
            }
            state.active_account_for(&dispatch.account, RouteUse::Direct)?;
            let pin = WorkerRoutePin::capture(state, credentials, id, RouteUse::Direct)?;
            let secret = pin.credential(state, credentials)?;
            let local_hermes = dispatch.account.provider == Provider::Hermes
                && dispatch.account.base_url.starts_with("http://127.0.0.1:");
            if secret.is_none() && !local_hermes {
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
        let ScheduleCompletion {
            dispatch,
            pin,
            result,
        } = completion;
        let id = dispatch.account.id;
        let owns = pin.owns_lease(leases.get(&id));
        let current = pin.account() == &dispatch.account
            && pin
                .require_current_callback(state, credentials, leases.get(&id))
                .is_ok();
        let outcome =
            self.finish_exact_schedule_dispatch(state, &dispatch, result, now, current)?;
        if owns {
            leases.remove(&id);
        }
        Ok(outcome)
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
        self.save(&next)?;
        *state = next;
        Ok(outcome)
    }
}
impl Snapshot {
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
        let route_current = self.active_account_for(&expected, RouteUse::Direct).is_ok();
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
                    let ambiguous = matches!(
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
        if busy
            || self.native_journal.active_account(original.target.id)
            || original.pending()
            || original.history.last().is_some_and(|r| r.slot_ms >= now)
        {
            return Err(Error::Conflict);
        }
        if !credential {
            return Err(Error::MissingCredential);
        }
        let next_after = original.period_ms().and_then(|period| {
            let horizon = now.saturating_add(GRACE);
            if next > horizon {
                Some(next)
            } else {
                let count = (horizon - next) / period + 1;
                count.checked_mul(period).and_then(|v| next.checked_add(v))
            }
        });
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
        if self.schedules.len() >= MAX_SCHEDULES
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
    /// Explicit pause can stop future slots even during a pending claim.
    /// It cannot cancel or alter a dispatch that is already in flight.
    pub fn pause_schedule(&mut self, id: Id) -> Result<()> {
        self.schedules
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or(Error::NotFound)?
            .pause();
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
        if original.is_recurring() || original.next_at_ms.is_some() || !original.history.is_empty()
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
        // Legacy forbidden ownership remains a silent safe pause, not a
        // consumed slot or a new dispatch. A still-active but changed exact
        // pin retains the existing TargetChanged history behavior.
        if self.active_account(target.id, RouteUse::Direct).is_err() {
            self.schedules[i].pause();
            return Ok(None);
        }
        let decision = if self.active_account_for(&target, RouteUse::Direct).is_err() {
            Outcome::TargetChanged
        } else if busy || self.native_journal.active_account(target.id) {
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
