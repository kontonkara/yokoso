//! The idle timers the shell has set, apart from Wayland: which there are,
//! which of them is idle, and what is owed when one changes.

use super::{IdleId, IdleInfo, IdleTimer};

/// The timers, each with `N`, the compositor's object that counts for it.
pub(crate) struct Timers<N> {
    slots: Vec<Slot<N>>,
    /// How many were made so far: the last one's serial.
    made: u32,
}

struct Slot<N> {
    id: IdleId,
    timer: IdleTimer,
    /// Which making of the timer this is. One replaced gets a new serial, so
    /// what the compositor still says of the old is not taken for the new.
    serial: u32,
    idle: bool,
    /// What counts for it, once there is a seat to count on.
    watch: Option<N>,
}

/// What a timer replaced or dropped leaves behind.
#[derive(Debug, PartialEq)]
pub(crate) struct Left<N> {
    /// What counted for it, to be destroyed.
    pub watch: Option<N>,
    /// It was idle: the shell is owed its `Resumed`.
    pub idle: bool,
}

impl<N> Default for Timers<N> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            made: 0,
        }
    }
}

impl<N> Timers<N> {
    /// Sets `id` to `timer`. None where it is that already: it goes on
    /// counting. Else it starts anew, not idle and with nothing counting for
    /// it yet, and what it was before is given back.
    pub fn set(&mut self, id: IdleId, timer: IdleTimer) -> Option<Left<N>> {
        let slot = match self.slots.iter().position(|slot| slot.id == id) {
            Some(at) if self.slots[at].timer == timer => return None,
            Some(at) => &mut self.slots[at],
            None => {
                self.slots.push(Slot {
                    id,
                    timer,
                    serial: 0,
                    idle: false,
                    watch: None,
                });
                self.slots.last_mut().expect("pushed just now")
            }
        };
        self.made += 1;
        let left = Left {
            watch: slot.watch.take(),
            idle: slot.idle,
        };
        slot.timer = timer;
        slot.serial = self.made;
        slot.idle = false;
        Some(left)
    }

    /// Drops `id`. None where there was none.
    pub fn remove(&mut self, id: IdleId) -> Option<Left<N>> {
        let at = self.slots.iter().position(|slot| slot.id == id)?;
        let slot = self.slots.remove(at);
        Some(Left {
            watch: slot.watch,
            idle: slot.idle,
        })
    }

    /// Has `make` give every timer nothing counts for what will: its id,
    /// its serial and the timer go in.
    pub fn watch(&mut self, mut make: impl FnMut(IdleId, u32, &IdleTimer) -> N) {
        for slot in self.slots.iter_mut().filter(|slot| slot.watch.is_none()) {
            slot.watch = Some(make(slot.id, slot.serial, &slot.timer));
        }
    }

    /// Nothing counts for any timer any more, as when the seat goes: what
    /// did, to be destroyed, and the timers that were idle, each owed its
    /// `Resumed`. All start anew when watched again.
    pub fn unwatch(&mut self) -> (Vec<N>, Vec<IdleId>) {
        let mut watches = Vec::new();
        let mut idle = Vec::new();
        for slot in &mut self.slots {
            watches.extend(slot.watch.take());
            if slot.idle {
                idle.push(slot.id);
            }
            self.made += 1;
            slot.serial = self.made;
            slot.idle = false;
        }
        (watches, idle)
    }

    /// The compositor says the timer `id`, made as `serial`, is idle, or is
    /// not. True where that is news for the shell: of a timer still there, as
    /// it is made now, and not what it was already.
    pub fn heard(&mut self, id: IdleId, serial: u32, idle: bool) -> bool {
        match self
            .slots
            .iter_mut()
            .find(|slot| slot.id == id && slot.serial == serial)
        {
            Some(slot) if slot.idle != idle => {
                slot.idle = idle;
                true
            }
            _ => false,
        }
    }

    /// The timers as they are now, in the order they were first set.
    pub fn info(&self) -> Vec<IdleInfo> {
        self.slots
            .iter()
            .map(|slot| IdleInfo {
                id: slot.id,
                timer: slot.timer,
                idle: slot.idle,
                watched: slot.watch.is_some(),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    const DIM: IdleId = IdleId(1);
    const LOCK: IdleId = IdleId(2);

    fn secs(seconds: u64) -> IdleTimer {
        IdleTimer::new(Duration::from_secs(seconds))
    }

    /// The timers with what counts for each named by its serial, as the
    /// compositor's objects would be.
    fn watched(timers: &mut Timers<u32>) {
        timers.watch(|_, serial, _| serial);
    }

    /// The serial `id` is made as now.
    fn serial(timers: &Timers<u32>, id: IdleId) -> u32 {
        let slot = timers.slots.iter().find(|slot| slot.id == id);
        slot.expect("set").serial
    }

    /// What a timer set or dropped is to leave.
    fn left(watch: Option<u32>, idle: bool) -> Option<Left<u32>> {
        Some(Left { watch, idle })
    }

    fn idle(timers: &Timers<u32>, id: IdleId) -> bool {
        timers.info().iter().any(|info| info.id == id && info.idle)
    }

    #[test]
    fn a_timer_set_as_it_is_goes_on_counting() {
        let mut timers = Timers::<u32>::default();
        assert_eq!(timers.set(DIM, secs(60)), left(None, false));
        watched(&mut timers);
        let made = serial(&timers, DIM);
        assert!(timers.heard(DIM, made, true));
        // The same again: nothing to do, and it stays idle.
        assert_eq!(timers.set(DIM, secs(60)), None);
        assert_eq!(serial(&timers, DIM), made);
        assert!(idle(&timers, DIM));
        assert!(timers.info()[0].watched);
    }

    #[test]
    fn a_timer_changed_starts_anew_and_owes_a_resumed_if_it_was_idle() {
        let mut timers = Timers::<u32>::default();
        timers.set(DIM, secs(60));
        watched(&mut timers);
        let old = serial(&timers, DIM);
        // Changed while the user is there: only the old object to destroy.
        assert_eq!(timers.set(DIM, secs(90)), left(Some(old), false));
        watched(&mut timers);
        let made = serial(&timers, DIM);
        assert_ne!(made, old);
        assert!(timers.heard(DIM, made, true));
        // Changed while idle: the shell is owed its resumed, and the new one
        // is not idle until the compositor says so.
        assert_eq!(timers.set(DIM, secs(30)), left(Some(made), true));
        assert!(!idle(&timers, DIM));
        assert!(!timers.info()[0].watched);
        assert_eq!(timers.info()[0].timer, secs(30));
    }

    #[test]
    fn what_is_said_of_a_timer_as_it_was_before_is_not_heard() {
        let mut timers = Timers::<u32>::default();
        timers.set(DIM, secs(60));
        watched(&mut timers);
        let old = serial(&timers, DIM);
        timers.set(DIM, secs(30));
        watched(&mut timers);
        // The old object's last words come after it was replaced.
        assert!(!timers.heard(DIM, old, true));
        assert!(!idle(&timers, DIM));
        let made = serial(&timers, DIM);
        assert!(timers.heard(DIM, made, true));
        assert!(!timers.heard(DIM, old, false));
        assert!(idle(&timers, DIM));
    }

    #[test]
    fn only_news_is_heard() {
        let mut timers = Timers::<u32>::default();
        timers.set(DIM, secs(60));
        watched(&mut timers);
        let made = serial(&timers, DIM);
        // Back before ever idle, idle twice, back twice: each once at most.
        assert!(!timers.heard(DIM, made, false));
        assert!(timers.heard(DIM, made, true));
        assert!(!timers.heard(DIM, made, true));
        assert!(timers.heard(DIM, made, false));
        assert!(!timers.heard(DIM, made, false));
        // A timer there is none of says nothing.
        assert!(!timers.heard(LOCK, made, true));
    }

    #[test]
    fn a_timer_dropped_while_idle_owes_a_resumed() {
        let mut timers = Timers::<u32>::default();
        timers.set(DIM, secs(60));
        timers.set(LOCK, secs(300));
        watched(&mut timers);
        let (dim, lock) = (serial(&timers, DIM), serial(&timers, LOCK));
        assert!(timers.heard(LOCK, lock, true));
        assert_eq!(timers.remove(LOCK), left(Some(lock), true));
        assert_eq!(timers.remove(DIM), left(Some(dim), false));
        assert_eq!(timers.remove(DIM), None);
        assert!(timers.info().is_empty());
        // Its object's last words find no timer.
        assert!(!timers.heard(LOCK, lock, false));
    }

    #[test]
    fn timers_wait_for_a_seat_and_are_watched_once() {
        let mut timers = Timers::<u32>::default();
        timers.set(DIM, secs(60));
        timers.set(LOCK, secs(300));
        assert!(timers.info().iter().all(|info| !info.watched));
        let mut asked = Vec::new();
        timers.watch(|id, serial, timer| {
            asked.push((id, *timer));
            serial
        });
        assert_eq!(asked, [(DIM, secs(60)), (LOCK, secs(300))]);
        // Those watched already are left alone.
        timers.set(LOCK, secs(600));
        let mut again = Vec::new();
        timers.watch(|id, serial, _| {
            again.push(id);
            serial
        });
        assert_eq!(again, [LOCK]);
    }

    #[test]
    fn a_seat_gone_resumes_what_was_idle_and_all_start_anew() {
        let mut timers = Timers::<u32>::default();
        timers.set(DIM, secs(60));
        timers.set(LOCK, secs(300));
        watched(&mut timers);
        let (dim, lock) = (serial(&timers, DIM), serial(&timers, LOCK));
        assert!(timers.heard(DIM, dim, true));
        let (watches, resumed) = timers.unwatch();
        assert_eq!(watches, [dim, lock]);
        assert_eq!(resumed, [DIM]);
        assert!(timers.info().iter().all(|info| !info.idle && !info.watched));
        // What the gone seat's objects still say is not heard.
        assert!(!timers.heard(LOCK, lock, true));
        // On another seat they count again, as new.
        watched(&mut timers);
        let anew = serial(&timers, LOCK);
        assert_ne!(anew, lock);
        assert!(timers.heard(LOCK, anew, true));
    }
}
