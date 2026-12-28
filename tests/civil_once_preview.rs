//! Source-backed civil one-time authoring, no scheduler or network.
use conclave::schedule_once::{AbsoluteOnce, CivilOnceResolution, resolve_civil_once};
use jiff::civil::Date;
#[test]
fn civil_once_exact_zones_gap_end_fold_first_and_canonical_utc_roundtrip() {
    let cases = [
        (
            "2026-06-15",
            "09:00",
            "Asia/Shanghai",
            "once@2026-06-15T01:00:00Z",
            CivilOnceResolution::Exact,
        ),
        (
            "2026-06-15",
            "09:00",
            "UTC",
            "once@2026-06-15T09:00:00Z",
            CivilOnceResolution::Exact,
        ),
        (
            "2026-03-08",
            "02:30",
            "America/New_York",
            "once@2026-03-08T07:00:00Z",
            CivilOnceResolution::GapEndTransition,
        ),
        (
            "2026-11-01",
            "01:30",
            "America/New_York",
            "once@2026-11-01T05:30:00Z",
            CivilOnceResolution::FirstFoldOccurrence,
        ),
        (
            "2026-10-04",
            "02:15",
            "Australia/Lord_Howe",
            "once@2026-10-03T15:30:00Z",
            CivilOnceResolution::GapEndTransition,
        ),
        (
            "2011-12-30",
            "12:00",
            "Pacific/Apia",
            "once@2011-12-30T10:00:00Z",
            CivilOnceResolution::GapEndTransition,
        ),
    ];
    for (date, clock, zone, expected, resolution) in cases {
        let preview = resolve_civil_once(date.parse::<Date>().unwrap(), clock, zone).unwrap();
        assert_eq!(preview.rule_text(), expected, "{date} {clock} {zone}");
        assert_eq!(preview.instant(), AbsoluteOnce::parse(expected).unwrap());
        assert_eq!(preview.resolution(), resolution);
        assert_eq!(preview.timezone(), zone);
        assert_eq!(preview.tzdb_version(), jiff_tzdb::VERSION.unwrap());
    }
    let canonical =
        resolve_civil_once("2026-06-15".parse().unwrap(), "09:00", "europe/berlin").unwrap();
    assert_eq!(canonical.timezone(), "Europe/Berlin");
}
#[test]
fn civil_once_rejects_missing_clock_zone_invalid_bounds_and_does_not_guess() {
    let date = "2026-06-15".parse::<Date>().unwrap();
    for clock in [
        "",
        "9:00",
        "09:0",
        "09:00:00",
        "09:00.123",
        "24:00",
        "12:60",
        "09:00 ",
        " 09:00",
        "٠٩:٠٠",
        "\n09:00",
    ] {
        assert!(resolve_civil_once(date, clock, "UTC").is_err(), "{clock:?}");
    }
    for zone in [
        "",
        "Local",
        "A",
        "America/",
        "Not/AZone",
        "UTC\n",
        "UTC ",
        "+05:00",
        "/etc/localtime",
        "../UTC",
    ] {
        assert!(resolve_civil_once(date, "09:00", zone).is_err(), "{zone:?}");
    }
    assert!(Date::new(2026, 2, 30).is_err());
    assert!(resolve_civil_once("1969-12-31".parse().unwrap(), "23:59", "UTC").is_err());
    assert!(resolve_civil_once("1970-01-01".parse().unwrap(), "00:00", "UTC").is_err());
    // Conversion is authoring only, never a time shift to now/future.
    let old = resolve_civil_once("2024-01-01".parse().unwrap(), "00:01", "UTC").unwrap();
    assert_eq!(old.rule_text(), "once@2024-01-01T00:01:00Z");
}
