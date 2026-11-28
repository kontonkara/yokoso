//! The user's idleness, as the compositor tells it (ext-idle-notify-v1): the
//! shell sets timers, each a time with nothing from the user, and hears when
//! one goes off and when the user is back. Nothing is counted here and
//! nothing polls: the compositor does the counting, and at rest there is not
//! a wakeup.

use std::time::Duration;

use smithay_client_toolkit::{
    dispatch2::Dispatch2,
    reexports::{
        client::{Connection, Proxy, QueueHandle, globals::GlobalList, protocol::wl_seat::WlSeat},
        protocols::ext::idle_notify::v1::client::{
            ext_idle_notification_v1::{self, ExtIdleNotificationV1},
            ext_idle_notifier_v1::ExtIdleNotifierV1,
        },
    },
};

use crate::{
    app::{App, Shell, Ui},
    scale::{Silent, silent},
};

mod timers;

use timers::Timers;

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

    /// Whether it is counted by input alone: asked so, and the compositor
    /// can. Else inhibitors hold it off.
    fn input_alone(&self, support: IdleSupport) -> bool {
        !self.respects_inhibitors && support == IdleSupport::Full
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
/// one, and the shell's timers.
pub struct Idle {
    notifier: Option<ExtIdleNotifierV1>,
    /// The seat whose idleness is told: the first there is.
    seat: Option<WlSeat>,
    timers: Timers<ExtIdleNotificationV1>,
}

impl Idle {
    pub(crate) fn bind<S: Shell>(globals: &GlobalList, qh: &QueueHandle<App<S>>) -> Self {
        let notifier: Option<ExtIdleNotifierV1> = globals.bind(qh, 1..=2, Silent).ok();
        tracing::debug!(version = notifier.as_ref().map(Proxy::version), "idle notifier");
        Self {
            notifier,
            seat: None,
            timers: Timers::default(),
        }
    }

    /// Has the compositor count for every timer nothing counts for yet,
    /// where there is a notifier and a seat.
    fn watch<S: Shell>(&mut self, qh: &QueueHandle<App<S>>) {
        let (Some(notifier), Some(seat)) = (&self.notifier, &self.seat) else {
            return;
        };
        let support = IdleSupport::of(Some(notifier.version()));
        self.timers.watch(|id, serial, timer| {
            let of = IdleOf { id, serial };
            if timer.input_alone(support) {
                notifier.get_input_idle_notification(timer.millis(), seat, qh, of)
            } else {
                notifier.get_idle_notification(timer.millis(), seat, qh, of)
            }
        });
    }
}

impl<S: Shell> Ui<S> {
    /// What the compositor can tell of idleness: for the shell to say where
    /// its timers will never go off.
    pub fn idle_support(&self) -> IdleSupport {
        IdleSupport::of(self.idle.notifier.as_ref().map(Proxy::version))
    }

    /// Sets the timer `id`, or with None drops it. The shell hears of it in
    /// `Shell::idle`. One set as it is already goes on counting; one changed
    /// starts anew from now, and if it was idle, as one dropped while idle,
    /// its `Resumed` comes before the loop rests again.
    pub fn set_idle_timer(&mut self, id: IdleId, timer: Option<IdleTimer>) {
        let left = match timer {
            Some(timer) => self.idle.timers.set(id, timer),
            None => self.idle.timers.remove(id),
        };
        let Some(left) = left else { return };
        if let Some(watch) = left.watch {
            watch.destroy();
        }
        if left.idle {
            self.idle_resumed(id);
        }
        if self.idle.seat.is_none() {
            self.idle.seat = self.seats().into_iter().next();
        }
        self.idle.watch(&self.qh);
    }

    /// The timers set, as they are now.
    pub fn idle_timers(&self) -> Vec<IdleInfo> {
        self.idle.timers.info()
    }

    /// A seat came: timers that waited for one count on it.
    pub(crate) fn idle_seat(&mut self) {
        if self.idle.seat.is_none() {
            self.idle.seat = self.seats().into_iter().next();
            self.idle.watch(&self.qh);
        }
    }

    /// `gone` is going. If idleness was told by it, what was idle is back,
    /// and every timer starts anew on another seat, once there is one.
    pub(crate) fn idle_seat_gone(&mut self, gone: &WlSeat) {
        if self.idle.seat.as_ref() != Some(gone) {
            return;
        }
        let (watches, idle) = self.idle.timers.unwatch();
        for watch in watches {
            watch.destroy();
        }
        for id in idle {
            self.idle_resumed(id);
        }
        // The one going is still among them.
        self.idle.seat = self.seats().into_iter().find(|seat| seat != gone);
        self.idle.watch(&self.qh);
    }

    /// Tells the shell `id` is back, though the compositor did not say so:
    /// once what the loop is at is done, as the shell may be the one asking.
    fn idle_resumed(&self, id: IdleId) {
        self.handle
            .insert_idle(move |app| app.shell.idle(&mut app.ui, id, IdleEvent::Resumed));
    }
}

silent!(ExtIdleNotifierV1);

/// For the object that counts for a timer: which timer, and which making of
/// it.
pub struct IdleOf {
    id: IdleId,
    serial: u32,
}

impl<S: Shell> Dispatch2<ExtIdleNotificationV1, App<S>> for IdleOf {
    fn event(
        &self,
        app: &mut App<S>,
        _: &ExtIdleNotificationV1,
        event: ext_idle_notification_v1::Event,
        _: &Connection,
        _: &QueueHandle<App<S>>,
    ) {
        let said = match event {
            ext_idle_notification_v1::Event::Idled => IdleEvent::Idled,
            ext_idle_notification_v1::Event::Resumed => IdleEvent::Resumed,
            _ => return,
        };
        if app.ui.idle.timers.heard(self.id, self.serial, said == IdleEvent::Idled) {
            app.shell.idle(&mut app.ui, self.id, said);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_alone_is_counted_only_where_asked_and_told() {
        let (held, input) = (
            IdleTimer::new(Duration::from_secs(1)),
            IdleTimer::input_only(Duration::from_secs(1)),
        );
        assert!(input.input_alone(IdleSupport::Full));
        // An older notifier: it falls back to what inhibitors hold off.
        assert!(!input.input_alone(IdleSupport::Inhibited));
        assert!(!held.input_alone(IdleSupport::Full));
        assert!(!held.input_alone(IdleSupport::Inhibited));
    }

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
