//! Night light: the screens warmer, by hand or from one time of day to
//! another. Here is the reckoning: what a colour temperature keeps of red,
//! green and blue, when the schedule next changes, how one temperature fades
//! to another, and a timer that goes by the wall clock. Setting the outputs
//! is the toolkit's.

use std::os::fd::OwnedFd;

use rustix::time::{
    ClockId, Itimerspec, TimerfdClockId, TimerfdFlags, TimerfdTimerFlags, Timespec, clock_gettime, timerfd_create,
    timerfd_settime,
};

use crate::config::{self, NightMode};

/// Daylight, kelvin: the screens as they are.
pub const DAY: f32 = 6500.0;
/// The warmest there is to ask for, kelvin.
pub const WARMEST: f32 = 1000.0;

const DAY_SECONDS: u32 = 24 * 60 * 60;

/// What a white of `kelvin` keeps of red, green and blue beside daylight's:
/// a black body's colour by Tanner Helland's fit, 6500 K keeping all of each.
pub fn white(kelvin: f32) -> [f32; 3] {
    let day = body(DAY);
    let warm = body(kelvin.clamp(WARMEST, DAY));
    [0, 1, 2].map(|at| (warm[at] / day[at]).clamp(0.0, 1.0) as f32)
}

/// A black body's red, green and blue at `kelvin`, each of 1.
fn body(kelvin: f32) -> [f64; 3] {
    let hundreds = f64::from(kelvin) / 100.0;
    let colour = if hundreds <= 66.0 {
        let blue = if hundreds <= 19.0 {
            0.0
        } else {
            138.517_731_223_1 * (hundreds - 10.0).ln() - 305.044_792_730_7
        };
        [255.0, 99.470_802_586_1 * hundreds.ln() - 161.119_568_166_1, blue]
    } else {
        [
            329.698_727_446 * (hundreds - 60.0).powf(-0.133_204_759_2),
            288.122_169_528_3 * (hundreds - 60.0).powf(-0.075_514_849_2),
            255.0,
        ]
    };
    colour.map(|part| (part / 255.0).clamp(0.0, 1.0))
}

/// A time of day as "20:00", in minutes since midnight.
pub fn minutes(time: &str) -> Option<u32> {
    let (hours, minutes) = time.split_once(':')?;
    let (hours, minutes): (u32, u32) = (hours.trim().parse().ok()?, minutes.trim().parse().ok()?);
    (hours < 24 && minutes < 60).then_some(hours * 60 + minutes)
}

/// Whether a schedule `from` one minute of the day `until` another has the
/// light on at the minute `now`: over midnight where `until` comes first,
/// never where they are the same.
pub fn scheduled(now: u32, from: u32, until: u32) -> bool {
    if from <= until {
        (from..until).contains(&now)
    } else {
        now >= from || now < until
    }
}

/// Seconds from `now`, seconds since midnight, to the schedule's next
/// change, on or off; None where it never changes.
pub fn next_change(now: u32, from: u32, until: u32) -> Option<u32> {
    if from == until {
        return None;
    }
    let to = |minute: u32| match (minute * 60 + DAY_SECONDS - now % DAY_SECONDS) % DAY_SECONDS {
        0 => DAY_SECONDS,
        left => left,
    };
    Some(to(from).min(to(until)))
}

/// A fade under way.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Fade {
    from: f32,
    to: f32,
    /// Monotonic seconds.
    since: f64,
}

/// The night light as it is now.
#[derive(Clone, Debug, PartialEq)]
pub struct Night {
    /// As the config has it, and as changed by hand since.
    pub set: config::Night,
    /// Asked by hand against the schedule: it holds until the schedule next
    /// changes, so off is for the night that is on, on for the day that is.
    pub over: Option<bool>,
    /// Whether the schedule had the light on when last looked at.
    due: bool,
    /// The temperature the screens show now, kelvin; `DAY` for as they are.
    pub shown: f32,
    fade: Option<Fade>,
    /// Seconds added to the clock: a time of day pretended, for tests.
    pub skew: i64,
}

impl Night {
    pub fn new(set: config::Night) -> Self {
        Self {
            set,
            over: None,
            due: false,
            shown: DAY,
            fade: None,
            skew: 0,
        }
    }

    /// Seconds since midnight, by the local clock.
    pub fn clock(&self) -> u32 {
        use chrono::Timelike;
        let real = i64::from(chrono::Local::now().num_seconds_from_midnight());
        (real + self.skew).rem_euclid(i64::from(DAY_SECONDS)) as u32
    }

    /// From now on the clock says `seconds` since midnight.
    pub fn pretend(&mut self, seconds: u32) {
        self.skew = 0;
        self.skew = i64::from(seconds) - i64::from(self.clock());
    }

    /// The schedule's two minutes of the day; as by default where the config
    /// has none.
    fn span(&self) -> (u32, u32) {
        (
            minutes(&self.set.from).unwrap_or(20 * 60),
            minutes(&self.set.until).unwrap_or(7 * 60),
        )
    }

    /// The temperature asked for, kelvin, within what there is.
    pub fn temperature(&self) -> f32 {
        (self.set.temperature as f32).clamp(WARMEST, DAY)
    }

    /// Looks at the schedule at `now`, seconds since midnight: once it has
    /// changed, what was asked by hand against it is over.
    pub fn look(&mut self, now: u32) {
        let (from, until) = self.span();
        let due = self.set.mode == NightMode::Schedule && scheduled(now / 60, from, until);
        if due != self.due {
            self.due = due;
            self.over = None;
        }
    }

    /// Whether the screens are to be warm, as last looked at.
    pub fn active(&self) -> bool {
        self.set.enabled
            && match self.set.mode {
                NightMode::Manual => true,
                NightMode::Schedule => self.over.unwrap_or(self.due),
            }
    }

    /// Seconds from `now` until the schedule is to be looked at again; None
    /// where nothing goes by the clock.
    pub fn next(&self, now: u32) -> Option<u32> {
        let (from, until) = self.span();
        (self.set.enabled && self.set.mode == NightMode::Schedule)
            .then(|| next_change(now, from, until))
            .flatten()
    }

    /// Asked for by hand, on or off. By hand it is simply that; on a
    /// schedule, off is for the night that is on and on for now until the
    /// schedule next changes, and the evening after it is back as set.
    pub fn ask(&mut self, on: bool) {
        match self.set.mode {
            NightMode::Manual => self.set.enabled = on,
            NightMode::Schedule => {
                if on {
                    self.set.enabled = true;
                }
                self.over = (self.set.enabled && on != self.due).then_some(on);
            }
        }
    }

    /// The temperature the screens are to come to.
    pub fn target(&self) -> f32 {
        if self.active() { self.temperature() } else { DAY }
    }

    /// Moves what is shown towards the target, at `now` in monotonic
    /// seconds: eased over the fade's length from where it was when the
    /// target last changed. True once it is there.
    pub fn step(&mut self, now: f64) -> bool {
        let target = self.target();
        if self.shown == target {
            self.fade = None;
            return true;
        }
        let fade = match self.fade {
            Some(fade) if fade.to == target => fade,
            _ => Fade {
                from: self.shown,
                to: target,
                since: now,
            },
        };
        self.fade = Some(fade);
        let length = f64::from(self.set.fade);
        let done = if length > 0.0 {
            ((now - fade.since) / length).clamp(0.0, 1.0)
        } else {
            1.0
        };
        if done >= 1.0 {
            self.shown = target;
            self.fade = None;
            return true;
        }
        let eased = done * done * (3.0 - 2.0 * done);
        self.shown = fade.from + (fade.to - fade.from) * eased as f32;
        false
    }

    /// There at once, with no fade: where nothing shows it anyway.
    pub fn settle(&mut self) {
        self.shown = self.target();
        self.fade = None;
    }

    pub fn fading(&self) -> bool {
        self.fade.is_some()
    }
}

/// A timer by the wall clock: it fires at its time though the machine slept
/// through it, and at once when the clock is set, as a timer on the loop's
/// own clock would not. One descriptor, shared with the loop's source.
pub struct WallTimer(OwnedFd);

impl WallTimer {
    pub fn new() -> std::io::Result<Self> {
        Ok(Self(timerfd_create(
            TimerfdClockId::Realtime,
            TimerfdFlags::NONBLOCK | TimerfdFlags::CLOEXEC,
        )?))
    }

    /// The same timer again, for the loop to wait on.
    pub fn source(&self) -> std::io::Result<OwnedFd> {
        self.0.try_clone()
    }

    /// Fires `after` this many seconds, or sooner if the clock is set; with
    /// None it rests, and wakes nothing.
    pub fn arm(&self, after: Option<u32>) {
        let zero = Timespec { tv_sec: 0, tv_nsec: 0 };
        let (flags, at) = match after {
            Some(after) => {
                let now = clock_gettime(ClockId::Realtime);
                (
                    TimerfdTimerFlags::ABSTIME | TimerfdTimerFlags::CANCEL_ON_SET,
                    Timespec {
                        tv_sec: now.tv_sec + i64::from(after),
                        tv_nsec: now.tv_nsec,
                    },
                )
            }
            None => (TimerfdTimerFlags::empty(), zero),
        };
        let spec = Itimerspec {
            it_interval: zero,
            it_value: at,
        };
        if let Err(error) = timerfd_settime(&self.0, flags, &spec) {
            tracing::warn!(%error, "night light's timer");
        }
    }

    /// Reads away what woke it: its time come, or the clock set.
    pub fn drain(fd: &OwnedFd) {
        let mut ticks = [0u8; 8];
        let _ = rustix::io::read(fd, &mut ticks);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn night(mode: NightMode, enabled: bool) -> Night {
        Night::new(config::Night {
            enabled,
            mode,
            ..config::Night::default()
        })
    }

    #[test]
    fn daylight_keeps_all_of_every_colour() {
        assert_eq!(white(6500.0), [1.0, 1.0, 1.0]);
        assert_eq!(white(9000.0), [1.0, 1.0, 1.0]);
    }

    #[test]
    fn four_thousand_kelvin_keeps_red_and_less_of_green_and_blue() {
        let [red, green, blue] = white(4000.0);
        assert_eq!(red, 1.0);
        assert!((green - 0.81).abs() < 0.01, "green {green}");
        assert!((blue - 0.664).abs() < 0.01, "blue {blue}");
        assert!(blue < green && green < red);
    }

    #[test]
    fn warmer_never_keeps_more() {
        let mut before = white(WARMEST);
        assert_eq!(before[2], 0.0);
        for kelvin in (1100..=6500).step_by(100) {
            let now = white(kelvin as f32);
            assert_eq!(now[0], 1.0, "{kelvin}");
            assert!(now[1] >= before[1] && now[2] >= before[2], "{kelvin}");
            before = now;
        }
    }

    #[test]
    fn times_of_day_are_read_in_minutes() {
        assert_eq!(minutes("20:00"), Some(1200));
        assert_eq!(minutes("07:30"), Some(450));
        assert_eq!(minutes("0:05"), Some(5));
        assert_eq!(minutes("24:00"), None);
        assert_eq!(minutes("12:60"), None);
        assert_eq!(minutes(""), None);
        assert_eq!(minutes("noon"), None);
    }

    #[test]
    fn a_schedule_over_midnight_is_on_late_and_early() {
        let (from, until) = (20 * 60, 7 * 60);
        assert!(scheduled(20 * 60, from, until));
        assert!(scheduled(23 * 60 + 59, from, until));
        assert!(scheduled(0, from, until));
        assert!(scheduled(6 * 60 + 59, from, until));
        assert!(!scheduled(7 * 60, from, until));
        assert!(!scheduled(12 * 60, from, until));
        assert!(!scheduled(19 * 60 + 59, from, until));
    }

    #[test]
    fn a_schedule_within_a_day_and_one_of_no_length() {
        assert!(scheduled(13 * 60, 12 * 60, 14 * 60));
        assert!(!scheduled(14 * 60, 12 * 60, 14 * 60));
        assert!(!scheduled(11 * 60, 12 * 60, 14 * 60));
        assert!(!scheduled(12 * 60, 12 * 60, 12 * 60));
    }

    #[test]
    fn the_next_change_is_the_nearer_of_the_two_times() {
        let (from, until) = (20 * 60, 7 * 60);
        // 19:59:58: on in two seconds.
        assert_eq!(next_change(20 * 3600 - 2, from, until), Some(2));
        // 20:00:00: off at seven, eleven hours on.
        assert_eq!(next_change(20 * 3600, from, until), Some(11 * 3600));
        // 23:30: over midnight to seven.
        assert_eq!(next_change(23 * 3600 + 1800, from, until), Some(7 * 3600 + 1800));
        // 06:59:59: off in a second.
        assert_eq!(next_change(7 * 3600 - 1, from, until), Some(1));
        // 07:00: on at twenty.
        assert_eq!(next_change(7 * 3600, from, until), Some(13 * 3600));
        // Never where the two are the same.
        assert_eq!(next_change(0, from, from), None);
    }

    #[test]
    fn by_hand_it_is_on_when_enabled_and_asks_change_that() {
        let mut night = night(NightMode::Manual, false);
        night.look(12 * 3600);
        assert!(!night.active());
        assert_eq!(night.next(12 * 3600), None);
        night.ask(true);
        assert!(night.active() && night.set.enabled);
        assert_eq!(night.target(), 4000.0);
        night.ask(false);
        assert!(!night.active());
        assert_eq!(night.target(), DAY);
    }

    #[test]
    fn a_schedule_turns_it_on_and_off_and_a_hand_holds_until_it_changes() {
        let mut night = night(NightMode::Schedule, true);
        night.look(19 * 3600);
        assert!(!night.active());
        assert_eq!(night.next(19 * 3600), Some(3600));
        night.look(20 * 3600);
        assert!(night.active());
        // Off for tonight: it stays off until the morning, then is as set.
        night.ask(false);
        assert!(!night.active());
        night.look(23 * 3600);
        assert!(!night.active());
        night.look(7 * 3600);
        assert!(!night.active() && night.over.is_none());
        // On by day: until the evening, when the schedule has it on anyway.
        night.ask(true);
        assert!(night.active());
        night.look(20 * 3600);
        assert!(night.active() && night.over.is_none());
        night.look(7 * 3600);
        assert!(!night.active());
    }

    #[test]
    fn a_schedule_not_enabled_does_nothing_until_asked_on() {
        let mut night = night(NightMode::Schedule, false);
        night.look(22 * 3600);
        assert!(!night.active());
        assert_eq!(night.next(22 * 3600), None);
        night.ask(false);
        assert!(!night.active() && night.over.is_none());
        night.ask(true);
        assert!(night.active() && night.set.enabled && night.over.is_none());
    }

    #[test]
    fn it_fades_to_the_target_and_rests_there() {
        let mut night = night(NightMode::Manual, true);
        night.set.fade = 4.0;
        night.look(0);
        assert!(!night.step(10.0));
        assert_eq!(night.shown, DAY);
        assert!(!night.step(12.0));
        assert_eq!(night.shown, 5250.0);
        assert!(night.fading());
        assert!(night.step(14.0));
        assert_eq!(night.shown, 4000.0);
        assert!(!night.fading());
        assert!(night.step(99.0));
        // Turned off half way back: from where it is, the whole length again.
        night.ask(false);
        assert!(!night.step(100.0));
        assert!(!night.step(102.0));
        assert_eq!(night.shown, 5250.0);
        night.ask(true);
        assert!(!night.step(102.0));
        assert_eq!(night.shown, 5250.0);
        assert!(night.step(106.0));
        assert_eq!(night.shown, 4000.0);
    }

    #[test]
    fn no_fade_is_at_once() {
        let mut night = night(NightMode::Manual, true);
        night.set.fade = 0.0;
        assert!(night.step(1.0));
        assert_eq!(night.shown, 4000.0);
    }

    #[test]
    fn a_time_of_day_pretended_is_what_the_clock_says() {
        let mut night = night(NightMode::Schedule, true);
        night.pretend(20 * 3600 - 2);
        let now = night.clock();
        assert!((20 * 3600 - 2..=20 * 3600).contains(&now), "{now}");
    }
}
