//! With no input for a while the screens dim, the session locks, the screens
//! go off and the machine sleeps: steps, each after its own seconds in the
//! config. The compositor counts them, holding them off while something
//! keeps the screen awake, and says when one is due and when input is back:
//! nothing here keeps time. What is here is which steps are counted, which
//! are due, and how dark the dimming is.

use std::time::Duration;

use serde_json::{Value, json};
use yokoso_ui::motion::Mode;

use crate::config;

/// One thing done after a while with no input.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Step {
    Dim,
    Lock,
    ScreensOff,
    Suspend,
}

impl Step {
    pub const ALL: [Self; 4] = [Self::Dim, Self::Lock, Self::ScreensOff, Self::Suspend];

    /// Its key in the config's `[idle]`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Dim => "dim",
            Self::Lock => "lock",
            Self::ScreensOff => "screens_off",
            Self::Suspend => "suspend",
        }
    }

    /// Seconds with no input until it is due, as the config has it: 0 for
    /// never.
    pub fn after(self, config: &config::Idle) -> u32 {
        match self {
            Self::Dim => config.dim,
            Self::Lock => config.lock,
            Self::ScreensOff => config.screens_off,
            Self::Suspend => config.suspend,
        }
    }

    /// Its number, to tell the compositor's timers apart, and back.
    pub fn number(self) -> u32 {
        self as u32
    }

    pub fn numbered(number: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|step| step.number() == number)
    }
}

/// The steps the config has on and when each is due, the soonest first;
/// those due together in the order they are named above.
pub fn plan(config: &config::Idle) -> Vec<(Step, Duration)> {
    let mut plan: Vec<(Step, Duration)> = Step::ALL
        .into_iter()
        .filter(|step| step.after(config) > 0)
        .map(|step| (step, Duration::from_secs(step.after(config).into())))
        .collect();
    plan.sort_by_key(|(_, after)| *after);
    plan
}

/// The steps as they stand, and the dimming.
#[derive(Default)]
pub struct Idle {
    /// Kept awake: no step is counted while it is.
    pub awake: bool,
    /// The steps the compositor counts now, as it was last asked.
    pub watched: Vec<(Step, Duration)>,
    /// Those due since the last input, in the order they came.
    fired: Vec<Step>,
    /// The screens are dimmed; since when, in monotonic seconds, once a
    /// frame of it was made.
    dimmed: bool,
    since: Option<f64>,
    /// How dark they are now, 0 to 1.
    shade: f32,
    /// The session, as logind names it; none while logind is not heard.
    pub session: Option<String>,
    /// Sleep is held off until the session has locked: logind's delay.
    pub inhibitor: bool,
    /// How often the lock was started, and the screens asked off.
    pub locks: u32,
    pub offs: u32,
}

impl Idle {
    /// The steps to count now: the config's, none while kept awake.
    pub fn wanted(&self, config: &config::Idle) -> Vec<(Step, Duration)> {
        if self.awake { Vec::new() } else { plan(config) }
    }

    /// `step` is due, the compositor says: whether it is to be done now.
    /// Not twice before input is back, and not one that is counted no more.
    pub fn due(&mut self, step: Step) -> bool {
        if self.fired.contains(&step) || !self.watched.iter().any(|(watched, _)| *watched == step) {
            return false;
        }
        self.fired.push(step);
        true
    }

    /// Input is back, or the steps are counted anew: none is due any more.
    /// Whether any was.
    pub fn back(&mut self) -> bool {
        let was = !self.fired.is_empty();
        self.fired.clear();
        was
    }

    /// Whether any step is due: the session idles.
    pub fn idle(&self) -> bool {
        !self.fired.is_empty()
    }

    /// The screens begin to dim, or are let go at once.
    pub fn dim(&mut self, dimmed: bool) {
        self.dimmed = dimmed;
        self.since = None;
        self.shade = 0.0;
    }

    pub fn dimmed(&self) -> bool {
        self.dimmed
    }

    /// How dark the screens are, 0 to 1.
    pub fn shade(&self) -> f32 {
        self.shade
    }

    /// A frame of the dimming at `now`: whether it still darkens.
    pub fn update(&mut self, now: f64, config: &config::Idle, mode: Mode) -> bool {
        if !self.dimmed {
            return false;
        }
        let since = *self.since.get_or_insert(now);
        let fade = f64::from(config.dim_fade);
        let along = if fade <= 0.0 || mode == Mode::Off {
            1.0
        } else {
            ((now - since) / fade).clamp(0.0, 1.0) as f32
        };
        // Slow at both ends.
        self.shade = config.dim_opacity * along * along * (3.0 - 2.0 * along);
        along < 1.0
    }

    /// For `msg dump`.
    pub fn dump(&self, config: &config::Idle) -> Value {
        json!({
            "awake": self.awake,
            "idle": self.idle(),
            "steps": Step::ALL.iter().map(|step| json!({
                "step": step.name(),
                "after": step.after(config),
                "counted": self.watched.iter().any(|(watched, _)| watched == step),
                "fired": self.fired.contains(step),
            })).collect::<Vec<_>>(),
            "fired": self.fired.iter().map(|step| step.name()).collect::<Vec<_>>(),
            "dim": self.dimmed.then_some((f64::from(self.shade) * 100.0).round() / 100.0),
            "session": self.session,
            "inhibitor": self.inhibitor,
            "locks": self.locks,
            "screens_off": self.offs,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(dim: u32, lock: u32, screens_off: u32, suspend: u32) -> config::Idle {
        config::Idle {
            dim,
            lock,
            screens_off,
            suspend,
            ..config::Idle::default()
        }
    }

    fn steps(plan: &[(Step, Duration)]) -> Vec<Step> {
        plan.iter().map(|(step, _)| *step).collect()
    }

    #[test]
    fn the_defaults_dim_then_lock_then_turn_the_screens_off_and_never_sleep() {
        let plan = plan(&config::Idle::default());
        assert_eq!(steps(&plan), [Step::Dim, Step::Lock, Step::ScreensOff]);
        assert_eq!(plan[0].1, Duration::from_secs(240));
        assert_eq!(plan[1].1, Duration::from_secs(300));
        assert_eq!(plan[2].1, Duration::from_secs(330));
    }

    #[test]
    fn steps_go_by_their_times_and_zero_is_never() {
        let plan = plan(&config(0, 30, 10, 20));
        assert_eq!(steps(&plan), [Step::ScreensOff, Step::Suspend, Step::Lock]);
        assert!(super::plan(&config(0, 0, 0, 0)).is_empty());
        // Due together: dimmed, locked, the screens off, asleep, in that order.
        let together = super::plan(&config(5, 5, 5, 5));
        assert_eq!(steps(&together), Step::ALL);
    }

    #[test]
    fn a_step_is_done_once_until_input_is_back() {
        let config = config(2, 3, 4, 0);
        let mut idle = Idle::default();
        idle.watched = idle.wanted(&config);
        assert!(!idle.idle());
        assert!(idle.due(Step::Dim));
        assert!(!idle.due(Step::Dim));
        assert!(idle.due(Step::Lock));
        assert!(idle.idle());
        // Never one the config has off.
        assert!(!idle.due(Step::Suspend));
        assert!(idle.back());
        assert!(!idle.idle());
        assert!(!idle.back());
        assert!(idle.due(Step::Dim));
    }

    #[test]
    fn kept_awake_nothing_is_counted() {
        let config = config(2, 3, 4, 5);
        let mut idle = Idle::default();
        assert_eq!(idle.wanted(&config).len(), 4);
        idle.awake = true;
        assert!(idle.wanted(&config).is_empty());
        idle.watched = idle.wanted(&config);
        assert!(!idle.due(Step::Lock));
    }

    #[test]
    fn the_dimming_comes_over_its_time_and_rests() {
        let config = config::Idle {
            dim_fade: 2.0,
            dim_opacity: 0.5,
            ..config::Idle::default()
        };
        let mut idle = Idle::default();
        assert!(!idle.update(10.0, &config, Mode::Normal));
        idle.dim(true);
        assert!(idle.update(10.0, &config, Mode::Normal));
        assert_eq!(idle.shade(), 0.0);
        assert!(idle.update(11.0, &config, Mode::Normal));
        assert!((idle.shade() - 0.25).abs() < 1e-6);
        assert!(!idle.update(12.5, &config, Mode::Normal));
        assert_eq!(idle.shade(), 0.5);
        // With no motion it is there at once.
        idle.dim(true);
        assert!(!idle.update(20.0, &config, Mode::Off));
        assert_eq!(idle.shade(), 0.5);
        idle.dim(false);
        assert_eq!(idle.shade(), 0.0);
    }

    #[test]
    fn the_config_takes_its_steps_and_refuses_what_makes_no_sense() {
        let read = |text: &str| toml::from_str::<config::Config>(text).map(|config| config.idle);
        let idle = read("[idle]\ndim = 2\nlock = 3\nscreens_off = 4\nsuspend = 9\n").unwrap();
        assert_eq!((idle.dim, idle.lock, idle.screens_off, idle.suspend), (2, 3, 4, 9));
        assert_eq!(idle.lock_command, ["yokoso", "lock"]);
        assert!(read("[idle]\nlock = -1\n").is_err());
        assert!(
            read("[idle]\ndim_opacity = 1.5\n")
                .unwrap_err()
                .to_string()
                .contains("between 0 and 1")
        );
        assert!(read("[idle]\ndim_fade = -1.0\n").is_err());
        assert!(
            read("[idle]\nlock_command = []\n")
                .unwrap_err()
                .to_string()
                .contains("program")
        );
        assert!(read("[idle]\nsleep = 3\n").is_err());
    }
}
