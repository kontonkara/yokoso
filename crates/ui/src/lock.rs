//! The session's lock, by the compositor's own protocol
//! (ext-session-lock-v1): the shell asks, the compositor locks, and from then
//! on nothing but the lock's surfaces, one an output, shows or takes input,
//! until the shell lets go on purpose. A locker that dies leaves the session
//! locked: that is the compositor's to keep, and nothing here undoes it.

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
