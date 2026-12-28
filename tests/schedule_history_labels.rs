//! Display-only history labels preserve UTC slot and finish semantics.
use conclave::{
    Id,
    schedule::{ArchivedRecurrence, Outcome, Run},
};
#[test]
fn history_labels_distinguish_timed_slot_manual_and_pending_without_fabricated_firing_time() {
    let slot_ms = "2026-06-15T09:30:00.123Z"
        .parse::<jiff::Timestamp>()
        .unwrap()
        .as_millisecond() as u64;
    let mut run = Run {
        id: Id::new_v4(),
        slot_ms,
        decision_at_ms: None,
        finished_ms: Some(slot_ms + 5_000),
        outcome: Outcome::Missed,
        manual: false,
        archived_rule: Some(ArchivedRecurrence::Interval(30)),
    };
    assert_eq!(
        run.history_slot_label(),
        "Missed • Scheduled slot: 2026-06-15 09:30:00.123 UTC"
    );
    assert_eq!(
        run.history_finished_label(),
        "Finished: 2026-06-15 09:30:05.123 UTC"
    );
    assert_eq!(
        run.history_decision_label(),
        "Local decision time not recorded"
    );
    run.decision_at_ms = Some(slot_ms + 5_000);
    assert_eq!(
        run.history_decision_label(),
        "Local decision: 2026-06-15 09:30:05.123 UTC"
    );
    run.decision_at_ms = None;
    assert_eq!(
        run.archived_recurrence_label().as_deref(),
        Some("Every 30 min")
    );
    run.manual = true;
    run.outcome = Outcome::Claimed;
    run.finished_ms = None;
    run.archived_rule = None;
    assert_eq!(
        run.history_slot_label(),
        "Claimed • Manual run: 2026-06-15 09:30:00.123 UTC"
    );
    assert_eq!(run.history_finished_label(), "Finish not recorded");
    // Even an old out-of-range stored timestamp is shown truthfully, not
    // silently truncated or interpreted in the host's timezone.
    run.slot_ms = u64::MAX;
    assert!(
        run.history_slot_label()
            .contains("18446744073709551615 ms since Unix epoch (UTC)")
    );
}
