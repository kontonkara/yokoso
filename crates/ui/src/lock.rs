//! The session's lock, by the compositor's own protocol
//! (ext-session-lock-v1): the shell asks, the compositor locks, and from then
//! on nothing but the lock's surfaces, one an output, shows or takes input,
//! until the shell lets go on purpose. A locker that dies leaves the session
//! locked: that is the compositor's to keep, and nothing here undoes it.

use smithay_client_toolkit::{
    dispatch2::Dispatch2,
    reexports::client::{
        Connection, QueueHandle,
        globals::GlobalList,
        protocol::{wl_callback, wl_output, wl_surface},
    },
    session_lock::{
        SessionLock, SessionLockHandler, SessionLockState, SessionLockSurface, SessionLockSurfaceConfigure,
    },
};

use crate::app::{App, Shell, Ui};

/// Where the lock asked of the compositor stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LockState {
    /// None of ours: never asked for, refused, taken away or let go.
    #[default]
    None,
    /// Asked for; the compositor has yet to answer.
    Asked,
    /// Held: only the lock's surfaces show and take input.
    Locked,
}

/// What became of a lock, as the shell is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockEvent {
    /// The session is locked: every output has shown a locked frame, and
    /// nothing of what was on them can be seen. Only from here on is it safe
    /// to go on to what counted on the lock, as sleep.
    Locked,
    /// The compositor will not lock: another locker holds the session, or
    /// it says no.
    Denied,
    /// The compositor took away a lock that was held: the session is its to
    /// open, by a way of its own.
    Lost,
    /// The compositor has heard the unlock: the session is open. A locker
    /// that is done may go now, and not before: one gone sooner could leave
    /// the session locked.
    Unlocked,
}

/// The lock as it goes: the shell's asking and the compositor's answers
/// move it on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Idle,
    /// Asked for. `let_go`: the shell asked to unlock before the answer
    /// came. A lock may be given up only once the compositor has said which
    /// way it went: the wrong word for it is a protocol error, and that
    /// would end a locker whose lock holds.
    Asked {
        let_go: bool,
    },
    Locked,
}

/// What moves a lock on: the shell's two, then the compositor's two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum On {
    Lock,
    Unlock,
    Locked,
    Finished,
}

/// What a step asks of the compositor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Request {
    /// A lock.
    Lock,
    /// `unlock_and_destroy`: the only way out of a lock that held.
    Unlock,
    /// `destroy`: the only way out of one that never did.
    Destroy,
}

impl Phase {
    /// The phase after `on`, what to ask of the compositor for it, and what
    /// the shell is to be told.
    fn step(self, on: On) -> (Phase, Option<Request>, Option<LockEvent>) {
        match (self, on) {
            (Phase::Idle, On::Lock) => (Phase::Asked { let_go: false }, Some(Request::Lock), None),
            // Wanted after all.
            (Phase::Asked { .. }, On::Lock) => (Phase::Asked { let_go: false }, None, None),
            (Phase::Asked { .. }, On::Unlock) => (Phase::Asked { let_go: true }, None, None),
            (Phase::Asked { let_go: false }, On::Locked) => (Phase::Locked, None, Some(LockEvent::Locked)),
            (Phase::Asked { let_go: true }, On::Locked) => {
                (Phase::Idle, Some(Request::Unlock), Some(LockEvent::Unlocked))
            }
            (Phase::Asked { .. }, On::Finished) => (Phase::Idle, Some(Request::Destroy), Some(LockEvent::Denied)),
            (Phase::Locked, On::Unlock) => (Phase::Idle, Some(Request::Unlock), Some(LockEvent::Unlocked)),
            // Taken away: the object still wants its own way out.
            (Phase::Locked, On::Finished) => (Phase::Idle, Some(Request::Unlock), Some(LockEvent::Lost)),
            // A lock asked for twice, an unlock with nothing to unlock, word
            // of a lock that is gone already.
            (same, _) => (same, None, None),
        }
    }

    fn state(self) -> LockState {
        match self {
            Phase::Idle => LockState::None,
            Phase::Asked { .. } => LockState::Asked,
            Phase::Locked => LockState::Locked,
        }
    }
}

/// The process's lock: the protocol, where the compositor has it, and the
/// lock asked for or held.
pub struct Lock {
    manager: SessionLockState,
    conn: Connection,
    phase: Phase,
    /// The lock itself, from when it is asked for until it is given up.
    held: Option<SessionLock>,
}

impl Lock {
    pub(crate) fn bind<S: Shell>(globals: &GlobalList, qh: &QueueHandle<App<S>>, conn: &Connection) -> Self {
        Self {
            manager: SessionLockState::new(globals, qh),
            conn: conn.clone(),
            phase: Phase::default(),
            held: None,
        }
    }
}

impl Lock {
    /// The lock's surface on `output`, of `wl`: one an output and no more,
    /// which the protocol holds us to, and only while there is a lock.
    /// `wl` is given up where there is to be none.
    pub(crate) fn surface<S: Shell>(
        &self,
        wl: wl_surface::WlSurface,
        output: Option<&wl_output::WlOutput>,
        taken: bool,
        qh: &QueueHandle<App<S>>,
    ) -> Result<SessionLockSurface, String> {
        let why = match (&self.held, output) {
            (Some(lock), Some(output)) if !taken => return Ok(lock.create_lock_surface(wl, output, qh)),
            (None, _) => "the session is not being locked",
            (_, None) => "no such output",
            _ => "the output has its lock surface already",
        };
        wl.destroy();
        Err(why.into())
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        // The process goes with a lock asked for or held: not a word of it
        // to the compositor, which keeps the session locked.
        if let Some(lock) = self.held.take() {
            std::mem::forget(lock);
        }
    }
}

impl<S: Shell> Ui<S> {
    /// Asks the compositor to lock the session. `Shell::lock_event` hears
    /// what comes of it: `Locked`, or `Denied`. From here until the lock is
    /// gone the shell lists a `Spec::Lock` for every output, asked for them
    /// again as outputs come and go. An error where the compositor has no
    /// such protocol.
    pub fn lock(&mut self) -> Result<(), String> {
        self.lock_step(On::Lock).map(drop)
    }

    /// Lets the lock go, and the session opens: for the shell to ask only
    /// once whoever sits there has shown who they are. `Unlocked` comes when
    /// the compositor has heard. A lock still unanswered is let go as soon
    /// as it holds.
    pub fn unlock(&mut self) {
        let _ = self.lock_step(On::Unlock);
    }

    pub fn lock_state(&self) -> LockState {
        self.lock.phase.state()
    }

    /// Moves the lock on by `on` and asks of the compositor what that
    /// takes. What the shell is to be told at once comes back; `Unlocked`
    /// comes by itself, later.
    fn lock_step(&mut self, on: On) -> Result<Option<LockEvent>, String> {
        let (phase, request, event) = self.lock.phase.step(on);
        match request {
            Some(Request::Lock) => {
                let lock = self
                    .lock
                    .manager
                    .lock(&self.qh)
                    .map_err(|_| "the compositor has no session lock (ext-session-lock-v1)")?;
                self.lock.held = Some(lock);
                // Its surfaces at once, not when it holds: the compositor
                // waits a little for them, to lock with no blank frame.
                self.refresh_surfaces();
            }
            Some(Request::Unlock) => {
                if let Some(lock) = self.lock.held.take() {
                    lock.unlock();
                }
                self.drop_lock_surfaces();
            }
            Some(Request::Destroy) => {
                // Dropped: the last of it gone, it destroys itself.
                self.lock.held = None;
                self.drop_lock_surfaces();
            }
            None => {}
        }
        if phase.state() != self.lock.phase.state() {
            tracing::info!(state = ?phase.state(), "session lock");
        }
        self.lock.phase = phase;
        if event == Some(LockEvent::Unlocked) {
            // Told once the compositor has answered what comes after the
            // unlock: it has heard the unlock by then.
            self.lock.conn.display().sync(&self.qh, Heard);
            return Ok(None);
        }
        Ok(event)
    }
}

/// The round trip after an unlock.
struct Heard;

impl<S: Shell> Dispatch2<wl_callback::WlCallback, App<S>> for Heard {
    fn event(
        &self,
        app: &mut App<S>,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        _: &Connection,
        _: &QueueHandle<App<S>>,
    ) {
        // Asked for again meanwhile: the unlock is old news.
        if app.ui.lock.phase == Phase::Idle {
            app.shell.lock_event(&mut app.ui, LockEvent::Unlocked);
        }
    }
}

impl<S: Shell> App<S> {
    fn lock_heard(&mut self, on: On) {
        if let Ok(Some(event)) = self.ui.lock_step(on) {
            self.shell.lock_event(&mut self.ui, event);
        }
    }
}

impl<S: Shell> SessionLockHandler for App<S> {
    fn locked(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        self.lock_heard(On::Locked);
    }

    fn finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        self.lock_heard(On::Finished);
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: SessionLockSurface,
        configure: SessionLockSurfaceConfigure,
        _: u32,
    ) {
        self.ui.lock_sized(surface.wl_surface(), configure.new_size);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The phase after each of `steps`, with what the last one asked and told.
    fn after(steps: &[On]) -> (Phase, Option<Request>, Option<LockEvent>) {
        steps
            .iter()
            .fold((Phase::Idle, None, None), |(phase, _, _), on| phase.step(*on))
    }

    #[test]
    fn a_lock_is_asked_for_held_and_let_go() {
        assert_eq!(
            after(&[On::Lock]),
            (Phase::Asked { let_go: false }, Some(Request::Lock), None)
        );
        assert_eq!(
            after(&[On::Lock, On::Locked]),
            (Phase::Locked, None, Some(LockEvent::Locked))
        );
        assert_eq!(
            after(&[On::Lock, On::Locked, On::Unlock]),
            (Phase::Idle, Some(Request::Unlock), Some(LockEvent::Unlocked))
        );
        // And again, from the start.
        assert_eq!(
            after(&[On::Lock, On::Locked, On::Unlock, On::Lock]).1,
            Some(Request::Lock)
        );
    }

    #[test]
    fn a_lock_refused_is_destroyed_and_one_taken_away_unlocked() {
        // The two ways out are never mixed: each is an error for the other.
        assert_eq!(
            after(&[On::Lock, On::Finished]),
            (Phase::Idle, Some(Request::Destroy), Some(LockEvent::Denied))
        );
        assert_eq!(
            after(&[On::Lock, On::Locked, On::Finished]),
            (Phase::Idle, Some(Request::Unlock), Some(LockEvent::Lost))
        );
    }

    #[test]
    fn a_lock_let_go_before_its_answer_waits_for_it() {
        // Nothing is said to the compositor until it has answered.
        assert_eq!(
            after(&[On::Lock, On::Unlock]),
            (Phase::Asked { let_go: true }, None, None)
        );
        assert_eq!(
            after(&[On::Lock, On::Unlock, On::Locked]),
            (Phase::Idle, Some(Request::Unlock), Some(LockEvent::Unlocked))
        );
        assert_eq!(
            after(&[On::Lock, On::Unlock, On::Finished]),
            (Phase::Idle, Some(Request::Destroy), Some(LockEvent::Denied))
        );
        // Asked for once more before the answer: wanted after all.
        assert_eq!(
            after(&[On::Lock, On::Unlock, On::Lock, On::Locked]),
            (Phase::Locked, None, Some(LockEvent::Locked))
        );
    }

    #[test]
    fn nothing_is_asked_twice_or_of_no_lock() {
        for steps in [
            &[On::Unlock][..],
            &[On::Locked],
            &[On::Finished],
            &[On::Lock, On::Lock],
            &[On::Lock, On::Locked, On::Lock],
            &[On::Lock, On::Locked, On::Locked],
            &[On::Lock, On::Locked, On::Unlock, On::Unlock],
            &[On::Lock, On::Locked, On::Unlock, On::Finished],
            &[On::Lock, On::Finished, On::Finished],
        ] {
            let (_, request, event) = after(steps);
            assert_eq!((request, event), (None, None), "{steps:?}");
        }
    }

    #[test]
    fn the_state_shown_is_the_phase() {
        assert_eq!(after(&[]).0.state(), LockState::None);
        assert_eq!(after(&[On::Lock]).0.state(), LockState::Asked);
        assert_eq!(after(&[On::Lock, On::Unlock]).0.state(), LockState::Asked);
        assert_eq!(after(&[On::Lock, On::Locked]).0.state(), LockState::Locked);
    }
}
