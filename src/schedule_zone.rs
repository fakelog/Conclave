//! Explicit IANA calendar presets. Source parity: BotArk scheduleTime.ts
//! nextPresetMs / resolveLocalSlot: first real occurrence in folds and the
//! exact transition instant at the end of gaps. We intentionally use the
//! pinned bundled TZif database, not system offsets, TZ/TZDIR or network.
use crate::{
    Error, Result,
    schedule::{CalendarRule, Weekday},
};
use jiff::{
    Timestamp,
    civil::{Date, DateTime, Weekday as CivilWeekday},
    tz::{AmbiguousOffset, TimeZone},
};
use serde::{Deserialize, Serialize};

const MAX_ZONE_NAME: usize = 64;
const MAX_SEARCH_DAYS: usize = 14;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Preset {
    Daily,
    Weekdays,
    Weekly { weekday: Weekday },
}

/// The exact civil recurrence and its bundled IANA data version. Fields are
/// private; old version rows remain readable but cannot authorize a send.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ZonedCalendarRule {
    preset: Preset,
    hour: u8,
    minute: u8,
    zone: String,
    tzdb_version: String,
}

pub(crate) fn valid_zone_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_ZONE_NAME
        && !name.contains("..")
        && !name.starts_with('/')
        && !name.ends_with('/')
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'+' | b'.' | b'/' | b'-'))
}
pub(crate) fn current_version() -> Result<&'static str> {
    jiff_tzdb::VERSION.ok_or(Error::Unsupported)
}
pub(crate) fn civil_timestamp(
    date: Date,
    hour: u8,
    minute: u8,
    zone: &TimeZone,
) -> Result<Timestamp> {
    let datetime = DateTime::new(
        date.year(),
        date.month(),
        date.day(),
        hour as i8,
        minute as i8,
        0,
        0,
    )
    .map_err(|_| Error::Limit)?;
    let ambiguous = zone.to_ambiguous_timestamp(datetime);
    match ambiguous.offset() {
        AmbiguousOffset::Unambiguous { .. } => ambiguous.unambiguous().map_err(|_| Error::Limit),
        AmbiguousOffset::Fold { .. } => ambiguous.earlier().map_err(|_| Error::Limit),
        AmbiguousOffset::Gap { before, after } => {
            // Jiff earlier/later bracket the nonexistent civil time.
            // Generic compatible()/later() shifts by the gap duration, which
            // is NOT BotArk's exact gap-end transition policy.
            let lo = ambiguous.earlier().map_err(|_| Error::Limit)?;
            let hi = ambiguous.later().map_err(|_| Error::Limit)?;
            let transition = zone.following(lo).next().ok_or(Error::Protocol)?;
            if zone.to_offset(lo) != before
                || transition.timestamp() <= lo
                || transition.timestamp() > hi
                || transition.offset() != after
                || zone.to_offset(hi) != after
            {
                return Err(Error::Protocol);
            }
            Ok(transition.timestamp())
        }
    }
}
impl ZonedCalendarRule {
    /// Example: weekdays@09:30[Europe/Berlin]. UTC's prior Z grammar is
    /// separate. Never accept a bare local time or infer a user's timezone.
    pub fn parse(raw: &str) -> Result<Self> {
        let invalid = || Error::Invalid("IANA calendar rule (weekdays@HH:MM[Area/Place])");
        // Longest supported clock prefix + brackets + bounded IANA name.
        // Reject oversized malformed input before allocating a clock string.
        if raw.len() > 96 {
            return Err(invalid());
        }
        let (clock, zone) = raw.rsplit_once('[').ok_or_else(invalid)?;
        let zone = zone.strip_suffix(']').ok_or_else(invalid)?;
        if !valid_zone_name(zone) {
            return Err(invalid());
        }
        let (canonical, _) = jiff_tzdb::get(zone).ok_or_else(invalid)?;
        let (preset, hour, minute) = match CalendarRule::parse_utc(&format!("{clock}Z"))? {
            CalendarRule::DailyUtc { hour, minute } => (Preset::Daily, hour, minute),
            CalendarRule::WeekdaysUtc { hour, minute } => (Preset::Weekdays, hour, minute),
            CalendarRule::WeeklyUtc {
                weekday,
                hour,
                minute,
            } => (Preset::Weekly { weekday }, hour, minute),
        };
        let rule = Self {
            preset,
            hour,
            minute,
            zone: canonical.into(),
            tzdb_version: current_version()?.into(),
        };
        rule.validate()?;
        Ok(rule)
    }
    pub fn timezone(&self) -> &str {
        &self.zone
    }
    pub fn tzdb_version(&self) -> &str {
        &self.tzdb_version
    }
    pub fn database_current(&self) -> bool {
        current_version().is_ok_and(|version| version == self.tzdb_version)
    }
    /// Structural checks independent of future tzdb version updates.
    pub(crate) fn validate(&self) -> Result<()> {
        if !valid_zone_name(&self.zone)
            || self.hour >= 24
            || self.minute >= 60
            || self.tzdb_version.is_empty()
            || self.tzdb_version.len() > 16
            || !self.tzdb_version.bytes().all(|c| c.is_ascii_alphanumeric())
        {
            return Err(Error::Invalid("IANA calendar rule"));
        }
        if self.database_current() {
            self.zone()?;
        }
        Ok(())
    }
    fn zone(&self) -> Result<TimeZone> {
        if !self.database_current() {
            return Err(Error::Conflict);
        }
        let (canonical, data) =
            jiff_tzdb::get(&self.zone).ok_or(Error::Invalid("IANA timezone"))?;
        if canonical != self.zone {
            return Err(Error::Conflict);
        }
        TimeZone::tzif(canonical, data).map_err(|_| Error::Invalid("IANA timezone data"))
    }
    fn matches_date(&self, date: Date) -> bool {
        let day = date.weekday();
        match self.preset {
            Preset::Daily => true,
            Preset::Weekdays => !matches!(day, CivilWeekday::Saturday | CivilWeekday::Sunday),
            Preset::Weekly { weekday } => match weekday {
                Weekday::Mon => day == CivilWeekday::Monday,
                Weekday::Tue => day == CivilWeekday::Tuesday,
                Weekday::Wed => day == CivilWeekday::Wednesday,
                Weekday::Thu => day == CivilWeekday::Thursday,
                Weekday::Fri => day == CivilWeekday::Friday,
                Weekday::Sat => day == CivilWeekday::Saturday,
                Weekday::Sun => day == CivilWeekday::Sunday,
            },
        }
    }
    fn next_with_zone(&self, now: u64, zone: &TimeZone) -> Result<u64> {
        let reference = Timestamp::from_millisecond(i64::try_from(now).map_err(|_| Error::Limit)?)
            .map_err(|_| Error::Limit)?;
        let mut date = zone.to_datetime(reference).date();
        for _ in 0..MAX_SEARCH_DAYS {
            if self.matches_date(date) {
                let candidate = civil_timestamp(date, self.hour, self.minute, zone)?;
                if candidate > reference {
                    return u64::try_from(candidate.as_millisecond()).map_err(|_| Error::Limit);
                }
            }
            date = date.tomorrow().map_err(|_| Error::Limit)?;
        }
        Err(Error::Limit)
    }
    /// Strictly later than the reference, first-fold / exact gap-end.
    pub fn next_after(&self, now: u64) -> Result<u64> {
        self.validate()?;
        self.next_with_zone(now, &self.zone()?)
    }
    /// Validate actual timed slots against the pinned rules. Do not replace
    /// gap-end instants with a guessed local wall-clock time. Parse TZif once.
    pub(crate) fn validate_slots(&self, slots: impl Iterator<Item = u64>) -> Result<()> {
        self.validate()?;
        if !self.database_current() {
            // Historical slots belong to the old bundled version. Retain
            // them as evidence; recovery/claim/resume forbid new scheduling.
            return Ok(());
        }
        let zone = self.zone()?;
        for slot in slots {
            let before = slot.checked_sub(1).ok_or(Error::Conflict)?;
            if self.next_with_zone(before, &zone)? != slot {
                return Err(Error::Conflict);
            }
        }
        Ok(())
    }
    pub fn label(&self) -> String {
        let preset = match self.preset {
            Preset::Daily => "Daily".into(),
            Preset::Weekdays => "Weekdays Mon–Fri".into(),
            Preset::Weekly { weekday } => format!(
                "Weekly {}",
                match weekday {
                    Weekday::Mon => "Mon",
                    Weekday::Tue => "Tue",
                    Weekday::Wed => "Wed",
                    Weekday::Thu => "Thu",
                    Weekday::Fri => "Fri",
                    Weekday::Sat => "Sat",
                    Weekday::Sun => "Sun",
                }
            ),
        };
        format!(
            "{preset} {:02}:{:02} {} (tzdb {})",
            self.hour, self.minute, self.zone, self.tzdb_version
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ms(s: &str) -> u64 {
        u64::try_from(s.parse::<Timestamp>().unwrap().as_millisecond()).unwrap()
    }
    #[test]
    fn real_iana_fold_first_and_exact_gap_end_not_compatible_shift() {
        let vectors = [
            (
                "daily@02:30[America/New_York]",
                "2024-03-10T06:59:59.999Z",
                "2024-03-10T07:00:00Z",
                "2024-03-11T06:30:00Z",
            ),
            (
                "daily@01:30[America/New_York]",
                "2024-11-03T05:29:59.999Z",
                "2024-11-03T05:30:00Z",
                "2024-11-04T06:30:00Z",
            ),
            (
                "daily@02:30[Europe/Berlin]",
                "2024-03-31T00:59:59.999Z",
                "2024-03-31T01:00:00Z",
                "2024-04-01T00:30:00Z",
            ),
            (
                "daily@02:30[Europe/Berlin]",
                "2024-10-27T00:29:59.999Z",
                "2024-10-27T00:30:00Z",
                "2024-10-28T01:30:00Z",
            ),
            (
                "daily@02:10[Australia/Lord_Howe]",
                "2024-10-05T15:29:59.999Z",
                "2024-10-05T15:30:00Z",
                "2024-10-06T15:10:00Z",
            ),
            (
                "daily@01:45[Australia/Lord_Howe]",
                "2024-04-06T14:44:59.999Z",
                "2024-04-06T14:45:00Z",
                "2024-04-07T15:15:00Z",
            ),
            (
                "weekdays@12:00[Pacific/Apia]",
                "2011-12-30T09:59:59.999Z",
                "2011-12-30T10:00:00Z",
                "2012-01-01T22:00:00Z",
            ),
        ];
        for (text, before, slot, next) in vectors {
            let rule = ZonedCalendarRule::parse(text).unwrap();
            assert_eq!(rule.next_after(ms(before)).unwrap(), ms(slot), "{text}");
            assert_eq!(rule.next_after(ms(slot)).unwrap(), ms(next), "{text}");
            assert!(
                rule.validate_slots(std::iter::once(ms(slot))).is_ok(),
                "{text}"
            );
        }
        let ny = ZonedCalendarRule::parse("daily@01:30[America/New_York]").unwrap();
        assert!(
            ny.validate_slots(std::iter::once(ms("2024-11-03T06:30:00Z")))
                .is_err()
        );
        let gap = ZonedCalendarRule::parse("daily@02:30[America/New_York]").unwrap();
        assert!(
            gap.validate_slots(std::iter::once(ms("2024-03-10T07:30:00Z")))
                .is_err()
        );
    }
    #[test]
    fn iana_weekdays_and_weekly_are_local_civil_days_not_utc() {
        let weekdays = ZonedCalendarRule::parse("weekdays@00:30[Pacific/Kiritimati]").unwrap();
        assert_eq!(
            weekdays.next_after(ms("2024-03-03T10:00:00Z")).unwrap(),
            ms("2024-03-03T10:30:00Z")
        ); // Sunday UTC, Monday civil
        let weekly = ZonedCalendarRule::parse("weekly@sun@01:30[America/New_York]").unwrap();
        assert_eq!(
            weekly.next_after(ms("2024-11-03T05:29:59.999Z")).unwrap(),
            ms("2024-11-03T05:30:00Z")
        );
        assert_eq!(
            weekly.next_after(ms("2024-11-03T05:30:00Z")).unwrap(),
            ms("2024-11-10T06:30:00Z")
        );
        let nepal = ZonedCalendarRule::parse("daily@09:30[Asia/Kathmandu]").unwrap();
        assert_eq!(
            nepal.next_after(ms("2024-01-01T00:00:00Z")).unwrap(),
            ms("2024-01-01T03:45:00Z")
        );
        let utc = ZonedCalendarRule::parse("weekdays@09:30[Etc/UTC]").unwrap();
        let original = CalendarRule::parse_utc("weekdays@09:30Z").unwrap();
        for now in [0, 86_400_000, 2 * 86_400_000, ms("2024-03-01T09:30:00Z")] {
            assert_eq!(
                utc.next_after(now).unwrap(),
                original.next_after(now).unwrap()
            );
        }
    }
    #[test]
    fn iana_parser_is_explicit_pinned_and_bounded() {
        let rule = ZonedCalendarRule::parse("daily@09:30[america/new_york]").unwrap();
        assert_eq!(rule.timezone(), "America/New_York");
        assert_eq!(rule.tzdb_version(), jiff_tzdb::VERSION.unwrap());
        assert!(rule.label().contains("America/New_York"));
        assert!(rule.next_after(u64::MAX).is_err());
        for text in [
            "daily@09:30",
            "daily@09:30Z[Europe/Berlin]",
            "daily@9:30[Europe/Berlin]",
            "daily@24:00[Europe/Berlin]",
            "daily@09:60[Europe/Berlin]",
            "daily@09:30[+05:00]",
            "daily@09:30[Local]",
            "daily@09:30[/etc/localtime]",
            "daily@09:30[../Europe/Berlin]",
            "daily@09:30[Europe/Unknown]",
            "daily@09:30[Europe/Berlin] ",
            "cron@0 9 * * *[UTC]",
            "weekly@foo@09:30[Europe/Berlin]",
            "daily@09:30[Europe/Berlin][UTC]",
        ] {
            assert!(ZonedCalendarRule::parse(text).is_err(), "{text}");
        }
        let mut stale = rule.clone();
        stale.tzdb_version = "2000a".into();
        assert!(!stale.database_current());
        assert!(stale.validate().is_ok());
        assert!(stale.next_after(0).is_err());
    }
}
