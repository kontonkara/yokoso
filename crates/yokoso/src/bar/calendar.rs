//! The calendar the clock opens: a month, weeks from Monday with their ISO
//! numbers, today marked. The arrows and the wheel go a month on or back;
//! the month's name goes back to today's.

use std::{
    collections::BTreeMap,
    time::{Duration as StdDuration, Instant},
};

use chrono::{Datelike, Duration, NaiveDate};
use yokoso_ui::{
    el::{Align, Edges, El, Ink, Size, Type},
    theme::Theme,
};

use super::Msg;
use crate::ics::DayEvent;

const CELL: f32 = 36.0;
const WEEK: f32 = 30.0;
const NAMES: f32 = 24.0;
const GAP: f32 = 2.0;
const PAD: f32 = 12.0;
/// The panel's size: just its grid, so the arrows above stand over its last
/// two columns; the header, the day names, six weeks, plus the timer footer.
pub fn width(week_numbers: bool) -> f32 {
    (if week_numbers { WEEK } else { 0.0 }) + 7.0 * CELL + 2.0 * PAD
}
pub const HEIGHT: f32 = CELL + NAMES + 6.0 * CELL + 7.0 * GAP + 2.0 * PAD + 48.0;

/// Built-in countdown / Pomodoro timer shown at the bottom of the calendar popup.
#[derive(Clone, Debug)]
pub struct TimerState {
    remaining_secs: u64,
    deadline: Option<Instant>,
    label: &'static str,
}

impl Default for TimerState {
    fn default() -> Self {
        Self {
            remaining_secs: 0,
            deadline: None,
            label: "Focus",
        }
    }
}

impl TimerState {
    pub fn running(&self) -> bool {
        self.deadline.is_some()
    }

    pub fn active(&self) -> bool {
        self.running() || self.remaining_secs > 0
    }

    pub fn left(&self, now: Instant) -> u64 {
        match self.deadline {
            Some(end) => end.saturating_duration_since(now).as_secs(),
            None => self.remaining_secs,
        }
    }

    pub fn formatted(&self, now: Instant) -> String {
        let secs = self.left(now);
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }

    pub fn start_preset(&mut self, secs: u64, label: &'static str, now: Instant) {
        self.label = label;
        self.remaining_secs = secs;
        self.deadline = Some(now + StdDuration::from_secs(secs));
    }

    pub fn toggle(&mut self, now: Instant) {
        if let Some(end) = self.deadline.take() {
            self.remaining_secs = end.saturating_duration_since(now).as_secs();
        } else if self.remaining_secs > 0 {
            self.deadline = Some(now + StdDuration::from_secs(self.remaining_secs));
        }
    }

    pub fn reset(&mut self) {
        self.deadline = None;
        self.remaining_secs = 0;
    }

    /// Checks whether a running timer has finished at `now`; if so, clears it
    /// and returns its label.
    pub fn tick_done(&mut self, now: Instant) -> Option<&'static str> {
        let end = self.deadline?;
        if now >= end {
            self.deadline = None;
            self.remaining_secs = 0;
            return Some(self.label);
        }
        None
    }
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// The month `steps` on from `year`, `month` (1 to 12); back for less.
pub fn step(year: i32, month: u32, steps: i32) -> (i32, u32) {
    let index = year * 12 + month as i32 - 1 + steps;
    (index.div_euclid(12), index.rem_euclid(12) as u32 + 1)
}

/// The six weeks shown for a month: each its ISO number and its days, from
/// the Monday on or before the first.
pub fn weeks(year: i32, month: u32) -> Vec<(u32, [NaiveDate; 7])> {
    let first = NaiveDate::from_ymd_opt(year, month, 1).expect("a month of a year");
    let monday = first - Duration::days(i64::from(first.weekday().num_days_from_monday()));
    (0..6)
        .map(|week| {
            let start = monday + Duration::days(week * 7);
            let days = std::array::from_fn(|day| start + Duration::days(day as i64));
            (start.iso_week().week(), days)
        })
        .collect()
}

/// The panel's content for `shown` (year, month), `today` marked, `selected`
/// day highlighted, optional local `.ics` events (`Some` when calendars are
/// configured) below the grid, and a compact Pomodoro / countdown timer footer.
pub fn view(
    shown: (i32, u32),
    today: NaiveDate,
    selected: NaiveDate,
    week_numbers: bool,
    events: Option<&BTreeMap<NaiveDate, Vec<DayEvent>>>,
    timer: &TimerState,
    theme: &Theme,
) -> El<Msg> {
    let has_calendars = events.is_some();
    let (year, month) = shown;
    let faint = Ink::Own(theme.colors.on_surface.alpha(0.38));
    let arrow = |icon: &'static str, steps: f32| {
        // The icon in the middle of its cell, as the days below are.
        let parts = vec![El::spacer(), El::icon(icon).key(("arrow", icon)), El::spacer()];
        El::press(0.0, parts, Some(Msg::CalendarStep(steps)))
            .width(Size::Fixed(CELL))
            .height(Size::Fixed(CELL))
            .key(icon)
    };
    let title = El::press(
        0.0,
        vec![El::text(format!("{} {year}", MONTHS[month as usize - 1]), Type::Title).weight(600.0)],
        Some(Msg::CalendarToday),
    )
    .key("month")
    .padding(Edges {
        left: 10.0,
        right: 10.0,
        ..Edges::default()
    })
    .height(Size::Fixed(CELL));
    let header = El::row(
        0.0,
        vec![
            title,
            El::spacer().width(Size::Fill(1.0)),
            arrow("chevron-left", -1.0),
            arrow("chevron-right", 1.0),
        ],
    )
    .align(Align::Center)
    .width(Size::Fill(1.0));
    let cell = |text: String, ink: Ink, width: f32| {
        El::row(
            0.0,
            vec![
                El::spacer(),
                El::text(text, Type::Label).ink(ink).tabular(),
                El::spacer(),
            ],
        )
        .align(Align::Center)
        .width(Size::Fixed(width))
        .height(Size::Fixed(NAMES))
    };
    let mut names = if week_numbers {
        vec![cell(String::new(), faint, WEEK)]
    } else {
        Vec::new()
    };
    names.extend(
        ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
            .iter()
            .map(|name| cell((*name).into(), Ink::OnSurfaceVariant, CELL)),
    );
    let mut rows = vec![header, El::row(0.0, names)];
    for (number, days) in weeks(year, month) {
        let mut row = if week_numbers {
            vec![cell(number.to_string(), faint, WEEK)]
        } else {
            Vec::new()
        };
        for day in days {
            let is_today = day == today;
            let is_selected = day == selected && has_calendars;
            let has_events = events
                .and_then(|map| map.get(&day))
                .is_some_and(|list| !list.is_empty());
            let ink = if is_today || is_selected {
                Ink::Own(theme.colors.on_secondary_container)
            } else if day.month() == month {
                Ink::OnSurface
            } else {
                faint
            };
            let mut number = El::text(day.day().to_string(), Type::Body).ink(ink).tabular();
            if is_today {
                number = number.weight(700.0);
            } else if is_selected {
                number = number.weight(600.0);
            }
            let inner = if has_events {
                let dot_ink = if is_today || is_selected {
                    Ink::Own(theme.colors.on_secondary_container)
                } else {
                    Ink::Primary
                };
                let dot = El::block(dot_ink, 2.0).width(Size::Fixed(4.0)).height(Size::Fixed(4.0));
                El::column(2.0, vec![number, dot]).align(Align::Center)
            } else {
                number
            };
            row.push(
                El::press(
                    0.0,
                    vec![El::spacer(), inner, El::spacer()],
                    has_calendars.then_some(Msg::CalendarSelect(day)),
                )
                .selected(is_today || is_selected)
                .width(Size::Fixed(CELL))
                .height(Size::Fixed(CELL))
                .key(("day", day.num_days_from_ce())),
            );
        }
        // The week's number in the middle of its row, as the days are.
        rows.push(El::row(0.0, row).align(Align::Center));
    }
    if has_calendars {
        let agenda_divider = El::block(Ink::Own(theme.colors.outline_variant), 0.5)
            .width(Size::Fill(1.0))
            .height(Size::Fixed(1.0));
        let heading = selected.format("%a %-d %b").to_string();
        let mut agenda = vec![
            agenda_divider,
            El::text(heading, Type::Label).weight(600.0).ink(Ink::OnSurfaceVariant),
        ];
        match events.and_then(|map| map.get(&selected)) {
            Some(list) if !list.is_empty() => {
                for ev in list.iter().take(4) {
                    let when = ev.time.as_deref().unwrap_or("All day");
                    agenda.push(
                        El::row(
                            8.0,
                            vec![
                                El::text(when, Type::Small)
                                    .tabular()
                                    .ink(Ink::Primary)
                                    .width(Size::Fixed(46.0)),
                                El::text(&ev.summary, Type::Small)
                                    .ink(Ink::OnSurface)
                                    .ellipsis()
                                    .width(Size::Fill(1.0)),
                            ],
                        )
                        .align(Align::Center)
                        .width(Size::Fill(1.0)),
                    );
                }
                if list.len() > 4 {
                    agenda.push(El::text(format!("+{} more", list.len() - 4), Type::Small).ink(Ink::OnSurfaceVariant));
                }
            }
            _ => {
                agenda.push(El::text("No events", Type::Small).ink(Ink::OnSurfaceVariant));
            }
        }
        rows.push(El::column(4.0, agenda).width(Size::Fill(1.0)).padding(Edges {
            top: 6.0,
            ..Edges::default()
        }));
    }
    let divider = El::block(Ink::Own(theme.colors.outline_variant), 0.5)
        .width(Size::Fill(1.0))
        .height(Size::Fixed(1.0));
    let timer_row = if timer.active() {
        let now = Instant::now();
        let time_ink = if timer.running() {
            Ink::Primary
        } else {
            Ink::OnSurfaceVariant
        };
        let toggle_icon = if timer.running() { "pause" } else { "play" };
        El::row(
            8.0,
            vec![
                El::icon("clock").ink(time_ink),
                El::text(timer.label, Type::Label).ink(Ink::OnSurfaceVariant),
                El::text(timer.formatted(now), Type::Title)
                    .weight(600.0)
                    .tabular()
                    .ink(time_ink)
                    .key("timer-left"),
                El::spacer().width(Size::Fill(1.0)),
                El::press(0.0, vec![El::icon(toggle_icon)], Some(Msg::TimerToggle))
                    .padding(Edges::all(6.0))
                    .tooltip(if timer.running() { "Pause" } else { "Resume" })
                    .key("timer-toggle"),
                El::press(0.0, vec![El::icon("close")], Some(Msg::TimerReset))
                    .padding(Edges::all(6.0))
                    .tooltip("Reset timer")
                    .key("timer-reset"),
            ],
        )
        .align(Align::Center)
        .width(Size::Fill(1.0))
        .padding(Edges {
            top: 6.0,
            ..Edges::default()
        })
    } else {
        let preset = |label: &'static str, secs: u64, title: &'static str| {
            El::press(
                0.0,
                vec![
                    El::text(label, Type::Label)
                        .weight(500.0)
                        .ink(Ink::Own(theme.colors.on_secondary_container)),
                ],
                Some(Msg::TimerPreset(secs, title)),
            )
            .selected(true)
            .padding(Edges::xy(10.0, 5.0))
            .key(("timer-preset", secs))
        };
        El::row(
            6.0,
            vec![
                El::icon("clock").ink(Ink::OnSurfaceVariant),
                El::text("Timer", Type::Label).ink(Ink::OnSurfaceVariant),
                El::spacer().width(Size::Fill(1.0)),
                preset("5m", 5 * 60, "Break"),
                preset("15m", 15 * 60, "Timer"),
                preset("25m", 25 * 60, "Focus"),
            ],
        )
        .align(Align::Center)
        .width(Size::Fill(1.0))
        .padding(Edges {
            top: 6.0,
            ..Edges::default()
        })
    };
    rows.push(
        El::column(4.0, vec![divider, timer_row])
            .width(Size::Fill(1.0))
            .padding(Edges {
                top: 6.0,
                ..Edges::default()
            }),
    );
    El::press(0.0, vec![El::column(GAP, rows).width(Size::Fill(1.0))], None)
        .on_scroll(Msg::CalendarStep)
        .padding(Edges::all(PAD))
        .fill()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timer_counts_down_pauses_and_finishes() {
        let mut timer = TimerState::default();
        let t0 = Instant::now();
        assert!(!timer.active());
        timer.start_preset(1500, "Focus", t0);
        assert!(timer.running());
        assert_eq!(timer.formatted(t0), "25:00");
        assert_eq!(timer.formatted(t0 + StdDuration::from_secs(65)), "23:55");
        timer.toggle(t0 + StdDuration::from_secs(60));
        assert!(!timer.running());
        assert!(timer.active());
        assert_eq!(timer.formatted(t0 + StdDuration::from_secs(999)), "24:00");
        timer.toggle(t0 + StdDuration::from_secs(1000));
        assert_eq!(timer.tick_done(t0 + StdDuration::from_secs(1000 + 1440)), Some("Focus"));
        assert!(!timer.active());
    }

    #[test]
    fn months_step_over_years() {
        assert_eq!(step(2026, 11, 1), (2026, 12));
        assert_eq!(step(2026, 12, 1), (2027, 1));
        assert_eq!(step(2026, 1, -1), (2025, 12));
        assert_eq!(step(2026, 11, -23), (2024, 12));
    }

    #[test]
    fn a_month_is_six_weeks_from_the_monday_before_its_first() {
        let november = weeks(2026, 11);
        assert_eq!(november.len(), 6);
        // The first is a Sunday: the week starts on the 26th of October, the
        // 44th of the year.
        assert_eq!(november[0].1[0], NaiveDate::from_ymd_opt(2026, 10, 26).unwrap());
        assert_eq!(november[0].0, 44);
        assert_eq!(november[0].1[6], NaiveDate::from_ymd_opt(2026, 11, 1).unwrap());
        // A new year's week 1 can start in December.
        assert_eq!(weeks(2025, 12)[5].0, 2);
    }
}
