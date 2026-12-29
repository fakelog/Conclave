//! Explicit local reassignment of an unused paused schedule, adapted from
//! BotArk's schedule editor target selection. No history may change owners,
//! and a new target never inherits an armed slot or a send authorization.
use crate::{
    Account, Credentials, Error, Id, Provider, Result, Snapshot, Store,
    active_route::RouteUse,
    room_dispatch_fence::dot_alias,
    schedule::{Schedule, can_schedule},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScheduleRetargetForm {
    pub schedule: Id,
    pub target: Id,
}

fn direct_dot_destination(state: &Snapshot, account: &Account) -> Result<()> {
    state.active_account_for(account, RouteUse::Direct)?;
    if account.provider != Provider::Dot
        || !can_schedule(account)
        || state.accounts.iter().any(|other| dot_alias(account, other))
    {
        return Err(Error::Conflict);
    }
    Ok(())
}

fn exact_schedule(state: &Snapshot, id: Id) -> Result<&Schedule> {
    let mut jobs = state.schedules.iter().filter(|s| s.id == id);
    let row = jobs.next().ok_or(Error::NotFound)?;
    if jobs.next().is_some() {
        return Err(Error::Conflict);
    }
    Ok(row)
}

/// Cheap eligibility for the original painted row. Full prepare/confirm
/// additionally verify the candidate target and entire workspace.
pub fn schedule_retarget_eligible(state: &Snapshot, original: &Schedule, now: u64) -> bool {
    exact_schedule(state, original.id).is_ok_and(|row| row == original)
        && original.next_at_ms.is_none()
        && original.history.is_empty()
        && original.calendar_available()
        && original
            .absolute_once
            .is_none_or(|instant| instant.timestamp_ms() > now)
        && direct_dot_destination(state, &original.target).is_ok()
}

/// An explicitly selected distinct current direct Dot route. Any local
/// duplicate profile/room alias is deliberately excluded even if both
/// accounts are currently direct-owned.
pub fn schedule_retarget_destination(
    state: &Snapshot,
    original: &Schedule,
    target: Id,
    now: u64,
) -> bool {
    schedule_retarget_eligible(state, original, now)
        && target != original.target.id
        && state
            .account(target)
            .is_ok_and(|account| direct_dot_destination(state, account).is_ok())
}

/// Unpersisted exact review, including both endpoint identities and their
/// current credential generations. No credential bytes or provider calls.
pub struct ScheduleRetargetReview {
    id: Id,
    original: Schedule,
    candidate: Schedule,
    form: ScheduleRetargetForm,
    old_generation: Option<Id>,
    new_generation: Option<Id>,
    old_lifecycle_revision: Option<Id>,
    new_lifecycle_revision: Option<Id>,
    reviewed_at_ms: u64,
}

impl ScheduleRetargetReview {
    pub fn prepare(
        state: &Snapshot,
        credentials: &Credentials,
        form: ScheduleRetargetForm,
        now: u64,
    ) -> Result<Self> {
        let original = exact_schedule(state, form.schedule)?;
        original.validate()?;
        if !schedule_retarget_destination(state, original, form.target, now) {
            return Err(Error::Conflict);
        }
        let destination = state.account(form.target)?.clone();
        let mut candidate = original.clone();
        // Change only this route pin. In particular, retain the exact name,
        // prompt, recurrence/TZDB, relative once semantics and paused state.
        // No constructor, next-slot calculation, history archive or dispatch.
        candidate.target = destination;
        candidate.validate()?;
        Ok(Self {
            id: Id::new_v4(),
            original: original.clone(),
            candidate,
            form,
            old_generation: credentials.generation(original.target.id),
            new_generation: credentials.generation(form.target),
            old_lifecycle_revision: state.account_lifecycle_revision(original.target.id)?,
            new_lifecycle_revision: state.account_lifecycle_revision(form.target)?,
            reviewed_at_ms: now,
        })
    }

    pub fn id(&self) -> Id {
        self.id
    }
    pub fn original(&self) -> &Schedule {
        &self.original
    }
    pub fn candidate(&self) -> &Schedule {
        &self.candidate
    }
    pub fn destination_credential_available(&self) -> bool {
        self.new_generation.is_some()
    }
    pub fn current(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        form: ScheduleRetargetForm,
        now: u64,
    ) -> bool {
        form == self.form
            && now >= self.reviewed_at_ms
            && schedule_retarget_destination(state, &self.original, self.form.target, now)
            && state.account(self.form.target).ok() == Some(&self.candidate.target)
            && credentials.generation(self.original.target.id) == self.old_generation
            && credentials.generation(self.form.target) == self.new_generation
            && state
                .account_lifecycle_revision(self.original.target.id)
                .is_ok_and(|r| r == self.old_lifecycle_revision)
            && state
                .account_lifecycle_revision(self.form.target)
                .is_ok_and(|r| r == self.new_lifecycle_revision)
    }
}

impl Store {
    /// Exact explicitly approved reassignment in one durable local write.
    /// The same schedule remains paused; resume/rearm is a separate action.
    pub fn confirm_schedule_retarget(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        review: ScheduleRetargetReview,
        form: ScheduleRetargetForm,
        now: u64,
        approved: Id,
    ) -> Result<Id> {
        if review.id() != approved || !review.current(state, credentials, form, now) {
            return Err(Error::Conflict);
        }
        state.validate()?;
        let mut next = state.clone();
        let index = next
            .schedules
            .iter()
            .position(|s| s.id == form.schedule)
            .ok_or(Error::NotFound)?;
        next.schedules[index] = review.candidate;
        self.save(&next)?;
        *state = next;
        Ok(form.schedule)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        RoomMode, schedule::CalendarRule, schedule_cron::CronRule, schedule_once::AbsoluteOnce,
        schedule_zone::ZonedCalendarRule,
    };
    fn account(name: &str, profile: &str, room: &str) -> Account {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(profile.into());
        a.remote_room = Some(room.into());
        a
    }
    fn fixture() -> (Snapshot, Credentials, Id, Id) {
        let mut state = Snapshot::default();
        let a = account("Source", "fixture-a", "fixture-room-a");
        let b = account("Destination", "fixture-b", "fixture-room-b");
        let ids = (a.id, b.id);
        state.add_account(a).unwrap();
        state.add_account(b).unwrap();
        let mut credentials = Credentials::default();
        credentials.set(ids.0, "synthetic-a".into()).unwrap();
        credentials.set(ids.1, "synthetic-b".into()).unwrap();
        (state, credentials, ids.0, ids.1)
    }
    fn store(state: &Snapshot) -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(state).unwrap();
        (dir, store)
    }
    fn paused_interval(state: &mut Snapshot, a: Id) -> Id {
        let mut job = Schedule::new(
            state.account(a).unwrap().clone(),
            "Unused schedule",
            "exact literal prompt",
            0,
            1440,
            Some(60),
        )
        .unwrap();
        job.pause();
        state.add_schedule(job).unwrap()
    }
    fn prepare(
        state: &Snapshot,
        keys: &Credentials,
        id: Id,
        target: Id,
        now: u64,
    ) -> ScheduleRetargetReview {
        ScheduleRetargetReview::prepare(
            state,
            keys,
            ScheduleRetargetForm {
                schedule: id,
                target,
            },
            now,
        )
        .unwrap()
    }

    #[test]
    fn retarget_all_unused_modes_changes_only_route_and_stays_paused() {
        let (mut state, keys, a, b) = fixture();
        let old = state.account(a).unwrap().clone();
        let new = state.account(b).unwrap().clone();
        let now = 1234;
        let jobs = [
            Schedule::new(old.clone(), "interval", "exact prompt", now, 5, Some(60)).unwrap(),
            Schedule::new(old.clone(), "relative once", "exact prompt", now, 5, None).unwrap(),
            Schedule::new_calendar(
                old.clone(),
                "UTC weekday",
                "exact prompt",
                now,
                CalendarRule::parse_utc("weekdays@09:30Z").unwrap(),
            )
            .unwrap(),
            Schedule::new_zoned_calendar(
                old.clone(),
                "IANA",
                "exact prompt",
                now,
                ZonedCalendarRule::parse("daily@09:30[Europe/Berlin]").unwrap(),
            )
            .unwrap(),
            Schedule::new_cron(
                old.clone(),
                "cron",
                "exact prompt",
                now,
                CronRule::parse("cron@*/15 9-17 * * MON-FRI[UTC]").unwrap(),
            )
            .unwrap(),
            Schedule::new_absolute_once(
                old.clone(),
                "absolute",
                "exact prompt",
                now,
                AbsoluteOnce::parse("once@2030-01-04T09:30:00+05:00").unwrap(),
            )
            .unwrap(),
        ];
        for mut job in jobs {
            job.pause();
            state.add_schedule(job).unwrap();
        }
        let (_dir, store) = store(&state);
        let originals = state.schedules.clone();
        for original in originals {
            let id = original.id;
            let form = ScheduleRetargetForm {
                schedule: id,
                target: b,
            };
            let review = ScheduleRetargetReview::prepare(&state, &keys, form, now).unwrap();
            assert_eq!(review.original(), &original);
            let mut expected = original.clone();
            expected.target = new.clone();
            assert_eq!(review.candidate(), &expected);
            assert!(review.destination_credential_available());
            let approved = review.id();
            assert_eq!(
                store
                    .confirm_schedule_retarget(&mut state, &keys, review, form, now + 1, approved)
                    .unwrap(),
                id
            );
            let current = exact_schedule(&state, id).unwrap();
            assert_eq!(current, &expected);
            assert!(!current.due(u64::MAX));
            assert!(
                state
                    .claim_manual_schedule(id, now + 2, false, true)
                    .is_err()
            );
            assert_eq!(exact_schedule(&state, id).unwrap(), &expected);
        }
        assert_eq!(state.schedules, store.load().unwrap().schedules);
        assert_eq!(state.account(a).unwrap(), &old);
        assert_eq!(state.account(b).unwrap(), &new);
        assert!(state.messages(a).is_empty() && state.messages(b).is_empty());
    }

    #[test]
    fn stale_form_route_credentials_and_unapproved_review_never_write() {
        let (mut state, mut keys, a, b) = fixture();
        let id = paused_interval(&mut state, a);
        let form = ScheduleRetargetForm {
            schedule: id,
            target: b,
        };
        let (_dir, store) = store(&state);
        let baseline = std::fs::read(store.path()).unwrap();
        let original = state.schedules[0].clone();
        let review = prepare(&state, &keys, id, b, 100);
        assert!(
            store
                .confirm_schedule_retarget(&mut state, &keys, review, form, 100, Id::new_v4())
                .is_err()
        );
        let review = prepare(&state, &keys, id, b, 100);
        let approved = review.id();
        assert!(
            store
                .confirm_schedule_retarget(
                    &mut state,
                    &keys,
                    review,
                    ScheduleRetargetForm {
                        schedule: id,
                        target: a
                    },
                    100,
                    approved
                )
                .is_err()
        );
        let review = prepare(&state, &keys, id, b, 100);
        let approved = review.id();
        assert!(
            store
                .confirm_schedule_retarget(&mut state, &keys, review, form, 99, approved)
                .is_err()
        );

        for endpoint in [a, b] {
            let review = prepare(&state, &keys, id, b, 100);
            keys.set(endpoint, "synthetic-rotation".into()).unwrap();
            let approved = review.id();
            assert!(
                store
                    .confirm_schedule_retarget(&mut state, &keys, review, form, 100, approved)
                    .is_err()
            );
            let review = prepare(&state, &keys, id, b, 100);
            let name = state.account(endpoint).unwrap().name.clone();
            state.account_mut(endpoint).unwrap().name = "changed local account".into();
            let approved = review.id();
            assert!(
                store
                    .confirm_schedule_retarget(&mut state, &keys, review, form, 100, approved)
                    .is_err()
            );
            state.account_mut(endpoint).unwrap().name = name;
        }

        let review = prepare(&state, &keys, id, b, 100);
        state.schedules[0].prompt = "new literal prompt".into();
        let approved = review.id();
        assert!(
            store
                .confirm_schedule_retarget(&mut state, &keys, review, form, 100, approved)
                .is_err()
        );
        state.schedules[0] = original.clone();
        let review = prepare(&state, &keys, id, b, 100);
        let approved = review.id();
        assert!(
            Store::new(store.path().to_owned())
                .confirm_schedule_retarget(&mut state, &keys, review, form, 100, approved)
                .is_err()
        );
        assert_eq!(std::fs::read(store.path()).unwrap(), baseline);
        assert_eq!(state.schedules[0], original);
        assert!(state.messages(a).is_empty() && state.messages(b).is_empty());
    }

    #[test]
    fn enabled_pending_used_expired_group_and_alias_routes_rejected() {
        let (mut state, keys, a, b) = fixture();
        let id = paused_interval(&mut state, a);
        let form = ScheduleRetargetForm {
            schedule: id,
            target: b,
        };
        let original = state.schedules[0].clone();
        assert!(!schedule_retarget_destination(&state, &original, a, 0));
        state.resume_schedule(id, 0).unwrap();
        assert!(ScheduleRetargetReview::prepare(&state, &keys, form, 0).is_err());
        let slot = state.schedules[0].next_at_ms.unwrap();
        state
            .claim_schedule(id, slot, false, true)
            .unwrap()
            .unwrap();
        state.pause_schedule(id).unwrap();
        assert!(state.schedules[0].pending());
        assert!(ScheduleRetargetReview::prepare(&state, &keys, form, slot).is_err());
        let run = state.schedules[0].history[0].id;
        state.schedules[0]
            .finish(run, crate::schedule::Outcome::Unknown, slot)
            .unwrap();
        assert!(!state.schedules[0].pending());
        assert!(ScheduleRetargetReview::prepare(&state, &keys, form, slot).is_err());

        // Fresh isolated fixture: a group or a duplicate remote profile
        // or room must not become the new route or the reviewed old route.
        let (mut state, keys, a, b) = fixture();
        let id = paused_interval(&mut state, a);
        let form = ScheduleRetargetForm {
            schedule: id,
            target: b,
        };
        let review = prepare(&state, &keys, id, b, 0);
        let room = state
            .create_owned_room("Group fixture", vec![a, b], RoomMode::Manual)
            .unwrap();
        assert!(!review.current(&state, &keys, form, 0));
        assert!(ScheduleRetargetReview::prepare(&state, &keys, form, 0).is_err());
        state.remove_owned_member(room, a).unwrap();
        state.remove_owned_member(room, b).unwrap();
        for endpoint in [a, b] {
            for duplicate_profile in [true, false] {
                let mut alias = state.account(endpoint).unwrap().clone();
                alias.id = Id::new_v4();
                if duplicate_profile {
                    alias.remote_room = Some("other-room".into())
                } else {
                    alias.remote_profile = Some("other-profile".into())
                }
                state.add_account(alias.clone()).unwrap();
                assert!(ScheduleRetargetReview::prepare(&state, &keys, form, 0).is_err());
                state.accounts.retain(|x| x.id != alias.id);
            }
        }

        let instant = AbsoluteOnce::parse("once@2030-01-04T09:30:00+05:00").unwrap();
        let slot = instant.timestamp_ms();
        let mut one = Schedule::new_absolute_once(
            state.account(a).unwrap().clone(),
            "absolute",
            "once",
            slot - 1000,
            instant,
        )
        .unwrap();
        one.pause();
        let id = state.add_schedule(one).unwrap();
        let form = ScheduleRetargetForm {
            schedule: id,
            target: b,
        };
        let review = prepare(&state, &keys, id, b, slot - 1);
        assert!(!review.current(&state, &keys, form, slot));
        assert!(ScheduleRetargetReview::prepare(&state, &keys, form, slot).is_err());
        let (_dir, store) = store(&state);
        let baseline = std::fs::read(store.path()).unwrap();
        let approved = review.id();
        assert!(
            store
                .confirm_schedule_retarget(&mut state, &keys, review, form, slot, approved)
                .is_err()
        );
        assert_eq!(std::fs::read(store.path()).unwrap(), baseline);
        assert!(state.schedules.iter().all(|s| s.next_at_ms.is_none()));
    }
}
