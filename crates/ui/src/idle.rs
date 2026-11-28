//! The user's idleness, as the compositor tells it (ext-idle-notify-v1): the
//! shell sets timers, each a time with nothing from the user, and hears when
//! one goes off and when the user is back. Nothing is counted here and
//! nothing polls: the compositor does the counting, and at rest there is not
//! a wakeup.

use std::time::Duration;

use smithay_client_toolkit::{
    dispatch2::Dispatch2,
    reexports::{
        client::{Connection, Proxy, QueueHandle, globals::GlobalList},
        protocols::ext::idle_notify::v1::client::ext_idle_notifier_v1::ExtIdleNotifierV1,
    },
};

use crate::{
    app::{App, Shell, Ui},
    scale::{Silent, silent},
};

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

/// What the compositor can tell of idleness.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdleSupport {
    /// Nothing: timers are kept, and never go off.
    None,
    /// Only the idleness inhibitors hold off: a timer of input alone is held
    /// off by them as the others are.
    Inhibited,
    /// Both kinds.
    Full,
}

impl IdleSupport {
    /// By the version of the compositor's notifier, where it has one: input
    /// alone is told from the second on.
    fn of(version: Option<u32>) -> Self {
        match version {
            None => Self::None,
            Some(1) => Self::Inhibited,
            Some(_) => Self::Full,
        }
    }
}

/// The process's side of idleness: the compositor's notifier, where it has
/// one.
pub struct Idle {
    notifier: Option<ExtIdleNotifierV1>,
}

impl Idle {
    pub(crate) fn bind<S: Shell>(globals: &GlobalList, qh: &QueueHandle<App<S>>) -> Self {
        let notifier: Option<ExtIdleNotifierV1> = globals.bind(qh, 1..=2, Silent).ok();
        tracing::debug!(version = notifier.as_ref().map(Proxy::version), "idle notifier");
        Self { notifier }
    }
}

impl<S: Shell> Ui<S> {
    /// What the compositor can tell of idleness: for the shell to say where
    /// its timers will never go off.
    pub fn idle_support(&self) -> IdleSupport {
        IdleSupport::of(self.idle.notifier.as_ref().map(Proxy::version))
    }
}

silent!(ExtIdleNotifierV1);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notifier_says_what_can_be_told() {
        assert_eq!(IdleSupport::of(None), IdleSupport::None);
        assert_eq!(IdleSupport::of(Some(1)), IdleSupport::Inhibited);
        assert_eq!(IdleSupport::of(Some(2)), IdleSupport::Full);
    }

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
