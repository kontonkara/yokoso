//! The night light's place in the shell: its state, its two timers (the
//! wall clock's for the schedule, a short one only while a fade runs), what
//! `yokoso msg night` asks of it and what the dump says. Settled, it wakes
//! nothing.

use std::time::Duration;

use serde_json::{Value, json};
use yokoso_ui::{
    app::{Ui, monotonic},
    calloop::{
        Interest, Mode, PostAction,
        generic::Generic,
        timer::{TimeoutAction, Timer},
    },
};

use super::Bar;
use crate::{
    config,
    night::{DAY, Night, WallTimer, white},
};

/// How often a fade moves the screens on: every step is a table for the
/// compositor to put on a screen, and a screen to draw again, so a fade
/// asks for about ten a second, smooth enough for a light warming and
/// little enough that nothing on the desktop stutters meanwhile.
const STEP: Duration = Duration::from_millis(100);

/// The night light, with what keeps it going.
pub struct Light {
    pub state: Night,
    /// The config's own, as last seen: what is changed by hand holds until
    /// the config's changes.
    seen: config::Night,
    timer: Option<WallTimer>,
    /// A timer is moving the screens on.
    stepping: bool,
    /// The temperature the outputs were last told, kelvin.
    sent: f32,
}

impl Light {
    pub fn new(set: &config::Night) -> Self {
        Self {
            state: Night::new(set.clone()),
            seen: set.clone(),
            timer: None,
            stepping: false,
            sent: DAY,
        }
    }
}

/// A time of day as "19:59" or "19:59:58", in seconds since midnight.
fn seconds(time: &str) -> Option<u32> {
    let mut parts = time.splitn(3, ':').map(|part| part.parse::<u32>().ok());
    let (hours, minutes, seconds) = (parts.next()??, parts.next()??, parts.next().unwrap_or(Some(0))?);
    (hours < 24 && minutes < 60 && seconds < 60).then_some(hours * 3600 + minutes * 60 + seconds)
}

impl Bar {
    /// Starts the night light: the schedule's timer on the loop, and the
    /// screens as the config has them now.
    pub(super) fn night_start(&mut self, ui: &mut Ui<Self>) {
        match WallTimer::new().and_then(|timer| Ok((timer.source()?, timer))) {
            Ok((source, timer)) => {
                let added =
                    ui.handle()
                        .insert_source(Generic::new(source, Interest::READ, Mode::Level), |_, fd, app| {
                            WallTimer::drain(fd);
                            app.shell.night_look(&mut app.ui);
                            Ok(PostAction::Continue)
                        });
                if added.is_ok() {
                    self.night.timer = Some(timer);
                }
            }
            Err(error) => tracing::warn!(%error, "night light's schedule"),
        }
        self.night_look(ui);
    }

    /// The config loaded anew: where its night light changed, that is how it
    /// is now, and what was asked by hand since is over.
    pub(super) fn night_config(&mut self, ui: &mut Ui<Self>) {
        if self.config.night != self.night.seen {
            self.night.seen = self.config.night.clone();
            self.night.state.set = self.config.night.clone();
            self.night.state.over = None;
            self.night_look(ui);
        }
    }

    /// Looks again at the clock and at what is asked: the schedule's timer
    /// set for its next change, and the screens on their way to what they
    /// are to show. Where the compositor will not have them set, nothing
    /// fades: the state is simply as asked.
    fn night_look(&mut self, ui: &mut Ui<Self>) {
        let light = &mut self.night;
        let now = light.state.clock();
        light.state.look(now);
        if let Some(timer) = &light.timer {
            timer.arm(light.state.next(now));
        }
        if !ui.gamma_offered() {
            light.state.settle();
            return;
        }
        let settled = light.state.step(monotonic());
        self.night_show(ui);
        if settled || self.night.stepping {
            return;
        }
        let stepping = ui.handle().insert_source(Timer::from_duration(STEP), |_, _, app| {
            let settled = app.shell.night.state.step(monotonic());
            app.shell.night_show(&mut app.ui);
            if settled {
                app.shell.night.stepping = false;
                TimeoutAction::Drop
            } else {
                TimeoutAction::ToDuration(STEP)
            }
        });
        self.night.stepping = stepping.is_ok();
        if stepping.is_err() {
            self.night.state.settle();
            self.night_show(ui);
        }
    }

    /// The outputs told what is shown now, where that is not what they were
    /// last told; at daylight they are given back.
    fn night_show(&mut self, ui: &mut Ui<Self>) {
        let shown = self.night.state.shown;
        if shown != self.night.sent {
            self.night.sent = shown;
            ui.set_gamma((shown < DAY).then(|| white(shown)));
        }
    }

    /// `yokoso msg night …`: on, off, toggle, temperature <kelvin>; with
    /// nothing, how it is. The answer is its state.
    pub(super) fn night_ask(&mut self, ui: &mut Ui<Self>, words: &[String]) -> Result<Value, String> {
        let word = |at: usize| words.get(at).map(String::as_str);
        // Looked at first: what is asked by hand is against the schedule as
        // it is now.
        let now = self.night.state.clock();
        self.night.state.look(now);
        match word(0) {
            None | Some("state") => {}
            Some("on") => self.night.state.ask(true),
            Some("off") => self.night.state.ask(false),
            Some("toggle") => {
                let on = !self.night.state.active();
                self.night.state.ask(on);
            }
            // For a moment: warm now, back as it was after a few seconds.
            Some("try") => {
                if !self.night.state.active() {
                    self.night.state.ask(true);
                    let _ = ui
                        .handle()
                        .insert_source(Timer::from_duration(Duration::from_secs(3)), |_, _, app| {
                            app.shell.night.state.ask(false);
                            app.shell.night_look(&mut app.ui);
                            TimeoutAction::Drop
                        });
                }
            }
            Some("temperature") => {
                let kelvin = word(1)
                    .and_then(|kelvin| kelvin.trim_end_matches(['K', 'k']).parse::<u32>().ok())
                    .ok_or("temperature takes kelvin, as 4000")?;
                if !(1000..=6500).contains(&kelvin) {
                    return Err(format!("from 1000 to 6500 kelvin, not {kelvin}"));
                }
                self.night.state.set.temperature = kelvin;
            }
            // A time of day pretended, for tests: the schedule goes by it
            // from now on.
            Some("clock") => {
                let time = word(1)
                    .and_then(seconds)
                    .ok_or("clock takes a time of day, as 19:59:58")?;
                self.night.state.pretend(time);
            }
            Some(other) => {
                return Err(format!("on, off, toggle, try or temperature <kelvin>, not {other}"));
            }
        }
        self.night_look(ui);
        Ok(self.night_dump(ui))
    }

    /// The night light as it is, for `msg dump`.
    pub(super) fn night_dump(&self, ui: &Ui<Self>) -> Value {
        let state = &self.night.state;
        let info = ui.gamma_info();
        let refused = !info.outputs.is_empty() && info.outputs.iter().all(|(_, failed)| *failed);
        let solar = (state.set.mode == config::NightMode::Solar).then(|| match state.solar() {
            crate::night::SolarDay::Normal { sunrise, sunset } => json!({
                "sunrise": crate::night::format_minutes(sunrise),
                "sunset": crate::night::format_minutes(sunset),
            }),
            crate::night::SolarDay::PolarDay => json!("polar-day"),
            crate::night::SolarDay::PolarNight => json!("polar-night"),
        });
        json!({
            "offered": info.offered,
            "available": (info.offered && !refused),
            "enabled": state.set.enabled,
            "mode": state.set.mode,
            "temperature": state.set.temperature,
            "from": state.set.from,
            "until": state.set.until,
            "latitude": state.set.latitude,
            "longitude": state.set.longitude,
            "solar": solar,
            "fade": state.set.fade,
            "active": state.active(),
            "over": state.over,
            "shown": (state.shown.round() as u32),
            "fading": state.fading(),
            "stepping": self.night.stepping,
            "next": state.next(state.clock()),
            "outputs": (info.outputs.iter().map(|(size, failed)| json!({ "size": size, "failed": failed })).collect::<Vec<_>>()),
            "sets": info.sets,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::seconds;

    #[test]
    fn a_time_of_day_with_or_without_seconds() {
        assert_eq!(seconds("19:59:58"), Some(19 * 3600 + 59 * 60 + 58));
        assert_eq!(seconds("07:00"), Some(7 * 3600));
        assert_eq!(seconds("24:00"), None);
        assert_eq!(seconds("7"), None);
        assert_eq!(seconds("07:00:61"), None);
    }
}
