//! Local calendar-rule authoring helper adapted from BotArk's frequency,
//! weekday, HH:MM and explicit timezone controls. This never schedules,
//! enables, sends or reads the host timezone; only the existing recurrence
//! field is replaced by an explicit, reviewed preview.
use super::*;
use gpui_kit::component::{
    ActiveTheme as _,
    calendar::Date as PickerDate,
    date_picker::{DatePicker, DatePickerState},
    form::{Field, Form},
    group_box::{GroupBox, GroupBoxVariants},
    select::{Select, SelectState},
    time_field::{HourCycle, TimeField, TimeFieldState, TimePrecision},
};

const FREQUENCIES: [&str; 5] = ["Daily", "Weekdays (Mon–Fri)", "Weekly", "Once", "Interval"];
const RECURRING_FREQUENCIES: [&str; 4] = ["Daily", "Weekdays (Mon–Fri)", "Weekly", "Interval"];
const INTERVAL_UNITS: [&str; 2] = ["Minutes", "Hours"];
const DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
const DAY_CODES: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

fn calendar_rule(
    frequency: Option<&str>,
    weekday: Option<&str>,
    hour: i8,
    minute: i8,
    zone: &str,
) -> conclave::Result<String> {
    if !(0..24).contains(&hour) || !(0..60).contains(&minute) {
        return Err(Error::Invalid("calendar clock (24-hour HH:MM)"));
    }
    let kind = match frequency {
        Some("Daily") => "daily".to_owned(),
        Some("Weekdays (Mon–Fri)") => "weekdays".to_owned(),
        Some("Weekly") => {
            let day = weekday
                .and_then(|day| DAYS.iter().position(|name| *name == day))
                .ok_or(Error::Invalid("choose a weekday"))?;
            format!("weekly@{}", DAY_CODES[day])
        }
        _ => return Err(Error::Invalid("choose a frequency")),
    };
    if zone.is_empty() || zone.len() > 64 || zone.trim() != zone {
        return Err(Error::Invalid("enter UTC or an exact IANA timezone"));
    }
    let prefix = format!("{kind}@{hour:02}:{minute:02}");
    if zone == "UTC" {
        let text = format!("{prefix}Z");
        conclave::schedule::CalendarRule::parse_utc(&text)?;
        Ok(text)
    } else {
        let parsed =
            conclave::schedule_zone::ZonedCalendarRule::parse(&format!("{prefix}[{zone}]"))?;
        // The scheduler pins the canonical bundled zone. Show/copy that
        // precise grammar, not a case/alias which will change on review.
        Ok(format!("{prefix}[{}]", parsed.timezone()))
    }
}

/// Exact authoring witness, including the civil inputs that may collapse
/// to the same UTC instant across a clock gap. Never persisted.
#[derive(Clone, PartialEq, Eq)]
struct OnceRulePin {
    date: jiff::civil::Date,
    clock: String,
    zone: String,
    preview: conclave::schedule_once::CivilOncePreview,
}

#[derive(Clone, PartialEq, Eq)]
struct IntervalRulePin {
    amount: String,
    unit: conclave::schedule::IntervalUnit,
    minutes: u32,
}
pub(super) struct CalendarHelper {
    id: Id,
    target: Option<(Account, Option<Id>)>,
    timing_schedule: Option<Id>,
    allow_once: bool,
    original_repeat: String,
    original_delay: String,
    frequency: Entity<SelectState<Vec<&'static str>>>,
    weekday: Entity<SelectState<Vec<&'static str>>>,
    clock: Entity<TimeFieldState>,
    once_date: Entity<DatePickerState>,
    once_clock: Entity<InputState>,
    zone: Entity<InputState>,
    interval_amount: Entity<InputState>,
    interval_unit: Entity<SelectState<Vec<&'static str>>>,
}
impl CalendarHelper {
    fn new(view: &View, w: &mut Window, cx: &mut Context<View>) -> conclave::Result<Self> {
        let target = view
            .schedule_helper_target()?
            .map(|account| (account.clone(), view.credentials.generation(account.id)));
        let timing_schedule = view.schedule_timing_edit;
        let allow_once = view.schedule_helper_once_allowed();
        let repeat = view.schedule_repeat.read(cx).value();
        let delay = view.schedule_delay.read(cx).value();
        if repeat.len() > 1024 || delay.len() > 1024 {
            return Err(Error::Limit);
        }
        let frequencies = if allow_once {
            &FREQUENCIES[..]
        } else {
            &RECURRING_FREQUENCIES[..]
        };
        let frequency = cx.new(|cx| SelectState::new(frequencies.to_vec(), None, w, cx));
        let weekday = cx.new(|cx| SelectState::new(DAYS.to_vec(), None, w, cx));
        let clock = cx.new(|cx| {
            TimeFieldState::new(w, cx)
                .precision(TimePrecision::Minute)
                .hour_cycle(HourCycle::H23)
        });
        // Date-only picker starts unselected. The calendar's display of
        // "today" uses UTC; it never supplies the chosen civil timezone.
        // A separate empty HH:MM input avoids DatePicker's default midnight.
        // Kit exposes a separate Jiff major version through PickerDate.
        // Infer that exact type from a fixed, never-selected civil anchor;
        // TimeZone itself has no FromStr or direct serde implementation.
        let picker_utc = PickerDate::Single(Some("2000-01-01".parse().map_err(|_| Error::Local)?))
            .start()
            .ok_or(Error::Local)?
            .in_tz("UTC")
            .map_err(|_| Error::Local)?
            .time_zone()
            .clone();
        let once_date = cx.new(|cx| DatePickerState::new(w, cx).time_zone(picker_utc));
        let once_clock = cx.new(|cx| InputState::new(w, cx).placeholder("HH:MM"));
        let zone = cx.new(|cx| InputState::new(w, cx).placeholder("UTC or Area/Place"));
        let interval_amount = cx.new(|cx| InputState::new(w, cx).placeholder("Whole number"));
        let interval_unit = cx.new(|cx| SelectState::new(INTERVAL_UNITS.to_vec(), None, w, cx));
        cx.observe(&interval_amount, |_, _, cx| cx.notify())
            .detach();
        cx.observe(&interval_unit, |_, _, cx| cx.notify()).detach();
        cx.observe(&frequency, |_, _, cx| cx.notify()).detach();
        cx.observe(&weekday, |_, _, cx| cx.notify()).detach();
        cx.observe(&clock, |_, _, cx| cx.notify()).detach();
        cx.observe(&once_date, |_, _, cx| cx.notify()).detach();
        cx.observe(&once_clock, |_, _, cx| cx.notify()).detach();
        cx.observe(&zone, |_, _, cx| cx.notify()).detach();
        Ok(Self {
            id: Id::new_v4(),
            target,
            timing_schedule,
            allow_once,
            original_repeat: repeat.to_string(),
            original_delay: delay.to_string(),
            frequency,
            weekday,
            clock,
            once_date,
            once_clock,
            zone,
            interval_amount,
            interval_unit,
        })
    }
    pub(super) fn route_matches(&self, view: &View) -> bool {
        if !view.schedule_helper_route_ok()
            || view.schedule_timing_edit != self.timing_schedule
            || view.schedule_helper_once_allowed() != self.allow_once
        {
            return false;
        }
        match (&self.target, view.schedule_helper_target()) {
            (None, Ok(None)) => true,
            (Some((account, generation)), Ok(Some(current))) => {
                current == account && view.credentials.generation(account.id) == *generation
            }
            _ => false,
        }
    }
    fn original_matches(&self, view: &View, cx: &App) -> bool {
        self.route_matches(view)
            && self.original_repeat == view.schedule_repeat.read(cx).value().as_ref()
            && self.original_delay == view.schedule_delay.read(cx).value().as_ref()
    }
    fn frequency(&self, cx: &App) -> Option<&'static str> {
        self.frequency.read(cx).selected_value().copied()
    }
    fn once_pin(&self, cx: &App) -> conclave::Result<OnceRulePin> {
        if !self.allow_once || self.frequency(cx) != Some("Once") {
            return Err(Error::Conflict);
        }
        let PickerDate::Single(Some(picked)) = self.once_date.read(cx).date() else {
            return Err(Error::Invalid("choose run date"));
        };
        // Only explicit civil fields cross the Kit/core Jiff boundary.
        // The pinned core TZDB resolves the user's separately chosen zone.
        let date = jiff::civil::Date::new(picked.year(), picked.month(), picked.day())
            .map_err(|_| Error::Invalid("choose run date"))?;
        let clock = self.once_clock.read(cx).value().to_string();
        let zone = self.zone.read(cx).value().to_string();
        let preview = conclave::schedule_once::resolve_civil_once(date, &clock, &zone)?;
        Ok(OnceRulePin {
            date,
            clock,
            zone,
            preview,
        })
    }
    fn interval_pin(&self, cx: &App) -> conclave::Result<IntervalRulePin> {
        use conclave::schedule::IntervalUnit;
        if self.frequency(cx) != Some("Interval") {
            return Err(Error::Conflict);
        }
        let unit = match self.interval_unit.read(cx).selected_value().copied() {
            Some("Minutes") => IntervalUnit::Minutes,
            Some("Hours") => IntervalUnit::Hours,
            _ => return Err(Error::Invalid("choose minutes or hours")),
        };
        let amount = self.interval_amount.read(cx).value().to_string();
        let minutes = conclave::schedule::interval_minutes(&amount, unit)?;
        Ok(IntervalRulePin {
            amount,
            unit,
            minutes,
        })
    }
    fn rule(&self, cx: &App) -> conclave::Result<String> {
        if self.frequency(cx) == Some("Once") {
            return Ok(self.once_pin(cx)?.preview.rule_text().to_owned());
        }
        if self.frequency(cx) == Some("Interval") {
            return Ok(self.interval_pin(cx)?.minutes.to_string());
        }
        let time = self.clock.read(cx).time();
        calendar_rule(
            self.frequency(cx),
            self.weekday.read(cx).selected_value().copied(),
            time.hour(),
            time.minute(),
            &self.zone.read(cx).value(),
        )
    }
}

impl View {
    fn schedule_helper_target(&self) -> conclave::Result<Option<&Account>> {
        let route = conclave::active_route::RouteUse::Direct;
        if let Some(id) = self.schedule_timing_edit {
            let original = self
                .data
                .schedules
                .iter()
                .find(|s| s.id == id)
                .ok_or(Error::Conflict)?;
            if !original.timing_edit_eligible() {
                return Err(Error::Conflict);
            }
            return Ok(Some(
                self.data
                    .active_account_for(&original.target, route)?
                    .account(),
            ));
        }
        self.schedule_target
            .map(|id| {
                let account = self.data.active_account(id, route)?.account();
                if !conclave::schedule::can_schedule(account) {
                    return Err(Error::Conflict);
                }
                Ok(account)
            })
            .transpose()
    }
    fn schedule_helper_once_allowed(&self) -> bool {
        self.schedule_timing_edit.is_none_or(|id| {
            self.data
                .schedules
                .iter()
                .any(|s| s.id == id && s.history.is_empty())
        })
    }
    fn schedule_helper_route_ok(&self) -> bool {
        self.selection == Selection::Schedules
            && !self.app_settings_open
            && !self.adding
            && !self.room_creating
            && !self.group_management
            && !self.vault_busy
            && self.schedule_edit.is_none()
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
            && self.install_account_dialog.is_none()
            && self.clear_account_dialog.is_none()
            && self.rename_dialog.is_none()
            && self.metadata_dialog.is_none()
    }
    pub(super) fn open_schedule_calendar(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::WindowExt as _;
        if !self.schedule_helper_route_ok()
            || self.schedule_calendar.is_some()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
        {
            return;
        }
        match CalendarHelper::new(self, w, cx) {
            Ok(helper) => {
                // Editing the recurrence is an explicit new authoring step.
                // Review must be recreated after any helper session.
                self.schedule_create_review = None;
                self.schedule_timing_review = None;
                self.schedule_calendar = Some(helper);
                self.status = "Build a calendar rule locally. Nothing is enabled.".into();
            }
            Err(e) => self.status = format!("Calendar helper not opened: {e}"),
        }
        cx.notify();
    }
    fn apply_schedule_calendar(
        &mut self,
        session: Id,
        expected: &str,
        expected_once: Option<&OnceRulePin>,
        expected_interval: Option<&IntervalRulePin>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::component::WindowExt as _;
        let result = (|| -> conclave::Result<String> {
            let helper = self.schedule_calendar.as_ref().ok_or(Error::Conflict)?;
            if helper.id != session
                || !helper.original_matches(self, cx)
                || w.has_active_dialog(cx)
                || w.has_active_sheet(cx)
            {
                return Err(Error::Conflict);
            }
            let fresh_once = if helper.frequency(cx) == Some("Once") {
                Some(helper.once_pin(cx)?)
            } else {
                None
            };
            let fresh_interval = if helper.frequency(cx) == Some("Interval") {
                Some(helper.interval_pin(cx)?)
            } else {
                None
            };
            let fresh = helper.rule(cx)?;
            if fresh != expected
                || fresh_once.as_ref() != expected_once
                || fresh_interval.as_ref() != expected_interval
            {
                return Err(Error::Conflict);
            }
            Ok(fresh)
        })();
        self.status = match result {
            Ok(rule) => {
                self.schedule_calendar = None;
                self.schedule_create_review = None;
                self.schedule_timing_review = None;
                self.schedule_repeat
                    .update(cx, |input, cx| input.set_value(rule, w, cx));
                "Calendar rule copied into recurrence text. Review exact target, prompt and next UTC slot separately.".into()
            }
            Err(e) => format!("Rule not copied: {e}. Cancel or review the current helper again."),
        };
        cx.notify();
    }
    fn cancel_schedule_calendar(&mut self, session: Id, cx: &mut Context<Self>) {
        if self
            .schedule_calendar
            .as_ref()
            .is_some_and(|helper| helper.id == session)
        {
            self.schedule_calendar = None;
            self.status = "Calendar helper closed; recurrence text unchanged.".into();
            cx.notify();
        }
    }
    pub(super) fn schedule_calendar_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(helper) = self.schedule_calendar.as_ref() else {
            return h_flex()
                .child(
                    Button::new("schedule-calendar-open")
                        .small()
                        .ghost()
                        .label("Calendar rule helper")
                        .disabled(!self.schedule_helper_route_ok())
                        .on_click(cx.listener(|this, _, w, cx| this.open_schedule_calendar(w, cx))),
                )
                .into_any_element();
        };
        let session = helper.id;
        let matches = helper.original_matches(self, cx);
        let once = helper.frequency(cx) == Some("Once");
        let interval = helper.frequency(cx) == Some("Interval");
        let interval_expected = if interval {
            helper.interval_pin(cx).ok()
        } else {
            None
        };
        let once_expected = if once { helper.once_pin(cx).ok() } else { None };
        let rule = helper.rule(cx);
        let expected = rule.as_ref().cloned().unwrap_or_default();
        let error = rule.as_ref().err().map(ToString::to_string);
        let muted = cx.theme().muted_foreground;
        GroupBox::new().outline().flex_shrink_0().title(if once{"One-time calendar rule"}else if interval{"Relative interval"}else{"Calendar recurrence"}).child(
            v_flex().id("schedule-calendar-helper").gap_2()
                .child(div().text_xs().text_color(muted).child("Choose timing. The helper changes only the recurrence field; it does not enable a schedule."))
                .child(Form::new().columns(if helper.frequency(cx)==Some("Weekly"){3}else{2})
                    .child(Field::new().label("Frequency").required(true)
                        .child(Select::new(&helper.frequency).id("schedule-calendar-frequency").placeholder("Choose frequency")
                            .accessibility_label("Calendar frequency").accessibility_id("conclave.schedule.calendar.frequency").w_full()))
                    .when(helper.frequency(cx)==Some("Weekly"),|form|form.child(Field::new().label("Day of week").required(true)
                        .child(Select::new(&helper.weekday).id("schedule-calendar-weekday").placeholder("Choose day")
                            .accessibility_label("Day of week").accessibility_id("conclave.schedule.calendar.weekday").w_full())))
                    .when(!once&&!interval,|form|form.child(Field::new().label("Time (24-hour)").required(true).child(
                        div().id("schedule-calendar-clock").child(TimeField::new(&helper.clock)).test_support())))
                    .when(once,|form|form.child(Field::new().label("Run date").required(true).child(
                        div().id("schedule-calendar-once-date").child(DatePicker::new(&helper.once_date)
                            .placeholder("Choose date").accessibility_label("Run date").accessibility_id("conclave.schedule.once.date").w_full()).test_support()))))
                .when(interval,|p|p.child(Form::new().columns(2)
                    .child(Field::new().label("Every").required(true).child(
                        div().id("schedule-interval-amount").child(Input::new(&helper.interval_amount)
                            .aria_label("Whole interval amount").accessibility_id("conclave.schedule.interval.amount")).test_support()))
                    .child(Field::new().label("Interval unit").required(true).child(
                        Select::new(&helper.interval_unit).id("schedule-interval-unit").placeholder("Choose unit")
                            .accessibility_label("Interval unit").accessibility_id("conclave.schedule.interval.unit").w_full()))))
                .when(!interval,|p|p.child(Form::new().columns(if once{2}else{1})
                    .when(once,|form|form.child(Field::new().label("Time (HH:MM)").required(true).child(
                        div().id("schedule-calendar-once-clock").child(Input::new(&helper.once_clock)
                            .aria_label("Explicit once time HH:MM").accessibility_id("conclave.schedule.once.clock")).test_support())))
                    .child(Field::new().label("Timezone").required(true).child(
                    div().id("schedule-calendar-zone").child(Input::new(&helper.zone)
                        .aria_label("Explicit UTC or IANA zone").accessibility_id("conclave.schedule.calendar.zone")).test_support()))))
                .child(div().text_xs().text_color(muted).child(if once{"Choose date, enter HH:MM and an explicit UTC/IANA zone. The exact UTC instant is fixed after review; no system timezone is inferred."}else if interval{"Relative repeat period: first delay remains unchanged. No timezone or epoch alignment. Review the exact first UTC slot before enabling."}else{"UTC uses Z; an IANA zone uses the bundled timezone database. No system timezone is inferred."}))
                .when_some(once_expected.as_ref(),|p,pin|{
                    use conclave::schedule_once::CivilOnceResolution;
                    let resolution=match pin.preview.resolution(){
                        CivilOnceResolution::Exact=>"Exact civil minute",
                        CivilOnceResolution::FirstFoldOccurrence=>"Clock rollback: first occurrence",
                        CivilOnceResolution::GapEndTransition=>"Nonexistent time: exact gap-end transition",
                    };
                    p.child(div().text_xs().text_color(muted).child({let label=format!("{} (tzdb {}) · {resolution}",pin.preview.timezone(),pin.preview.tzdb_version());label.clone().test_text(label)}))
                })
                .when_some(rule.ok(),|p,rule|p.child(v_flex().id("schedule-calendar-preview").gap_1()
                    .child(div().text_xs().text_color(muted).child(if once{"Exact one-time UTC rule to copy"}else{"Exact recurrence to copy"}))
                    .child(div().text_sm().child(rule.clone().test_text(rule))).test_support()))
                .when_some(error,|p,error|p.child(div().text_xs().child(format!("Calendar rule not ready: {error}"))))
                .when(!matches,|p|p.child(div().text_xs().child("The original delay, recurrence or target changed. Cancel and reopen; nothing will be overwritten.")))
                .child(h_flex().gap_2().child(Button::new("schedule-calendar-apply")
                    .label(if interval{"Use repeat minutes"}else if helper.original_repeat.is_empty(){"Use calendar rule"}else{"Replace recurrence field"})
                    .disabled(expected.is_empty()||!matches)
                    .on_click(cx.listener(move|this,_,w,cx|this.apply_schedule_calendar(session,&expected,once_expected.as_ref(),interval_expected.as_ref(),w,cx))))
                    .child(Button::new("schedule-calendar-cancel").label("Cancel").on_click(cx.listener(move|this,_,_,cx|this.cancel_schedule_calendar(session,cx)))))
                .test_support()
        ).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn exact_rules_and_explicit_zone() {
        assert_eq!(
            calendar_rule(Some("Daily"), None, 9, 30, "UTC").unwrap(),
            "daily@09:30Z"
        );
        assert_eq!(
            calendar_rule(Some("Weekdays (Mon–Fri)"), None, 0, 5, "Europe/Berlin").unwrap(),
            "weekdays@00:05[Europe/Berlin]"
        );
        assert_eq!(
            calendar_rule(Some("Weekly"), Some("Friday"), 23, 59, "america/new_york").unwrap(),
            "weekly@fri@23:59[America/New_York]"
        );
        for zone in [
            "",
            "Local",
            " UTC",
            "../../etc/passwd",
            "25:00",
            "Europe/Berlin]",
        ] {
            assert!(
                calendar_rule(Some("Daily"), None, 9, 30, zone).is_err(),
                "{zone}"
            );
        }
        assert!(calendar_rule(None, None, 9, 30, "UTC").is_err());
        assert!(calendar_rule(Some("Weekly"), None, 9, 30, "UTC").is_err());
        assert!(calendar_rule(Some("Daily"), None, 24, 0, "UTC").is_err());
    }

    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    #[::core::prelude::v1::test]
    fn native_calendar_helper_review_and_no_overwrite() {
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                for (width, height) in [(1440., 900.), (1024., 768.)] {
                    exercise_native_helper(width, height);
                }
            })
            .unwrap()
            .join()
            .unwrap();
    }

    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    fn exercise_native_helper(width: f32, height: f32) {
        use gpui_kit::{base::test_support::texts, component::IndexPath, test::TestWindowExt};
        use std::{cell::RefCell, rc::Rc};
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("schedule-helper.json"))
            .lock()
            .unwrap();
        let mut data = Snapshot::default();
        let mut ids = Vec::new();
        for suffix in ["one", "two"] {
            let mut a =
                Account::new(suffix, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("helper-profile-{suffix}"));
            a.remote_room = Some(format!("helper-room-{suffix}"));
            ids.push(a.id);
            data.add_account(a).unwrap();
        }
        let first = ids[0];
        let second = ids[1];
        store.save(&data).unwrap();
        let baseline = std::fs::read(store.path()).unwrap();
        let cell = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = cell.clone();
        let mut cx = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(gpui_kit::init);
        let opening = cx.update(move |cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: size(px(width), px(height)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |w, cx| {
                    let v = cx.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        cx.run_until_parked();
        let handle = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = cell.borrow_mut().take().unwrap();
        let cron = "cron@0 9 * * MON-FRI[Europe/Berlin]";
        let choose = |w: &mut Window, id: &'static str, row: usize, cx: &mut App| {
            w.click(id, cx);
            w.render_frame(cx);
            w.click(
                SharedString::from(format!("list-item-{}", IndexPath::new(row))),
                cx,
            );
            w.render_frame(cx);
        };
        let clock = |w: &mut Window, cx: &mut App| {
            w.click("hour", cx);
            w.press("0", cx);
            w.press("9", cx);
            w.click("minute", cx);
            w.press("3", cx);
            w.press("0", cx);
            w.render_frame(cx);
        };
        let zone = |w: &mut Window, value: &str, cx: &mut App| {
            w.click("schedule-calendar-zone", cx);
            w.press("ctrl-a", cx);
            w.input(value, cx);
            w.render_frame(cx);
        };
        let preview = |w: &Window, exact: &str| {
            assert!(w.find("schedule-calendar-preview").visible());
            assert!(
                texts(w).iter().any(|t| t.visible() && t.text() == exact),
                "missing {exact}"
            );
        };
        cx.update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.navigate(Selection::Schedules, w, cx);
                v.schedule_name
                    .update(cx, |i, cx| i.set_value("Fixture calendar", w, cx));
                v.schedule_prompt
                    .update(cx, |i, cx| i.set_value("Synthetic local review", w, cx));
                v.schedule_repeat
                    .update(cx, |i, cx| i.set_value(cron, w, cx));
                cx.notify();
            });
            w.render_frame(cx);
            w.click(SharedString::from(format!("schedule-target-{first}")), cx);
            w.click("schedule-calendar-open", cx);
            w.render_frame(cx);
            assert!(w.find("schedule-calendar-helper").visible());
            for control in [
                "schedule-calendar-helper",
                "schedule-calendar-frequency",
                "schedule-calendar-clock",
                "schedule-calendar-zone",
                "schedule-calendar-apply",
            ] {
                let e = w.find(control);
                println!(
                    "calendar {width}x{height} {control}: visible={} bounds={:?}",
                    e.visible(),
                    e.bounds()
                );
            }
            assert_eq!(w.find("schedule-calendar-apply").disabled(), Some(true));
            assert_eq!(w.find("review-schedule-create").disabled(), Some(true));
            choose(w, "schedule-calendar-frequency", 0, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(
                view.read(cx)
                    .schedule_calendar
                    .as_ref()
                    .unwrap()
                    .frequency(cx),
                Some("Daily")
            );

            clock(w, cx);
            zone(w, "Local", cx);
            assert_eq!(w.find("schedule-calendar-apply").disabled(), Some(true));
            zone(w, "UTC", cx);
            let helper = view.read(cx).schedule_calendar.as_ref().unwrap();
            assert_eq!(helper.clock.read(cx).time().hour(), 9);
            assert_eq!(helper.clock.read(cx).time().minute(), 30);
            assert_eq!(helper.zone.read(cx).value().as_ref(), "UTC");
            assert_eq!(helper.rule(cx).unwrap(), "daily@09:30Z");
            preview(w, "daily@09:30Z");
            assert_ne!(w.find("schedule-calendar-apply").disabled(), Some(true));
            assert_eq!(
                view.read(cx).schedule_repeat.read(cx).value().as_ref(),
                cron
            );
            w.click("schedule-calendar-cancel", cx);
            w.render_frame(cx);
            assert!(view.read(cx).schedule_calendar.is_none());
            assert_eq!(
                view.read(cx).schedule_repeat.read(cx).value().as_ref(),
                cron
            );
            assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
            w.click("schedule-calendar-open", cx);
            choose(w, "schedule-calendar-frequency", 2, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(
                view.read(cx)
                    .schedule_calendar
                    .as_ref()
                    .unwrap()
                    .frequency(cx),
                Some("Weekly")
            );

            assert_eq!(w.find("schedule-calendar-apply").disabled(), Some(true));
            choose(w, "schedule-calendar-weekday", 4, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(
                view.read(cx)
                    .schedule_calendar
                    .as_ref()
                    .unwrap()
                    .weekday
                    .read(cx)
                    .selected_value()
                    .copied(),
                Some("Friday")
            );

            clock(w, cx);
            zone(w, "america/new_york", cx);
            let helper = view.read(cx).schedule_calendar.as_ref().unwrap();
            assert_eq!(helper.clock.read(cx).time().hour(), 9);
            assert_eq!(helper.clock.read(cx).time().minute(), 30);
            assert_eq!(helper.zone.read(cx).value().as_ref(), "america/new_york");
            assert_eq!(
                helper.rule(cx).unwrap(),
                "weekly@fri@09:30[America/New_York]"
            );
            preview(w, "weekly@fri@09:30[America/New_York]");
            w.click("schedule-calendar-apply", cx);
            w.render_frame(cx);
            let v = view.read(cx);
            assert!(v.schedule_calendar.is_none() && v.schedule_create_review.is_none());
            assert_eq!(
                v.schedule_repeat.read(cx).value().as_ref(),
                "weekly@fri@09:30[America/New_York]"
            );
            assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
            assert!(v.data.schedules.is_empty());
            w.click("review-schedule-create", cx);
            w.render_frame(cx);
            let v = view.read(cx);
            let review = v.schedule_create_review.as_ref().unwrap();
            let rule = conclave::schedule_zone::ZonedCalendarRule::parse(
                "weekly@fri@09:30[America/New_York]",
            )
            .unwrap();
            assert_eq!(review.candidate().zoned_calendar.as_ref(), Some(&rule));
            assert!(review.candidate().next_at_ms.unwrap() > conclave::now_ms());
            assert_ne!(w.find("enable-schedule").disabled(), Some(true));
            w.click("cancel-schedule-create", cx);
            w.click("schedule-calendar-open", cx);
            choose(w, "schedule-calendar-frequency", 1, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(
                view.read(cx)
                    .schedule_calendar
                    .as_ref()
                    .unwrap()
                    .frequency(cx),
                Some("Weekdays (Mon–Fri)")
            );

            clock(w, cx);
            zone(w, "UTC", cx);
            let helper = view.read(cx).schedule_calendar.as_ref().unwrap();
            assert_eq!(helper.clock.read(cx).time().hour(), 9);
            assert_eq!(helper.clock.read(cx).time().minute(), 30);
            assert_eq!(helper.zone.read(cx).value().as_ref(), "UTC");
            assert_eq!(helper.rule(cx).unwrap(), "weekdays@09:30Z");
            preview(w, "weekdays@09:30Z");
            view.update(cx, |v, cx| {
                let helper = v.schedule_calendar.as_ref().unwrap();
                let id = helper.id;
                let expected = helper.rule(cx).unwrap();
                v.schedule_repeat.update(cx, |i, cx| {
                    i.set_value("once@2027-01-04T09:30:00+05:00", w, cx)
                });
                // Stale callback must not overwrite the later manual grammar.
                v.apply_schedule_calendar(id, &expected, None, None, w, cx);
                v.preview_schedule_create(w, cx);
                assert!(v.schedule_create_review.is_none());
                assert_eq!(
                    v.schedule_repeat.read(cx).value().as_ref(),
                    "once@2027-01-04T09:30:00+05:00"
                );
            });
            w.render_frame(cx);
            assert_eq!(w.find("schedule-calendar-apply").disabled(), Some(true));
            w.click("schedule-calendar-cancel", cx);
            w.click("schedule-calendar-open", cx);
            let second_target = SharedString::from(format!("schedule-target-{second}"));
            w.render_frame(cx);
            // A partly clipped second row can be registered as visible while
            // its center is outside the conditional one-row scroll area.
            w.scroll(
                "schedule-targets",
                ScrollDelta::Pixels(point(px(0.), px(-80.))),
                cx,
            );
            w.render_frame(cx);
            assert!(w.find(second_target.clone()).visible());
            w.click(second_target, cx);
            w.render_frame(cx);
            let v = view.read(cx);
            assert!(v.schedule_calendar.is_none() && v.schedule_create_review.is_none());
            assert_eq!(
                v.schedule_repeat.read(cx).value().as_ref(),
                "once@2027-01-04T09:30:00+05:00"
            );
            assert!(v.data.schedules.is_empty() && v.busy.is_empty() && v.credentials.is_empty());
            assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
        })
        .unwrap();
        cx.update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.schedule_delay
                    .update(cx, |i, cx| i.set_value("17", w, cx));
            });
            w.render_frame(cx);
            w.click("schedule-calendar-open", cx);
            choose(w, "schedule-calendar-frequency", 4, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let helper = view.read(cx).schedule_calendar.as_ref().unwrap();
            assert_eq!(helper.frequency(cx), Some("Interval"));
            assert!(helper.interval_amount.read(cx).value().is_empty());
            assert!(helper.interval_unit.read(cx).selected_value().is_none());
            assert_eq!(w.find("schedule-calendar-apply").disabled(), Some(true));
            assert!(w.try_find("schedule-calendar-zone").is_none());
            assert!(w.try_find("schedule-calendar-clock").is_none());
            w.click("schedule-interval-amount", cx);
            w.input("8761", cx);
            w.render_frame(cx);
            assert_eq!(w.find("schedule-calendar-apply").disabled(), Some(true));
            choose(w, "schedule-interval-unit", 1, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(
                view.read(cx)
                    .schedule_calendar
                    .as_ref()
                    .unwrap()
                    .interval_unit
                    .read(cx)
                    .selected_value()
                    .copied(),
                Some("Hours")
            );
            assert_eq!(w.find("schedule-calendar-apply").disabled(), Some(true));
            w.click("schedule-interval-amount", cx);
            w.press("ctrl-a", cx);
            w.input("01", cx);
            w.render_frame(cx);
            preview(w, "60");
            let h = view.read(cx).schedule_calendar.as_ref().unwrap();
            let session = h.id;
            let pin = h.interval_pin(cx).unwrap();
            w.click("schedule-interval-amount", cx);
            w.press("ctrl-a", cx);
            w.input("1", cx);
            w.render_frame(cx);
            // Same canonical period, different raw amount: old Apply rejected.
            view.update(cx, |v, cx| {
                v.apply_schedule_calendar(session, "60", None, Some(&pin), w, cx)
            });
            assert_eq!(
                view.read(cx).schedule_repeat.read(cx).value().as_ref(),
                "once@2027-01-04T09:30:00+05:00"
            );
            let pin = view
                .read(cx)
                .schedule_calendar
                .as_ref()
                .unwrap()
                .interval_pin(cx)
                .unwrap();
            view.update(cx, |v, cx| {
                v.schedule_delay
                    .update(cx, |i, cx| i.set_value("18", w, cx));
                v.apply_schedule_calendar(session, "60", None, Some(&pin), w, cx);
            });
            w.render_frame(cx);
            assert_eq!(w.find("schedule-calendar-apply").disabled(), Some(true));
            assert_eq!(
                view.read(cx).schedule_repeat.read(cx).value().as_ref(),
                "once@2027-01-04T09:30:00+05:00"
            );
            assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
            w.click("schedule-calendar-cancel", cx);
            w.render_frame(cx);
            w.click("schedule-calendar-open", cx);
            choose(w, "schedule-calendar-frequency", 4, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click("schedule-interval-amount", cx);
            w.input("60", cx);
            choose(w, "schedule-interval-unit", 0, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            preview(w, "60");
            w.click("schedule-calendar-apply", cx);
            w.render_frame(cx);
            let v = view.read(cx);
            assert!(v.schedule_calendar.is_none() && v.schedule_create_review.is_none());
            assert_eq!(v.schedule_repeat.read(cx).value().as_ref(), "60");
            assert_eq!(v.schedule_delay.read(cx).value().as_ref(), "18");
            assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
            w.click("review-schedule-create", cx);
            w.render_frame(cx);
            let v = view.read(cx);
            let candidate = v.schedule_create_review.as_ref().unwrap().candidate();
            assert_eq!(candidate.repeat_minutes, Some(60));
            assert_eq!(candidate.target.id, second);
            assert!(v.data.schedules.is_empty() && v.busy.is_empty() && v.credentials.is_empty());
            assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
        })
        .unwrap();
        println!(
            "Native calendar helper {width}x{height}: real Select and HH:MM keyboard, canonical explicit zone, cancel/stale/target gates, existing review only, no enable/send"
        );
    }

    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    #[::core::prelude::v1::test]
    fn native_calendar_helper_timing_edit_exact_review() {
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                for (width, height) in [(1440., 900.), (1024., 768.)] {
                    exercise_timing_helper(width, height);
                }
            })
            .unwrap()
            .join()
            .unwrap();
    }

    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    fn exercise_timing_helper(width: f32, height: f32) {
        use gpui_kit::{base::test_support::texts, component::IndexPath, test::TestWindowExt};
        use std::{cell::RefCell, rc::Rc};
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("schedule-helper.json"))
            .lock()
            .unwrap();
        let mut data = Snapshot::default();
        let mut ids = Vec::new();
        for suffix in ["one", "two"] {
            let mut a =
                Account::new(suffix, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("helper-profile-{suffix}"));
            a.remote_room = Some(format!("helper-room-{suffix}"));
            ids.push(a.id);
            data.add_account(a).unwrap();
        }
        let first = ids[0];
        let second = ids[1];
        let mut original = conclave::schedule::Schedule::new(
            data.accounts
                .iter()
                .find(|a| a.id == first)
                .unwrap()
                .clone(),
            "Paused fixture",
            "Exact pinned prompt",
            conclave::now_ms(),
            1440,
            Some(60),
        )
        .unwrap();
        original.pause();
        let sid = data.add_schedule(original.clone()).unwrap();
        store.save(&data).unwrap();
        let baseline = std::fs::read(store.path()).unwrap();
        let cell = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = cell.clone();
        let mut cx = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(gpui_kit::init);
        let opening = cx.update(move |cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: size(px(width), px(height)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |w, cx| {
                    let v = cx.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        cx.run_until_parked();
        let handle = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = cell.borrow_mut().take().unwrap();
        let timing_button = SharedString::from(format!("timing-local-schedule-{sid}"));
        // Kit's pointer click targets the full element center even when
        // the schedule card is partially clipped by the list viewport.
        // Reveal the center using the actual list scroll owner before
        // both initial entry and re-entry with the cleared creation form.
        let click_timing = |w: &mut Window, cx: &mut App| {
            w.render_frame(cx);
            for _ in 0..12 {
                let scroll = w.find("schedule-list").bounds();
                let target = w.find(timing_button.clone());
                let center = target.bounds().center();
                if target.visible()
                    && target.disabled() != Some(true)
                    && center.x >= px(2.)
                    && center.x <= w.viewport_size().width - px(2.)
                    && center.y >= scroll.origin.y + px(2.)
                    && center.y <= scroll.origin.y + scroll.size.height - px(2.)
                    && center.y >= px(2.)
                    && center.y <= w.viewport_size().height - px(2.)
                {
                    w.click(timing_button.clone(), cx);
                    w.render_frame(cx);
                    return;
                }
                assert!(
                    scroll.size.height > px(4.),
                    "schedule list has no clickable viewport: {scroll:?}"
                );
                w.scroll(
                    "schedule-list",
                    ScrollDelta::Pixels(point(px(0.), scroll.center().y - center.y)),
                    cx,
                );
                w.render_frame(cx);
            }
            panic!(
                "timing control not reachable at {width}x{height}: target {:?}, list {:?}",
                w.find(timing_button.clone()).bounds(),
                w.find("schedule-list").bounds()
            );
        };
        let day = ((conclave::now_ms() / 86_400_000 + 5) % 7) as usize;
        let exact = format!("weekly@{}@09:30[America/New_York]", DAY_CODES[day]);
        let choose = |w: &mut Window, id: &'static str, row: usize, cx: &mut App| {
            w.click(id, cx);
            w.render_frame(cx);
            w.click(
                SharedString::from(format!("list-item-{}", IndexPath::new(row))),
                cx,
            );
            w.render_frame(cx);
        };
        let clock = |w: &mut Window, cx: &mut App| {
            w.click("hour", cx);
            w.press("0", cx);
            w.press("9", cx);
            w.click("minute", cx);
            w.press("3", cx);
            w.press("0", cx);
            w.render_frame(cx);
        };
        let zone = |w: &mut Window, value: &str, cx: &mut App| {
            w.click("schedule-calendar-zone", cx);
            w.press("ctrl-a", cx);
            w.input(value, cx);
            w.render_frame(cx);
        };
        let preview = |w: &Window, exact: &str| {
            assert!(w.find("schedule-calendar-preview").visible());
            assert!(
                texts(w).iter().any(|t| t.visible() && t.text() == exact),
                "missing {exact}"
            );
        };
        // Another account is selected for new schedules. Timing changes must
        // use the paused schedule's exact original account, not that selector.
        cx.update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| v.navigate(Selection::Schedules, w, cx));
            w.render_frame(cx);
            w.click(SharedString::from(format!("schedule-target-{second}")), cx);
            click_timing(w, cx);
            assert_eq!(view.read(cx).schedule_target, Some(second));
            assert_eq!(view.read(cx).schedule_timing_edit, Some(sid));
            assert!(w.try_find("review-schedule-create").is_none());
            w.click("schedule-calendar-open", cx);
            w.render_frame(cx);
            let helper = view.read(cx).schedule_calendar.as_ref().unwrap();
            assert_eq!(helper.timing_schedule, Some(sid));
            assert_eq!(helper.target.as_ref().unwrap().0.id, first);
            assert_eq!(w.find("review-schedule-timing").disabled(), Some(true));
            // Canceling this helper must preserve the original paused schedule.
            w.click("schedule-calendar-cancel", cx);
            w.render_frame(cx);
            assert_eq!(view.read(cx).data.schedules[0], original);
            assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
            w.click("schedule-calendar-open", cx);
            choose(w, "schedule-calendar-frequency", 2, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            choose(w, "schedule-calendar-weekday", day, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            clock(w, cx);
            zone(w, "America/New_York", cx);
            preview(w, &exact);
            let h = view.read(cx).schedule_calendar.as_ref().unwrap();
            assert_eq!(h.rule(cx).unwrap(), exact);
            let stale_session = h.id;
            // Leaving the route closes both the helper and timing edit.
            w.click("workspace", cx);
            w.render_frame(cx);
            let v = view.read(cx);
            assert!(
                v.schedule_calendar.is_none()
                    && v.schedule_timing_edit.is_none()
                    && v.schedule_timing_review.is_none()
            );
            assert_eq!(v.data.schedules[0], original);
            assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
            view.update(cx, |v, cx| {
                v.navigate(Selection::Schedules, w, cx);
                v.apply_schedule_calendar(stale_session, &exact, None, None, w, cx);
                assert!(v.schedule_repeat.read(cx).value().is_empty());
            });
            w.render_frame(cx);
            click_timing(w, cx);
            assert_eq!(view.read(cx).schedule_timing_edit, Some(sid));
            assert!(w.try_find("review-schedule-create").is_none());
            w.click("schedule-calendar-open", cx);
            w.render_frame(cx);
            let helper = view.read(cx).schedule_calendar.as_ref().unwrap();
            assert_eq!(helper.timing_schedule, Some(sid));
            assert_eq!(helper.target.as_ref().unwrap().0.id, first);
            choose(w, "schedule-calendar-frequency", 2, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            choose(w, "schedule-calendar-weekday", day, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            clock(w, cx);
            zone(w, "America/New_York", cx);
            preview(w, &exact);
            w.click("schedule-calendar-apply", cx);
            w.render_frame(cx);
            let v = view.read(cx);
            assert_eq!(v.schedule_repeat.read(cx).value().as_ref(), exact);
            assert_eq!(v.schedule_timing_edit, Some(sid));
            assert!(v.schedule_timing_review.is_none() && v.schedule_calendar.is_none());
            assert_eq!(v.data.schedules[0], original);
            assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
            w.click("review-schedule-timing", cx);
            w.render_frame(cx);
            let v = view.read(cx);
            let replacement = v
                .schedule_timing_review
                .as_ref()
                .unwrap()
                .candidate()
                .clone();
            assert_eq!(replacement.id, sid);
            assert_eq!(replacement.target, original.target);
            assert_eq!(replacement.name, original.name);
            assert_eq!(replacement.prompt, original.prompt);
            assert_eq!(
                replacement.zoned_calendar.as_ref(),
                Some(&conclave::schedule_zone::ZonedCalendarRule::parse(&exact).unwrap())
            );
            assert!(replacement.next_at_ms.unwrap() > conclave::now_ms() + 86_400_000);
            assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
            assert_eq!(v.data.schedules[0], original);
            assert_ne!(w.find("confirm-schedule-timing").disabled(), Some(true));
            w.click("confirm-schedule-timing", cx);
            w.render_frame(cx);
            let v = view.read(cx);
            assert_eq!(v.data.schedules[0], replacement);
            assert_eq!(v.store.load().unwrap().schedules[0], replacement);
            assert!(
                v.schedule_calendar.is_none()
                    && v.schedule_timing_edit.is_none()
                    && v.schedule_timing_review.is_none()
            );
            assert!(
                v.busy.is_empty()
                    && v.credentials.is_empty()
                    && v.data.messages(first).is_empty()
                    && v.data.messages(second).is_empty()
            );
        })
        .unwrap();
        println!(
            "Native calendar timing edit {width}x{height}: original account despite different creation target; explicit helper cancellation/navigation and reviewed replacement only; no network"
        );
    }
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    #[::core::prelude::v1::test]
    fn native_once_civil_helper_explicit_date_time_zone_and_exact_copy() {
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                for (width, height) in [(1440., 900.), (1024., 768.)] {
                    exercise_native_once(width, height);
                }
            })
            .unwrap()
            .join()
            .unwrap();
    }

    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    fn exercise_native_once(width: f32, height: f32) {
        use gpui_kit::{base::test_support::texts, component::IndexPath, test::TestWindowExt};
        use std::{cell::RefCell, rc::Rc};
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("once-helper.json"))
            .lock()
            .unwrap();
        let mut data = Snapshot::default();
        let mut account = Account::new(
            "Fixture Dot",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.remote_profile = Some("once-fixture-profile".into());
        account.remote_room = Some("once-fixture-room".into());
        let aid = account.id;
        data.add_account(account.clone()).unwrap();
        // Previously used recurring schedule remains paused; helper must
        // never offer Once in its timing editor.
        let now = conclave::now_ms();
        let schedule = conclave::schedule::Schedule::new(
            account,
            "Historical",
            "Fixture",
            now - 600_000,
            1,
            Some(5),
        )
        .unwrap();
        let sid = data.add_schedule(schedule).unwrap();
        store.save(&data).unwrap();
        assert!(
            store
                .claim_due(&mut data, sid, now - 180_000, false, true)
                .unwrap()
                .is_none()
        );
        data.pause_schedule(sid).unwrap();
        store.save(&data).unwrap();
        let baseline = std::fs::read(store.path()).unwrap();
        let today = jiff::tz::TimeZone::UTC
            .to_datetime(jiff::Timestamp::from_millisecond(now as i64).unwrap())
            .date();
        let first = today.last_of_month().tomorrow().unwrap();
        let date = jiff::civil::Date::new(first.year(), first.month(), 15).unwrap();
        let week_index = (first.weekday().to_sunday_zero_offset() as usize + 14) / 7;
        let day_id = SharedString::from(format!("calendar-{date}-0-{week_index}"));
        let expected =
            conclave::schedule_once::resolve_civil_once(date, "09:30", "Europe/Berlin").unwrap();
        assert!(expected.instant().timestamp_ms() > now);
        let cell = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = cell.clone();
        let mut cx = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(gpui_kit::init);
        let opening = cx.update(move |cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: size(px(width), px(height)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |w, cx| {
                    let view = cx.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(view.clone());
                    view
                },
            )
        });
        cx.run_until_parked();
        let handle = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = cell.borrow_mut().take().unwrap();
        let choose_once = |w: &mut Window, cx: &mut App| {
            w.click("schedule-calendar-frequency", cx);
            w.render_frame(cx);
            w.click(
                SharedString::from(format!("list-item-{}", IndexPath::new(3))),
                cx,
            );
            w.render_frame(cx);
        };
        let enter = |w: &mut Window, id: &str, value: &str, cx: &mut App| {
            w.click(SharedString::from(id.to_owned()), cx);
            w.press("ctrl-a", cx);
            w.input(value, cx);
            w.render_frame(cx);
        };
        cx.update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.navigate(Selection::Schedules, w, cx);
                v.schedule_name
                    .update(cx, |i, cx| i.set_value("Civil once fixture", w, cx));
                v.schedule_prompt
                    .update(cx, |i, cx| i.set_value("Synthetic prompt", w, cx));
                v.schedule_repeat
                    .update(cx, |i, cx| i.set_value("daily@09:00Z", w, cx));
                cx.notify();
            });
            w.render_frame(cx);
            w.click(SharedString::from(format!("schedule-target-{aid}")), cx);
            w.click("schedule-calendar-open", cx);
            choose_once(w, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let helper = view.read(cx).schedule_calendar.as_ref().unwrap();
            assert_eq!(helper.frequency(cx), Some("Once"));
            assert_eq!(helper.once_date.read(cx).date(), PickerDate::Single(None));
            assert!(helper.once_clock.read(cx).value().is_empty());
            assert!(helper.zone.read(cx).value().is_empty());
            assert_eq!(w.find("schedule-calendar-apply").disabled(), Some(true));
            w.click("schedule-calendar-once-date", cx);
            w.render_frame(cx);
            assert!(w.find("calendar-next").visible());
            w.click("calendar-next", cx);
            w.render_frame(cx);
            let day = w.find(day_id.clone());
            let center = day.bounds().center();
            let viewport = w.viewport_size();
            assert!(
                day.visible()
                    && day.disabled() != Some(true)
                    && center.x >= px(0.)
                    && center.x < viewport.width
                    && center.y >= px(0.)
                    && center.y < viewport.height,
                "calendar day is not clickable at {width}x{height}: bounds {:?}, viewport {viewport:?}",
                day.bounds()
            );
            w.click(day_id.clone(), cx);
            // CalendarState emits Selected to DatePickerState through
            // subscribe_in. GPUI drains that effect only after this outer
            // update returns, not merely when another frame is painted.
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let PickerDate::Single(Some(picked)) = view
                .read(cx)
                .schedule_calendar
                .as_ref()
                .unwrap()
                .once_date
                .read(cx)
                .date()
            else {
                panic!("explicit civil date not selected after event delivery at {width}x{height}");
            };
            assert_eq!(
                (picked.year(), picked.month(), picked.day()),
                (date.year(), date.month(), date.day())
            );
            assert_eq!(w.find("schedule-calendar-apply").disabled(), Some(true));
            enter(w, "schedule-calendar-once-clock", "09:30", cx);
            assert_eq!(w.find("schedule-calendar-apply").disabled(), Some(true));
            enter(w, "schedule-calendar-zone", "Local", cx);
            assert_eq!(w.find("schedule-calendar-apply").disabled(), Some(true));
            enter(w, "schedule-calendar-zone", "Europe/Berlin", cx);
            let helper = view.read(cx).schedule_calendar.as_ref().unwrap();
            let session = helper.id;
            let pin = helper.once_pin(cx).unwrap();
            assert_eq!(pin.preview, expected);
            assert!(texts(w).iter().any(|t| t.text() == expected.rule_text()));
            assert!(
                texts(w)
                    .iter()
                    .any(|t| t.text().contains("Europe/Berlin (tzdb"))
            );
            assert_ne!(w.find("schedule-calendar-apply").disabled(), Some(true));
            // Same UTC result but a changed explicit zone spelling is not
            // the same authoring witness; a stale Apply must do nothing.
            enter(w, "schedule-calendar-zone", "europe/berlin", cx);
            view.update(cx, |v, cx| {
                v.apply_schedule_calendar(session, expected.rule_text(), Some(&pin), None, w, cx)
            });
            assert_eq!(
                view.read(cx).schedule_repeat.read(cx).value().as_ref(),
                "daily@09:00Z"
            );
            assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
            w.render_frame(cx);
            w.click("schedule-calendar-apply", cx);
            w.render_frame(cx);
            assert_eq!(
                view.read(cx).schedule_repeat.read(cx).value().as_ref(),
                expected.rule_text()
            );
            assert!(view.read(cx).schedule_create_review.is_none());
            assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
            w.click("review-schedule-create", cx);
            w.render_frame(cx);
            let candidate = view
                .read(cx)
                .schedule_create_review
                .as_ref()
                .unwrap()
                .candidate();
            assert_eq!(candidate.absolute_once, Some(expected.instant()));
            assert_eq!(
                candidate.next_at_ms,
                Some(expected.instant().timestamp_ms())
            );
            assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
            w.click("cancel-schedule-create", cx);
            w.render_frame(cx);
            // Timing edit of prior-used schedule only permits recurrence.
            view.update(cx, |v, cx| v.begin_schedule_timing_edit(sid, w, cx));
            w.render_frame(cx);
            assert_eq!(view.read(cx).schedule_timing_edit, Some(sid));
            w.click("schedule-calendar-open", cx);
            w.render_frame(cx);
            assert!(!view.read(cx).schedule_calendar.as_ref().unwrap().allow_once);
            w.click("schedule-calendar-frequency", cx);
            w.render_frame(cx);
            assert!(
                w.try_find(SharedString::from(format!(
                    "list-item-{}",
                    IndexPath::new(4)
                )))
                .is_none()
            );
            // The fourth item is Interval, not Once. Select it explicitly.
            w.click(
                SharedString::from(format!("list-item-{}", IndexPath::new(3))),
                cx,
            );
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let h = view.read(cx).schedule_calendar.as_ref().unwrap();
            assert_eq!(h.frequency(cx), Some("Interval"));
            assert!(h.interval_amount.read(cx).value().is_empty());
            assert!(h.interval_unit.read(cx).selected_value().is_none());
            assert!(view.read(cx).schedule_delay.read(cx).value().is_empty());
            w.click("schedule-calendar-cancel", cx);
            w.render_frame(cx);
            assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
            assert!(view.read(cx).data.messages(aid).is_empty());
            assert!(view.read(cx).credentials.is_empty());
            assert!(view.read(cx).busy.is_empty());
        })
        .unwrap();
    }
}
