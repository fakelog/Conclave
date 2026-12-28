use conclave::schedule::{
    IntervalUnit::{Hours, Minutes},
    interval_minutes,
};

#[test]
fn source_interval_bounds_and_canonical_conversion() {
    for (amount, unit, expected) in [
        ("1", Minutes, 1),
        ("525600", Minutes, 525600),
        ("1", Hours, 60),
        ("8760", Hours, 525600),
        ("000001", Hours, 60),
        ("60", Minutes, 60),
    ] {
        assert_eq!(interval_minutes(amount, unit).unwrap(), expected);
    }
    for (amount, unit) in [
        ("525601", Minutes),
        ("8761", Hours),
        ("999999", Hours),
        ("0", Minutes),
        ("", Hours),
        ("-1", Minutes),
        ("+1", Minutes),
        ("1.5", Hours),
        (" 2", Minutes),
        ("2 ", Hours),
        ("1e2", Minutes),
        ("１", Minutes),
        ("0000001", Hours),
        ("4294967295", Hours),
    ] {
        assert!(interval_minutes(amount, unit).is_err(), "{amount}");
    }
}
