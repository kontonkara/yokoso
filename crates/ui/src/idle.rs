//! The user's idleness, as the compositor tells it (ext-idle-notify-v1): the
//! shell sets timers, each a time with nothing from the user, and hears when
//! one goes off and when the user is back. Nothing is counted here and
//! nothing polls: the compositor does the counting, and at rest there is not
//! a wakeup.

use std::time::Duration;

#[cfg(test)]
mod timers;

/// The shell's own name for one of its timers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IdleId(pub u32);

/// What the shell hears of a timer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdleEvent {
    /// Nothing from the user for as long as the timer says.
    Idled,
    /// The user is back. Every `Idled` is followed by one: also when the
    /// timer is replaced or dropped while idle, or its seat goes.
    Resumed,
}

/// A timer: how long with nothing from the user until it goes off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdleTimer {
    pub after: Duration,
    /// Whether what asks the screen to stay on, as a video playing, holds it
    /// off: an idle inhibitor. False counts input alone, where the
    /// compositor can.
    pub respects_inhibitors: bool,
}

/// A timer as it is now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdleInfo {
    pub id: IdleId,
    pub timer: IdleTimer,
    pub idle: bool,
    /// The compositor counts for it: not so while there is no seat, or where
    /// the compositor cannot tell idleness at all.
    pub watched: bool,
}

impl IdleTimer {
    /// Held off by inhibitors: what dims, locks and sleeps.
    pub fn new(after: Duration) -> Self {
        Self {
            after,
            respects_inhibitors: true,
        }
    }

    /// Of input alone, whatever asks the screen to stay on.
    pub fn input_only(after: Duration) -> Self {
        Self {
            after,
            respects_inhibitors: false,
        }
    }

    /// Its time as the protocol takes it: whole milliseconds, a part of one
    /// counted whole, and the most it can say for anything longer.
    pub fn millis(&self) -> u32 {
        let whole = self.after.as_millis() + u128::from(!self.after.subsec_nanos().is_multiple_of(1_000_000));
        u32::try_from(whole).unwrap_or(u32::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_timer_says_its_time_in_whole_milliseconds() {
        assert_eq!(IdleTimer::new(Duration::from_secs(300)).millis(), 300_000);
        assert_eq!(IdleTimer::new(Duration::ZERO).millis(), 0);
        // A part of a millisecond is not cut off: never earlier than asked.
        assert_eq!(IdleTimer::new(Duration::from_micros(1500)).millis(), 2);
        // More than the protocol can say is the most it can.
        assert_eq!(IdleTimer::new(Duration::from_secs(u64::MAX)).millis(), u32::MAX);
    }

    #[test]
    fn a_timer_respects_inhibitors_unless_it_is_of_input_alone() {
        assert!(IdleTimer::new(Duration::from_secs(1)).respects_inhibitors);
        assert!(!IdleTimer::input_only(Duration::from_secs(1)).respects_inhibitors);
    }
}
