//! Bounded five-field POSIX cron profile from BotArk scheduleTime.ts.
//! Explicit bundled IANA zone, pinned TZDB, only canonical future slots.
//! No seconds/year/macros/Quartz operators, ambient TZ or catch-up.
use crate::{
    Error, Result,
    schedule_zone::{civil_timestamp, current_version, valid_zone_name},
};
use jiff::{Timestamp, civil::Date, tz::TimeZone};
use serde::{Deserialize, Serialize};

const MAX_RAW: usize = 192;
const MAX_EXPRESSION: usize = 100;
const MAX_SEARCH_DAYS: usize = 366 * 10;
const MONTHS: [(&str, u8); 12] = [
    ("jan", 1),
    ("feb", 2),
    ("mar", 3),
    ("apr", 4),
    ("may", 5),
    ("jun", 6),
    ("jul", 7),
    ("aug", 8),
    ("sep", 9),
    ("oct", 10),
    ("nov", 11),
    ("dec", 12),
];
const WEEKDAYS: [(&str, u8); 7] = [
    ("sun", 0),
    ("mon", 1),
    ("tue", 2),
    ("wed", 3),
    ("thu", 4),
    ("fri", 5),
    ("sat", 6),
];
fn invalid() -> Error {
    Error::Invalid("bounded five-field cron expression")
}

#[derive(Clone, Copy)]
struct Field {
    mask: u64,
    wildcard: bool,
}
impl Field {
    fn contains(self, value: u8) -> bool {
        self.mask & (1u64 << value) != 0
    }
    fn parse(
        raw: &str,
        min: u8,
        max: u8,
        names: &[(&str, u8)],
        sunday_alias: bool,
    ) -> Result<Self> {
        fn token(raw: &str, min: u8, max: u8, names: &[(&str, u8)]) -> Result<u8> {
            if let Some((_, v)) = names
                .iter()
                .find(|(name, _)| raw.eq_ignore_ascii_case(name))
            {
                return Ok(*v);
            }
            if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
                return Err(invalid());
            }
            let value = raw.parse::<u8>().map_err(|_| invalid())?;
            if !(min..=max).contains(&value) {
                return Err(invalid());
            }
            Ok(value)
        }
        let mut mask = 0u64;
        for part in raw.split(',') {
            let mut slash = part.split('/');
            let range = slash.next().ok_or_else(invalid)?;
            let step_part = slash.next();
            if slash.next().is_some() || range.is_empty() {
                return Err(invalid());
            }
            let step = if let Some(text) = step_part {
                if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(invalid());
                }
                let n = text.parse::<u8>().map_err(|_| invalid())?;
                if !(1..=max - min + 1).contains(&n) {
                    return Err(invalid());
                }
                n
            } else {
                1
            };
            let (start, end) = if range == "*" {
                (min, max)
            } else if let Some((a, b)) = range.split_once('-') {
                (token(a, min, max, names)?, token(b, min, max, names)?)
            } else {
                let start = token(range, min, max, names)?;
                (start, if step_part.is_some() { max } else { start })
            };
            if end < start {
                return Err(invalid());
            }
            for v in (start..=end).step_by(step as usize) {
                let canonical = if sunday_alias && v == 7 { 0 } else { v };
                mask |= 1u64 << canonical;
            }
        }
        if mask == 0 {
            return Err(invalid());
        }
        Ok(Self {
            mask,
            wildcard: raw == "*",
        })
    }
}
struct ParsedCron {
    dom: Field,
    month: Field,
    dow: Field,
    minutes: Vec<u16>,
}
impl ParsedCron {
    fn parse(expression: &str) -> Result<Self> {
        if expression.is_empty() || expression.len() > MAX_EXPRESSION || !expression.is_ascii() {
            return Err(invalid());
        }
        let fields: Vec<_> = expression.split(' ').collect();
        let [minute, hour, dom, month, dow] = fields.as_slice() else {
            return Err(invalid());
        };
        let minute = Field::parse(minute, 0, 59, &[], false)?;
        let hour = Field::parse(hour, 0, 23, &[], false)?;
        let dom = Field::parse(dom, 1, 31, &[], false)?;
        let month = Field::parse(month, 1, 12, &MONTHS, false)?;
        let dow = Field::parse(dow, 0, 7, &WEEKDAYS, true)?;
        let mut minutes = Vec::new();
        for h in 0..24u8 {
            if hour.contains(h) {
                for m in 0..60u8 {
                    if minute.contains(m) {
                        minutes.push(u16::from(h) * 60 + u16::from(m));
                    }
                }
            }
        }
        let parsed = Self {
            dom,
            month,
            dow,
            minutes,
        };
        // Match upstream validation against a fixed 2024 reference, not
        // today's date or host zone. Impossible calendar dates are rejected.
        let mut date = Date::new(2024, 1, 1).map_err(|_| Error::Local)?;
        for _ in 0..=MAX_SEARCH_DAYS {
            if parsed.matches_date(date) {
                return Ok(parsed);
            }
            date = date.tomorrow().map_err(|_| Error::Limit)?;
        }
        Err(Error::Invalid("cron never matches a calendar date"))
    }
    fn matches_date(&self, date: Date) -> bool {
        if !self.month.contains(date.month() as u8) {
            return false;
        }
        let dom = self.dom.contains(date.day() as u8);
        let dow = self
            .dow
            .contains(date.weekday().to_sunday_zero_offset() as u8);
        if !self.dom.wildcard && !self.dow.wildcard {
            dom || dow
        } else {
            dom && dow
        }
    }
    fn next_with_zone(&self, now: u64, zone: &TimeZone) -> Result<u64> {
        let reference = Timestamp::from_millisecond(i64::try_from(now).map_err(|_| Error::Limit)?)
            .map_err(|_| Error::Limit)?;
        let start = zone.to_datetime(reference);
        let mut date = start.date();
        let mut first_minute = u16::from(start.hour() as u8) * 60 + u16::from(start.minute() as u8);
        for _ in 0..=MAX_SEARCH_DAYS {
            if self.matches_date(date) {
                // Sorted civil wall minutes. As upstream, first-day minutes
                // strictly earlier than local reference minute cannot supply
                // a future canonical occurrence. Resolve folds/gaps with
                // the same pinned policy as existing IANA presets.
                for &minute in &self.minutes {
                    if minute < first_minute {
                        continue;
                    }
                    let candidate =
                        civil_timestamp(date, (minute / 60) as u8, (minute % 60) as u8, zone)?;
                    if candidate > reference {
                        return u64::try_from(candidate.as_millisecond()).map_err(|_| Error::Limit);
                    }
                }
            }
            date = date.tomorrow().map_err(|_| Error::Limit)?;
            first_minute = 0;
        }
        Err(Error::Limit)
    }
}

/// Persist the reviewed normalized expression and exact bundled data version.
/// Private fields and strict deserialization avoid trusting precomputed masks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CronRule {
    expression: String,
    zone: String,
    tzdb_version: String,
}
impl CronRule {
    /// Example: cron@*/15 9-17 * * MON-FRI[Europe/Berlin], explicit [UTC].
    pub fn parse(raw: &str) -> Result<Self> {
        if raw.len() > MAX_RAW || !raw.is_ascii() {
            return Err(invalid());
        }
        let raw = raw.strip_prefix("cron@").ok_or_else(invalid)?;
        let (expression, zone) = raw.rsplit_once('[').ok_or_else(invalid)?;
        let zone = zone.strip_suffix(']').ok_or_else(invalid)?;
        if !valid_zone_name(zone) {
            return Err(Error::Invalid("cron IANA zone"));
        }
        let (canonical, _) = jiff_tzdb::get(zone).ok_or(Error::Invalid("cron IANA zone"))?;
        let expression = expression
            .split_ascii_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let rule = Self {
            expression,
            zone: canonical.into(),
            tzdb_version: current_version()?.into(),
        };
        rule.parsed()?;
        rule.zone()?;
        Ok(rule)
    }
    pub fn expression(&self) -> &str {
        &self.expression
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
    fn parsed(&self) -> Result<ParsedCron> {
        if !valid_zone_name(&self.zone)
            || self.tzdb_version.is_empty()
            || self.tzdb_version.len() > 16
            || !self.tzdb_version.bytes().all(|b| b.is_ascii_alphanumeric())
        {
            return Err(Error::Invalid("cron rule"));
        }
        ParsedCron::parse(&self.expression)
    }
    fn zone(&self) -> Result<TimeZone> {
        if !self.database_current() {
            return Err(Error::Conflict);
        }
        let (canonical, data) =
            jiff_tzdb::get(&self.zone).ok_or(Error::Invalid("cron IANA zone"))?;
        if canonical != self.zone {
            return Err(Error::Conflict);
        }
        TimeZone::tzif(canonical, data).map_err(|_| Error::Invalid("cron IANA zone data"))
    }
    pub fn next_after(&self, now: u64) -> Result<u64> {
        self.parsed()?.next_with_zone(now, &self.zone()?)
    }
    pub(crate) fn validate_slots(&self, slots: impl Iterator<Item = u64>) -> Result<()> {
        let parsed = self.parsed()?;
        if !self.database_current() {
            // Old-version slots are historical evidence, not current rules.
            return Ok(());
        }
        let zone = self.zone()?;
        for slot in slots {
            let before = slot.checked_sub(1).ok_or(Error::Conflict)?;
            if parsed.next_with_zone(before, &zone)? != slot {
                return Err(Error::Conflict);
            }
        }
        Ok(())
    }
    pub fn label(&self) -> String {
        format!(
            "Cron {} [{}] (tzdb {})",
            self.expression, self.zone, self.tzdb_version
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ms(raw: &str) -> u64 {
        u64::try_from(raw.parse::<Timestamp>().unwrap().as_millisecond()).unwrap()
    }
    #[test]
    fn source_vectors_dom_dow_months_and_century_leap_gap() {
        let vectors = [
            (
                "*/15 * * * *",
                "2026-06-15T12:01:10Z",
                "2026-06-15T12:15:00Z",
            ),
            (
                "0 9 * * MON-FRI",
                "2026-06-12T10:00:00Z",
                "2026-06-15T09:00:00Z",
            ),
            (
                "30 14 1 * *",
                "2026-06-15T12:01:10Z",
                "2026-07-01T14:30:00Z",
            ),
            (
                "0 0 20 * MON",
                "2026-06-15T12:01:10Z",
                "2026-06-20T00:00:00Z",
            ),
            ("0 0 29 2 *", "2026-03-01T00:00:00Z", "2028-02-29T00:00:00Z"),
            (
                "0 0 29 FEB *",
                "2096-02-29T00:00:00Z",
                "2104-02-29T00:00:00Z",
            ),
            (
                "0 0 29 feb *",
                "2097-01-01T00:00:00Z",
                "2104-02-29T00:00:00Z",
            ),
            (
                "0 0 31 FEB MON",
                "2024-02-02T00:00:00Z",
                "2024-02-05T00:00:00Z",
            ),
            (
                "0 0 */1 FEB MON",
                "2024-02-02T00:00:00Z",
                "2024-02-03T00:00:00Z",
            ),
            (
                "0 0 * FEB MON",
                "2024-02-02T00:00:00Z",
                "2024-02-05T00:00:00Z",
            ),
            ("0 0 * * 7", "2024-02-02T00:00:00Z", "2024-02-04T00:00:00Z"),
            ("0 0 * * 0", "2024-02-02T00:00:00Z", "2024-02-04T00:00:00Z"),
            (
                "5/15 9 * * *",
                "2024-01-01T09:05:00Z",
                "2024-01-01T09:20:00Z",
            ),
            (
                "0,30 9-11/2 * JAN,MAR *",
                "2024-01-01T09:30:00Z",
                "2024-01-01T11:00:00Z",
            ),
        ];
        for (expr, reference, expected) in vectors {
            let rule = CronRule::parse(&format!("cron@{expr}[UTC]")).unwrap();
            assert_eq!(
                rule.next_after(ms(reference)).unwrap(),
                ms(expected),
                "{expr}"
            );
            assert!(
                rule.validate_slots(std::iter::once(ms(expected))).is_ok(),
                "{expr}"
            );
        }
        assert!(CronRule::parse("cron@0 0 31 2 *[UTC]").is_err());
        assert!(CronRule::parse("cron@0 0 30 FEB *[UTC]").is_err());
    }
    #[test]
    fn cron_pinned_dst_gap_collapse_and_fold_first_occurrence() {
        let gap = CronRule::parse("cron@0,15,30,45 2 * * *[America/New_York]").unwrap();
        let first = ms("2026-03-08T07:00:00Z");
        assert_eq!(
            gap.next_after(ms("2026-03-08T06:59:59.999Z")).unwrap(),
            first
        );
        assert_eq!(gap.next_after(first).unwrap(), ms("2026-03-09T06:00:00Z"));
        assert!(gap.validate_slots(std::iter::once(first)).is_ok());
        assert!(
            gap.validate_slots(std::iter::once(first + 900_000))
                .is_err()
        );
        let fold = CronRule::parse("cron@30 1 * * *[America/New_York]").unwrap();
        let first = ms("2026-11-01T05:30:00Z");
        assert_eq!(fold.next_after(ms("2026-11-01T04:00:00Z")).unwrap(), first);
        for reference in [
            "2026-11-01T05:30:00Z",
            "2026-11-01T05:45:00Z",
            "2026-11-01T06:15:00Z",
        ] {
            assert_eq!(
                fold.next_after(ms(reference)).unwrap(),
                ms("2026-11-02T06:30:00Z")
            );
        }
        assert!(
            fold.validate_slots(std::iter::once(ms("2026-11-01T06:30:00Z")))
                .is_err()
        );
        let half = CronRule::parse("cron@15 2 * * *[Australia/Lord_Howe]").unwrap();
        assert_eq!(
            half.next_after(ms("2026-10-03T14:00:00Z")).unwrap(),
            ms("2026-10-03T15:30:00Z")
        );
        let skipped = CronRule::parse("cron@0 12 * * FRI[Pacific/Apia]").unwrap();
        let slot = ms("2011-12-30T10:00:00Z");
        assert_eq!(skipped.next_after(slot - 1).unwrap(), slot);
        assert_eq!(
            skipped.next_after(slot).unwrap(),
            ms("2012-01-05T22:00:00Z")
        );
        assert!(skipped.validate_slots(std::iter::once(slot)).is_ok());
        let local = CronRule::parse("cron@30 0 * * MON[Pacific/Kiritimati]").unwrap();
        assert_eq!(
            local.next_after(ms("2024-03-03T10:00:00Z")).unwrap(),
            ms("2024-03-03T10:30:00Z")
        );
    }
    #[test]
    fn bounded_grammar_normalization_sunday_alias_and_old_version() {
        let rule = CronRule::parse("cron@  */15\t9-17  * * MON-FRI [europe/berlin]").unwrap();
        assert_eq!(rule.expression(), "*/15 9-17 * * MON-FRI");
        assert_eq!(rule.timezone(), "Europe/Berlin");
        assert_eq!(rule.tzdb_version(), jiff_tzdb::VERSION.unwrap());
        assert!(
            rule.label()
                .contains("Cron */15 9-17 * * MON-FRI [Europe/Berlin]")
        );
        assert!(rule.next_after(u64::MAX).is_err());
        for bad in [
            "cron@* * * * *",
            "cron@* * * * *[Local]",
            "cron@* * * * *[+05:00]",
            "cron@* * * * *[/etc/localtime]",
            "cron@* * * * *[../UTC]",
            "cron@* * * * *[Europe/Unknown]",
            "cron@* * * * *[UTC] ",
            "cron@* * * * * *[UTC]",
            "cron@* * * * * * *[UTC]",
            "cron@@daily[UTC]",
            "cron@* * * *[UTC]",
            "cron@0 0 L * *[UTC]",
            "cron@0 0 1W * *[UTC]",
            "cron@0 0 ? * MON[UTC]",
            "cron@0 0 * * MON#2[UTC]",
            "cron@*/0 * * * *[UTC]",
            "cron@*/61 * * * *[UTC]",
            "cron@0 0 * * */9[UTC]",
            "cron@0 0 * * FRI-SUN[UTC]",
            "cron@0 0 * * 8[UTC]",
            "cron@60 * * * *[UTC]",
            "cron@0 24 * * *[UTC]",
            "cron@0 0 0 * *[UTC]",
            "cron@0 0 * 13 *[UTC]",
            "cron@1,,2 * * * *[UTC]",
            "cron@1/2/3 * * * *[UTC]",
            "cron@1-2-3 * * * *[UTC]",
            "cron@-1 * * * *[UTC]",
            "cron@+1 * * * *[UTC]",
            "cron@٠ * * * *[UTC]",
        ] {
            assert!(CronRule::parse(bad).is_err(), "{bad}");
        }
        assert!(CronRule::parse(&format!("cron@{} * * * *[UTC]", "0".repeat(101))).is_err());
        assert!(CronRule::parse(&format!("cron@{}* * * * *[UTC]", " ".repeat(200))).is_err());
        let mut stale = rule.clone();
        stale.tzdb_version = "2000a".into();
        assert!(!stale.database_current());
        assert!(
            stale
                .validate_slots(std::iter::once(ms("2024-01-01T00:00:00Z")))
                .is_ok()
        );
        assert!(stale.next_after(ms("2024-01-01T00:00:00Z")).is_err());
    }
}
