//! Source-backed one-time absolute schedule, normalized to exact UTC
//! milliseconds. No ambient timezone or implicit rollover/truncation.
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

/// Strict RFC3339 absolute instant. The persisted value is the reviewed UTC
/// millisecond, not a relative delay or timezone-dependent civil time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AbsoluteOnce(u64);

impl AbsoluteOnce {
    /// Example: once@2027-01-04T09:30:00+05:00 or once@2027-01-04T04:30:00Z.
    /// Seconds are obligatory; fractional seconds are limited to exact
    /// milliseconds (1–3 digits). Reject unknown -00:00 offsets.
    pub fn parse(raw: &str) -> Result<Self> {
        let invalid =
            || Error::Invalid("absolute once (once@YYYY-MM-DDTHH:MM:SS[.mmm]Z or ±HH:MM)");
        // "once@" + 19 fixed digits/separators + optional ".mmm" + "+HH:MM".
        if raw.len() > 34 {
            return Err(invalid());
        }
        let timestamp = raw.strip_prefix("once@").ok_or_else(invalid)?;
        let bytes = timestamp.as_bytes();
        if bytes.len() < 20
            || bytes[4] != b'-'
            || bytes[7] != b'-'
            || bytes[10] != b'T'
            || bytes[13] != b':'
            || bytes[16] != b':'
            || [0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18]
                .iter()
                .any(|&i| !bytes[i].is_ascii_digit())
            || &bytes[..4] == b"0000"
            || (bytes[17] - b'0') * 10 + bytes[18] - b'0' >= 60
        {
            return Err(invalid());
        }
        let mut tail = &bytes[19..];
        if let Some(fraction) = tail.strip_prefix(b".") {
            let digits = fraction.iter().take_while(|b| b.is_ascii_digit()).count();
            if !(1..=3).contains(&digits) {
                return Err(invalid());
            }
            tail = &fraction[digits..];
        }
        if tail != b"Z"
            && !(tail.len() == 6
                && matches!(tail[0], b'+' | b'-')
                && tail[3] == b':'
                && [1, 2, 4, 5].iter().all(|&i| tail[i].is_ascii_digit())
                && tail != b"-00:00")
        {
            return Err(invalid());
        }
        let parsed = OffsetDateTime::parse(timestamp, &Rfc3339).map_err(|_| invalid())?;
        let nanos = parsed.unix_timestamp_nanos();
        if nanos % 1_000_000 != 0 {
            return Err(invalid());
        }
        let rule = Self(u64::try_from(nanos / 1_000_000).map_err(|_| invalid())?);
        rule.validate()?;
        Ok(rule)
    }
    pub fn timestamp_ms(self) -> u64 {
        self.0
    }
    pub(crate) fn validate(self) -> Result<()> {
        if self.0 == 0
            || !OffsetDateTime::from_unix_timestamp_nanos(i128::from(self.0) * 1_000_000)
                .is_ok_and(|instant| (1970..=9999).contains(&instant.year()))
        {
            return Err(Error::Invalid("absolute once instant"));
        }
        Ok(())
    }
    pub fn label(self) -> String {
        OffsetDateTime::from_unix_timestamp_nanos(i128::from(self.0) * 1_000_000)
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
            .unwrap_or_else(|_| format!("{} ms since Unix epoch (UTC)", self.0))
    }
}

/// How the explicit civil minute maps to the bundled zone's UTC timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CivilOnceResolution {
    Exact,
    FirstFoldOccurrence,
    GapEndTransition,
}

/// Authoring-only result. The existing schedule stores only the exact UTC
/// absolute instant, never a rule that could move after a TZDB update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CivilOncePreview {
    instant: AbsoluteOnce,
    rule_text: String,
    zone: String,
    tzdb_version: String,
    resolution: CivilOnceResolution,
}
impl CivilOncePreview {
    pub fn instant(&self) -> AbsoluteOnce {
        self.instant
    }
    pub fn rule_text(&self) -> &str {
        &self.rule_text
    }
    pub fn timezone(&self) -> &str {
        &self.zone
    }
    pub fn tzdb_version(&self) -> &str {
        &self.tzdb_version
    }
    pub fn resolution(&self) -> CivilOnceResolution {
        self.resolution
    }
}

/// Convert an explicitly selected civil date, strict HH:MM and explicit
/// UTC/IANA zone to the existing once@UTC grammar. No default clock,
/// ambient timezone, scheduling, persistence, or future-slot selection.
/// Existing ScheduleCreate/TimingEdit review decides whether it is future.
pub fn resolve_civil_once(
    date: jiff::civil::Date,
    clock: &str,
    zone_name: &str,
) -> Result<CivilOncePreview> {
    use crate::schedule_zone::{civil_timestamp, current_version, valid_zone_name};
    use jiff::{
        civil::DateTime,
        tz::{AmbiguousOffset, TimeZone},
    };
    let invalid = || Error::Invalid("civil once time (HH:MM and explicit IANA zone)");
    let [h1, h2, b':', m1, m2] = clock.as_bytes() else {
        return Err(invalid());
    };
    if ![h1, h2, m1, m2].iter().all(|b| b.is_ascii_digit()) || !valid_zone_name(zone_name) {
        return Err(invalid());
    }
    let hour = (h1 - b'0') * 10 + h2 - b'0';
    let minute = (m1 - b'0') * 10 + m2 - b'0';
    if hour >= 24 || minute >= 60 {
        return Err(invalid());
    }
    let (canonical, data) = jiff_tzdb::get(zone_name).ok_or_else(invalid)?;
    let zone =
        TimeZone::tzif(canonical, data).map_err(|_| Error::Invalid("civil once zone data"))?;
    let civil = DateTime::new(
        date.year(),
        date.month(),
        date.day(),
        hour as i8,
        minute as i8,
        0,
        0,
    )
    .map_err(|_| invalid())?;
    let resolution = match zone.to_ambiguous_timestamp(civil).offset() {
        AmbiguousOffset::Unambiguous { .. } => CivilOnceResolution::Exact,
        AmbiguousOffset::Fold { .. } => CivilOnceResolution::FirstFoldOccurrence,
        AmbiguousOffset::Gap { .. } => CivilOnceResolution::GapEndTransition,
    };
    let timestamp = civil_timestamp(date, hour, minute, &zone)?;
    // The input is minute-precision and TZif transitions are whole seconds;
    // never silently round a result if that invariant changes.
    let ms = u64::try_from(timestamp.as_millisecond()).map_err(|_| invalid())?;
    if timestamp.subsec_nanosecond() != 0 {
        return Err(Error::Protocol);
    }
    let instant = AbsoluteOnce(ms);
    instant.validate()?;
    let utc = OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000)
        .map_err(|_| Error::Limit)?;
    let rule_text = format!(
        "once@{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        utc.year(),
        utc.month() as u8,
        utc.day(),
        utc.hour(),
        utc.minute(),
        utc.second()
    );
    if AbsoluteOnce::parse(&rule_text)? != instant {
        return Err(Error::Protocol);
    }
    Ok(CivilOncePreview {
        instant,
        rule_text,
        zone: canonical.to_owned(),
        tzdb_version: current_version()?.to_owned(),
        resolution,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_rfc3339_absolute_offset_and_millisecond_precision() {
        let utc = AbsoluteOnce::parse("once@2027-01-04T04:30:00.123Z").unwrap();
        let offset = AbsoluteOnce::parse("once@2027-01-04T09:30:00.123+05:00").unwrap();
        let west = AbsoluteOnce::parse("once@2027-01-03T23:30:00.123-05:00").unwrap();
        assert_eq!(utc, offset);
        assert_eq!(utc, west);
        assert_eq!(utc.label(), "2027-01-04 04:30:00.123 UTC");
        let base = AbsoluteOnce::parse("once@2027-01-04T04:30:00Z")
            .unwrap()
            .timestamp_ms();
        for (fraction, delta) in [(".1", 100), (".12", 120), (".123", 123)] {
            assert_eq!(
                AbsoluteOnce::parse(&format!("once@2027-01-04T04:30:00{fraction}Z"))
                    .unwrap()
                    .timestamp_ms(),
                base + delta
            );
        }
        assert!(AbsoluteOnce::parse("once@2024-02-29T00:00:00+00:00").is_ok());
        assert!(AbsoluteOnce(u64::MAX).validate().is_err());
    }
    #[test]
    fn rejects_invalid_rollover_unknown_offset_truncation_and_oversized_grammar() {
        for invalid in [
            "once@2027-01-04T04:30Z",
            "once@2027-01-04T04:30:00",
            "once@2027-01-04t04:30:00z",
            "once@2027-01-04 04:30:00Z",
            "once@2027-01-04T04:30:60Z",
            "once@2027-01-04T24:00:00Z",
            "once@2027-01-04T04:60:00Z",
            "once@2027-02-29T00:00:00Z",
            "once@2027-02-30T00:00:00Z",
            "once@2027-13-01T00:00:00Z",
            "once@0000-01-01T00:00:00Z",
            "once@1970-01-01T00:00:00Z",
            "once@1969-12-31T23:59:59Z",
            "once@2027-01-04T04:30:00-00:00",
            "once@2027-01-04T04:30:00+24:00",
            "once@2027-01-04T04:30:00+05:60",
            "once@2027-01-04T04:30:00+0500",
            "once@2027-01-04T04:30:00+05:00:00",
            "once@2027-01-04T04:30:00.1234Z",
            "once@2027-01-04T04:30:00.Z",
            "once@2027-01-04T04:30:00Z[UTC]",
            "once@2027-01-04T04:30:00Z ",
            "once@٢٠٢٧-01-04T04:30:00Z",
        ] {
            assert!(AbsoluteOnce::parse(invalid).is_err(), "{invalid}");
        }
        assert!(AbsoluteOnce::parse(&format!("once@{}", "0".repeat(4096))).is_err());
        assert!(
            crate::schedule_zone::ZonedCalendarRule::parse(&format!("{}[UTC]", "x".repeat(4096)))
                .is_err()
        );
    }
}
