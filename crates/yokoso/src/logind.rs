//! logind, on the system bus: this session's Lock signal, the word that the
//! machine is about to sleep, which a delay held here keeps back until the
//! session has locked, the hints of whether the session idles or is locked,
//! and the machine's power: sleep, restart, off. All of it asked without
//! waiting on it; nothing is asked on a timer.

use std::time::Duration;

use futures_util::{StreamExt, stream::select_all};
use zbus::{Connection, MatchRule, MessageStream, OwnedFd, OwnedObjectPath, Proxy};

const LOGIND: &str = "org.freedesktop.login1";
const PATH: &str = "/org/freedesktop/login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";
const SESSION: &str = "org.freedesktop.login1.Session";

/// How long a lock that was started may take to say it is up before sleep
/// is let through anyway: a lock that never says so must not keep the
/// machine awake. One that says so, as the lock screen does, is heard at
/// once and sleep goes then.
const PATIENCE: Duration = Duration::from_secs(5);

/// What logind says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    /// The session, as logind names it; none while logind is not there.
    Session(Option<String>),
    /// The session is to lock: `loginctl lock-session`, or a lid closing.
    Lock,
    /// The machine is about to sleep, or has woken.
    Sleep(bool),
    /// Whether sleep is held back now, until the session has locked.
    Inhibitor(bool),
}

/// What the shell asks of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// The lock was started, or is not wanted: sleep may come on the lock's
    /// word, or a time after the start if it says nothing.
    Ready(bool),
    /// Whether the session idles, for logind to tell whoever asks.
    IdleHint(bool),
    /// Whether the session is locked.
    #[allow(dead_code)] // The lock screen's to say.
    LockedHint(bool),
}

/// What the machine can be asked to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)] // The session menu's to ask, all but the first.
pub enum Power {
    Suspend,
    Hibernate,
    Reboot,
    Off,
}

impl Power {
    /// logind's method for it.
    pub fn method(self) -> &'static str {
        match self {
            Self::Suspend => "Suspend",
            Self::Hibernate => "Hibernate",
            Self::Reboot => "Reboot",
            Self::Off => "PowerOff",
        }
    }
}

/// Asks logind for `what`, on a thread of its own. Never interactive: no
/// password is asked for, and what the user may not do is refused.
pub fn power(what: Power) {
    let spawned = std::thread::Builder::new().name("logind-power".into()).spawn(move || {
        let done = zbus::block_on(async {
            let bus = Connection::system().await?;
            let manager = Proxy::new(&bus, LOGIND, PATH, MANAGER).await?;
            manager.call_method(what.method(), &(false,)).await.map(drop)
        });
        match done {
            Ok(()) => tracing::info!(?what, "asked of logind"),
            Err(error) => tracing::warn!(%error, ?what, "logind refused"),
        }
    });
    if let Err(error) = spawned {
        tracing::warn!(%error, "no thread for logind");
    }
}

/// The session is locked, or no longer: said to logind on a thread of its
/// own, for the sleep held back to go, and for whoever asks the machine.
pub fn locked_hint(locked: bool) {
    let spawned = std::thread::Builder::new().name("logind-locked".into()).spawn(move || {
        let done = zbus::block_on(async {
            let bus = Connection::system().await?;
            let manager = Proxy::new(&bus, LOGIND, PATH, MANAGER).await?;
            let path = session(&manager).await?;
            let own = Proxy::new(&bus, LOGIND, path, SESSION).await?;
            own.call_method("SetLockedHint", &(locked,)).await.map(drop)
        });
        if let Err(error) = done {
            tracing::debug!(%error, locked, "the locked hint not taken");
        }
    });
    if let Err(error) = spawned {
        tracing::warn!(%error, "no thread for logind");
    }
}

/// Ends the session: niri quits, asking nothing.
#[allow(dead_code)] // The session menu's to ask.
pub fn log_out() {
    crate::niri::act(serde_json::json!({ "Quit": { "skip_confirmation": true } }));
}

/// The session's object: the one the environment names, else this
/// process's, else the one logind picks for the user.
async fn session(manager: &Proxy<'_>) -> zbus::Result<OwnedObjectPath> {
    if let Some(id) = std::env::var("XDG_SESSION_ID").ok().filter(|id| !id.is_empty())
        && let Ok(path) = manager.call("GetSession", &(id,)).await
    {
        return Ok(path);
    }
    if let Ok(path) = manager.call("GetSessionByPID", &(std::process::id(),)).await {
        return Ok(path);
    }
    manager.call("GetSession", &("auto",)).await
}

/// The delay on sleep: held for as long as what this returns is kept.
async fn delay(manager: &Proxy<'_>) -> Option<OwnedFd> {
    match manager
        .call("Inhibit", &("sleep", "yokoso", "lock before sleep", "delay"))
        .await
    {
        Ok(held) => Some(held),
        Err(error) => {
            tracing::warn!(%error, "sleep is not held back for the lock");
            None
        }
    }
}

enum Wake {
    Lock,
    Sleep(bool),
    /// Something of the session's changed: the lock screen says it is up
    /// by its locked hint.
    Changed,
    Ask(Ask),
    /// The lock was started and has had its time to come up: `tick` names
    /// that sleep, for one given to a sleep since to be ignored.
    Patience(u64),
}

/// Sleep held back goes, the machine about to sleep: says so, and answers
/// whether the shell still listens. Nothing held is nothing to let go.
fn let_go(held: &mut Option<OwnedFd>, sleeping: bool, send: &impl Fn(Said) -> bool) -> bool {
    if sleeping && held.take().is_some() {
        send(Said::Inhibitor(false))
    } else {
        true
    }
}

async fn run(send: &impl Fn(Said) -> bool, asks: async_channel::Receiver<Ask>) -> zbus::Result<()> {
    // Signals on a connection of their own, as the other services': a burst
    // of them can't hold back the replies.
    let listening = Connection::system().await?;
    let bus = Connection::system().await?;
    let manager = Proxy::new(&bus, LOGIND, PATH, MANAGER).await?;
    let path = session(&manager).await?;
    let own = Proxy::new(&bus, LOGIND, path.clone(), SESSION).await?;
    // The session's own words: by its locked hint the lock screen says it
    // is up, and sleep held back for it goes then.
    let changed = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.DBus.Properties")
        .member("PropertiesChanged")
        .path(path.as_str())
        .build()?;
    // Which sleep is waited on: a patience given to one that is over is not
    // taken for the next.
    let (patience, patience_done) = async_channel::unbounded::<u64>();
    let which = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    // Unlock is not listened for: only the lock itself unlocks, by PAM.
    let mut wakes = select_all([
        Proxy::new(&listening, LOGIND, path.clone(), SESSION)
            .await?
            .receive_signal("Lock")
            .await?
            .map(|_| Wake::Lock)
            .boxed(),
        Proxy::new(&listening, LOGIND, PATH, MANAGER)
            .await?
            .receive_signal("PrepareForSleep")
            .await?
            .map(|signal| Wake::Sleep(signal.body().deserialize::<bool>().unwrap_or(false)))
            .boxed(),
        MessageStream::for_match_rule(changed, &listening, None)
            .await?
            .map(|_| Wake::Changed)
            .boxed(),
        asks.map(Wake::Ask).boxed(),
        patience_done.map(Wake::Patience).boxed(),
    ]);
    let mut held = delay(&manager).await;
    let mut sleeping = false;
    if !send(Said::Session(Some(path.to_string()))) || !send(Said::Inhibitor(held.is_some())) {
        return Ok(());
    }
    while let Some(wake) = wakes.next().await {
        let heard = match wake {
            Wake::Lock => send(Said::Lock),
            Wake::Sleep(true) => {
                sleeping = true;
                send(Said::Sleep(true))
            }
            Wake::Sleep(false) => {
                // Awake again: the next sleep waits for the lock too.
                sleeping = false;
                which.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if held.is_none() {
                    held = delay(&manager).await;
                }
                send(Said::Sleep(false)) && send(Said::Inhibitor(held.is_some()))
            }
            Wake::Ask(Ask::Ready(false)) => let_go(&mut held, sleeping, send),
            Wake::Ask(Ask::Ready(true)) => {
                if sleeping && held.is_some() {
                    // The lock is coming up: it says so, or sleep goes all
                    // the same once it has had its time.
                    let tick = which.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                    let patience = patience.clone();
                    let _ = std::thread::Builder::new()
                        .name("logind-patience".into())
                        .spawn(move || {
                            std::thread::sleep(PATIENCE);
                            let _ = patience.send_blocking(tick);
                        });
                }
                true
            }
            Wake::Changed => {
                // The lock screen is up: sleep held back for it goes now.
                let locked = own.get_property::<bool>("LockedHint").await.unwrap_or(false);
                if locked {
                    let_go(&mut held, sleeping, send)
                } else {
                    true
                }
            }
            Wake::Patience(tick) => {
                if tick == which.load(std::sync::atomic::Ordering::SeqCst) {
                    let_go(&mut held, sleeping, send)
                } else {
                    true
                }
            }
            Wake::Ask(Ask::IdleHint(idle)) => {
                if let Err(error) = own.call_method("SetIdleHint", &(idle,)).await {
                    tracing::debug!(%error, "idle hint not taken");
                }
                true
            }
            Wake::Ask(Ask::LockedHint(locked)) => {
                if let Err(error) = own.call_method("SetLockedHint", &(locked,)).await {
                    tracing::debug!(%error, "locked hint not taken");
                }
                true
            }
        };
        if !heard {
            return Ok(());
        }
    }
    Err(zbus::Error::Failure("logind went away".into()))
}

/// Listens to logind on a thread of its own; what the shell asks of it goes
/// in what this returns. Without logind it says there is no session, and
/// tries again a while later.
pub fn listen(send: impl Fn(Said) -> bool + Send + 'static) -> async_channel::Sender<Ask> {
    let (asks, heard) = async_channel::unbounded();
    let spawned = std::thread::Builder::new().name("logind".into()).spawn(move || {
        let mut said = false;
        let mut known = true;
        loop {
            match zbus::block_on(run(&send, heard.clone())) {
                Ok(()) => return,
                Err(error) => {
                    if !said {
                        tracing::warn!(%error, "no logind: no lock on its word, none before sleep");
                        said = true;
                    }
                }
            }
            // Said once, not at each try: nothing wakes for it at rest.
            if known && !(send(Said::Session(None)) && send(Said::Inhibitor(false))) {
                return;
            }
            known = false;
            // What was asked meanwhile is not kept for a logind to come.
            while heard.try_recv().is_ok() {}
            std::thread::sleep(Duration::from_secs(5));
        }
    });
    if let Err(error) = spawned {
        tracing::warn!(%error, "no thread for logind");
    }
    asks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_power_has_logind_s_method() {
        let methods = [Power::Suspend, Power::Hibernate, Power::Reboot, Power::Off].map(Power::method);
        assert_eq!(methods, ["Suspend", "Hibernate", "Reboot", "PowerOff"]);
    }
}
