//! Presentation-only chronology for the current direct transcript projection.
//! Uses recorded timestamps and the caller's retained row order; never sorts,
//! changes messages, infers a remote timestamp, or reads the system clock.
use crate::model::{Id, Message};

/// BotArk groups consecutive same-author rows only within five minutes.
pub const RUN_GAP_MS: u64 = 5 * 60 * 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DayLabel {
    /// Calendar date in explicit UTC; no inferred provider/local timezone.
    Known(time::Date),
    Unavailable,
}
impl DayLabel {
    pub fn text(self) -> String {
        match self {
            Self::Known(date) => format!("{date} UTC"),
            Self::Unavailable => "Date unavailable".to_owned(),
        }
    }
}

/// The metadata attaches to the message's existing row, not a separate index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowChronology {
    pub divider: Option<DayLabel>,
    pub first_in_run: bool,
}

fn recorded_stamp(created_at_ms: u64) -> Option<time::OffsetDateTime> {
    if created_at_ms == 0 {
        return None;
    }
    // An unavailable or out-of-range recorded timestamp stays unavailable.
    time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(created_at_ms) * 1_000_000).ok()
}

/// The recorded message clock, not a send/receipt/reply or inferred remote
/// timestamp. Use the same explicit UTC calendar as the day divider; no
/// current clock, ambient local timezone, or timestamp substitution.
pub fn recorded_clock(created_at_ms: u64) -> Option<String> {
    let stamp = recorded_stamp(created_at_ms)?;
    Some(format!("{:02}:{:02} UTC", stamp.hour(), stamp.minute()))
}

fn day(message: &Message) -> DayLabel {
    recorded_stamp(message.created_at_ms)
        .map_or(DayLabel::Unavailable, |stamp| DayLabel::Known(stamp.date()))
}

/// Compare only the previous visible row in the same exact direct projection.
/// Unavailable dates remain unavailable and break every sender run, even when
/// a single divider is sufficient for adjacent unavailable-date rows.
pub fn row(previous: Option<&Message>, current: &Message) -> RowChronology {
    let current_day = day(current);
    let previous_day = previous.map(day);
    let same_run = previous.is_some_and(|previous| {
        matches!(current_day, DayLabel::Known(_))
            && previous_day == Some(current_day)
            && previous.role == current.role
            && previous.member == current.member
            && previous.created_at_ms.abs_diff(current.created_at_ms) < RUN_GAP_MS
    });
    RowChronology {
        divider: (previous_day != Some(current_day)).then_some(current_day),
        first_in_run: !same_run,
    }
}

/// Iterate a caller-selected projection without adding/removing/reordering
/// rows. Stable message UUIDs remain the navigation/search anchor.
pub fn project<'a>(
    rows: impl IntoIterator<Item = &'a Message>,
) -> impl Iterator<Item = (Id, RowChronology)> {
    rows.into_iter()
        .scan(None::<&'a Message>, |previous, current| {
            let metadata = row(*previous, current);
            *previous = Some(current);
            Some((current.id, metadata))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Delivery, Role};

    const DAY: u64 = 24 * 60 * 60 * 1000;
    fn message(role: Role, member: Option<Id>, stamp: u64) -> Message {
        let mut msg = Message::new(role, "fixture".to_owned(), member, Delivery::Accepted).unwrap();
        msg.created_at_ms = stamp;
        msg
    }

    #[test]
    fn recorded_clock_exact_utc_boundary_and_unavailable() {
        assert_eq!(recorded_clock(0), None);
        assert_eq!(recorded_clock(u64::MAX), None);
        assert_eq!(recorded_clock(1).as_deref(), Some("00:00 UTC"));
        assert_eq!(recorded_clock(DAY - 1).as_deref(), Some("23:59 UTC"));
        assert_eq!(recorded_clock(DAY).as_deref(), Some("00:00 UTC"));
        assert_eq!(
            recorded_clock(DAY + 9 * 60 * 60 * 1000 + 41 * 60 * 1000 + 59_999).as_deref(),
            Some("09:41 UTC")
        );
        assert_eq!(
            recorded_clock(DAY + 9 * 60 * 60 * 1000 + 42 * 60 * 1000).as_deref(),
            Some("09:42 UTC")
        );
    }

    #[test]
    fn exact_day_boundary_and_five_minute_run() {
        let day_1 = message(Role::Assistant, None, DAY - 1);
        let day_2 = message(Role::Assistant, None, DAY);
        let just_below = message(Role::Assistant, None, DAY + RUN_GAP_MS - 1);
        let exact_gap = message(Role::Assistant, None, DAY + RUN_GAP_MS);
        assert_eq!(row(None, &day_1).divider.unwrap().text(), "1970-01-01 UTC");
        let next = row(Some(&day_1), &day_2);
        assert_eq!(next.divider.unwrap().text(), "1970-01-02 UTC");
        assert!(next.first_in_run);
        assert_eq!(
            row(Some(&day_2), &just_below),
            RowChronology {
                divider: None,
                first_in_run: false
            }
        );
        assert!(row(Some(&day_2), &exact_gap).first_in_run);
        // Upstream compares absolute time gap; never sort out-of-order rows.
        assert!(!row(Some(&just_below), &day_2).first_in_run);
        assert!(row(Some(&exact_gap), &day_2).first_in_run);
    }

    #[test]
    fn unknown_and_out_of_range_never_become_epoch_or_join_runs() {
        let known = message(Role::Assistant, None, DAY);
        let unknown = message(Role::Assistant, None, 0);
        let invalid = message(Role::Assistant, None, u64::MAX);
        assert_eq!(row(None, &unknown).divider, Some(DayLabel::Unavailable));
        assert_eq!(
            row(Some(&known), &unknown).divider.unwrap().text(),
            "Date unavailable"
        );
        assert_eq!(
            row(Some(&unknown), &invalid),
            RowChronology {
                divider: None,
                first_in_run: true
            }
        );
        assert_eq!(
            row(Some(&invalid), &unknown),
            RowChronology {
                divider: None,
                first_in_run: true
            }
        );
        let returned = row(Some(&unknown), &known);
        assert_eq!(returned.divider.unwrap().text(), "1970-01-02 UTC");
        assert!(returned.first_in_run);
    }

    #[test]
    fn role_member_filter_and_prepend_preserve_exact_ids() {
        let a = Id::new_v4();
        let b = Id::new_v4();
        let before = message(Role::Assistant, Some(a), DAY);
        let hidden = message(Role::User, None, DAY + 1);
        let after = message(Role::Assistant, Some(a), DAY + 2);
        let other = message(Role::Assistant, Some(b), DAY + 3);
        let rows = [before.clone(), hidden.clone(), after.clone(), other.clone()];
        let full: Vec<_> = project(rows.iter()).collect();
        assert_eq!(
            full.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            rows.iter().map(|m| m.id).collect::<Vec<_>>()
        );
        assert!(full[2].1.first_in_run);
        assert!(full[3].1.first_in_run);
        // Filtered presentation compares the previous visible row only.
        let filtered: Vec<_> = project([&rows[0], &rows[2], &rows[3]]).collect();
        assert_eq!(
            filtered.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            vec![before.id, after.id, other.id]
        );
        assert!(!filtered[1].1.first_in_run);
        assert!(filtered[2].1.first_in_run);
        // Prepending retains the stable anchor UUID but updates its divider.
        let old: Vec<_> = project([&after, &other]).collect();
        assert_eq!(old[0].0, filtered[1].0);
        assert!(old[0].1.divider.is_some());
        assert!(filtered[1].1.divider.is_none());
        assert_eq!(rows, [before, hidden, after, other]);
    }
}
