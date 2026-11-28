//! logind for the stand, on the bus it is given as the system's: the
//! manager, which takes inhibitors and only notes the asks to sleep or to
//! power off, and the one session there is, number 1, whose lock and hints
//! a test reads back.
//!
//! A test starts it in its `.before.sh`, so that the shell finds it there,
//! and waits for the name:
//!
//!   "$(dirname "$binary")/examples/fake_logind" >"$out/fake_logind.log" 2>&1 &
//!   others="${others:-} $!"
//!   busctl --system status org.freedesktop.login1    (until it answers)
//!
//! then drives it through `org.yokoso.Stand`, beside the manager:
//!
//!   logind() { busctl --system call org.freedesktop.login1 /org/freedesktop/login1 org.yokoso.Stand "$@"; }
//!   logind Lock                      the session's Lock signal, as loginctl lock-session sends it
//!   logind Unlock
//!   logind PrepareForSleep b true    then false, on waking
//!   logind PrepareForShutdown b true
//!   logind Can ss Hibernate no       what CanHibernate answers; all say yes at first
//!   logind Calls                     the calls taken so far, the oldest first
//!   logind Clear
//!
//! Suspend, PowerOff and the rest are noted and nothing more. An inhibitor
//! is a real pipe: held while the one who took it keeps the descriptor,
//! released when it is closed, both noted; ListInhibitors says those held.
//! The session is at /org/freedesktop/login1/session/_31, and at
//! session/auto and session/self as well, its user at user/_1000 and
//! user/self; the signals go out from _31.

mod stand_in;

use std::{
    collections::HashMap,
    io::Read,
    os::fd::OwnedFd,
    sync::{Arc, Mutex},
};

use stand_in::{Calls, Props, changed, own};
use zbus::{Connection, OwnedObjectPath, fdo, interface, object_server::SignalEmitter};

const NAME: &str = "org.freedesktop.login1";
const ROOT: &str = "/org/freedesktop/login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";
const SESSION: &str = "/org/freedesktop/login1/session/_31";
const SESSION_INTERFACE: &str = "org.freedesktop.login1.Session";
const USER: &str = "/org/freedesktop/login1/user/_1000";
const SEAT: &str = "/org/freedesktop/login1/seat/seat0";
/// What the manager can be asked to do, each with its Can….
const ACTIONS: [&str; 6] = [
    "PowerOff",
    "Reboot",
    "Suspend",
    "Hibernate",
    "HybridSleep",
    "SuspendThenHibernate",
];

/// An inhibitor taken and not yet released.
struct Inhibitor {
    number: u32,
    what: String,
    who: String,
    why: String,
    mode: String,
}

struct State {
    can: HashMap<String, String>,
    inhibitors: Vec<Inhibitor>,
    taken: u32,
    preparing_for_sleep: bool,
    preparing_for_shutdown: bool,
    active: bool,
    locked: bool,
    idle: bool,
}

#[derive(Clone)]
struct Shared {
    state: Arc<Mutex<State>>,
    calls: Calls,
}

fn path(path: &str) -> OwnedObjectPath {
    OwnedObjectPath::try_from(path).expect("a path")
}

impl Shared {
    fn can(&self, action: &str) -> String {
        self.calls.note(format!("Can{action}"));
        let state = self.state.lock().unwrap();
        state.can.get(action).cloned().unwrap_or_else(|| "yes".to_owned())
    }

    /// What the inhibitors held in `mode` keep from happening, as logind
    /// joins it: "sleep:idle".
    fn inhibited(&self, mode: &str) -> String {
        let state = self.state.lock().unwrap();
        let mut what: Vec<&str> = Vec::new();
        for inhibitor in state.inhibitors.iter().filter(|held| held.mode == mode) {
            for one in inhibitor.what.split(':') {
                if !what.contains(&one) {
                    what.push(one);
                }
            }
        }
        what.join(":")
    }
}

/// The manager's two lists of what is inhibited, as they are now.
fn inhibited(shared: &Shared) -> Props {
    Props::from([
        ("BlockInhibited", own(shared.inhibited("block"))),
        ("DelayInhibited", own(shared.inhibited("delay"))),
    ])
}

/// Waits on a thread for the last holder of an inhibitor's pipe to close it,
/// then takes the inhibitor away and says so.
fn released(shared: Shared, bus: Connection, number: u32, mut pipe: std::io::PipeReader) {
    let watched = std::thread::Builder::new()
        .name(format!("inhibitor {number}"))
        .spawn(move || {
            let mut byte = [0u8; 1];
            while matches!(pipe.read(&mut byte), Ok(n) if n > 0) {}
            let gone = {
                let mut state = shared.state.lock().unwrap();
                let at = state.inhibitors.iter().position(|held| held.number == number);
                at.map(|at| state.inhibitors.remove(at))
            };
            if let Some(gone) = gone {
                shared
                    .calls
                    .note(format!("Released {} {} {:?}", gone.what, gone.mode, gone.who));
                zbus::block_on(changed(&bus, ROOT, MANAGER, &inhibited(&shared)));
            }
        });
    if let Err(error) = watched {
        println!("no thread to watch inhibitor {number}: {error}");
    }
}

struct Manager(Shared);

#[interface(name = "org.freedesktop.login1.Manager")]
impl Manager {
    async fn inhibit(
        &self,
        what: String,
        who: String,
        why: String,
        mode: String,
        #[zbus(connection)] bus: &Connection,
    ) -> fdo::Result<zbus::OwnedFd> {
        let known = [
            "shutdown",
            "sleep",
            "idle",
            "handle-power-key",
            "handle-suspend-key",
            "handle-hibernate-key",
            "handle-lid-switch",
            "handle-reboot-key",
        ];
        if what.is_empty() || !what.split(':').all(|one| known.contains(&one)) {
            return Err(fdo::Error::InvalidArgs(format!("nothing to inhibit in {what:?}")));
        }
        if !matches!(mode.as_str(), "block" | "delay" | "block-weak") {
            return Err(fdo::Error::InvalidArgs(format!("no mode {mode:?}")));
        }
        let (reader, writer) = std::io::pipe().map_err(|error| fdo::Error::IOError(error.to_string()))?;
        let number = {
            let mut state = self.0.state.lock().unwrap();
            state.taken += 1;
            let number = state.taken;
            state.inhibitors.push(Inhibitor {
                number,
                what: what.clone(),
                who: who.clone(),
                why: why.clone(),
                mode: mode.clone(),
            });
            number
        };
        self.0.calls.note(format!("Inhibit {what} {mode} {who:?} {why:?}"));
        changed(bus, ROOT, MANAGER, &inhibited(&self.0)).await;
        released(self.0.clone(), bus.clone(), number, reader);
        Ok(OwnedFd::from(writer).into())
    }

    /// What, who, why, mode, user and process of each inhibitor held.
    fn list_inhibitors(&self) -> Vec<(String, String, String, String, u32, u32)> {
        self.0.calls.note("ListInhibitors");
        let state = self.0.state.lock().unwrap();
        let held = state.inhibitors.iter().map(|held| {
            (
                held.what.clone(),
                held.who.clone(),
                held.why.clone(),
                held.mode.clone(),
                1000,
                0,
            )
        });
        held.collect()
    }

    fn power_off(&self, interactive: bool) {
        self.0.calls.note(format!("PowerOff {interactive}"));
    }

    fn reboot(&self, interactive: bool) {
        self.0.calls.note(format!("Reboot {interactive}"));
    }

    fn suspend(&self, interactive: bool) {
        self.0.calls.note(format!("Suspend {interactive}"));
    }

    fn hibernate(&self, interactive: bool) {
        self.0.calls.note(format!("Hibernate {interactive}"));
    }

    fn hybrid_sleep(&self, interactive: bool) {
        self.0.calls.note(format!("HybridSleep {interactive}"));
    }

    fn suspend_then_hibernate(&self, interactive: bool) {
        self.0.calls.note(format!("SuspendThenHibernate {interactive}"));
    }

    fn can_power_off(&self) -> String {
        self.0.can("PowerOff")
    }

    fn can_reboot(&self) -> String {
        self.0.can("Reboot")
    }

    fn can_suspend(&self) -> String {
        self.0.can("Suspend")
    }

    fn can_hibernate(&self) -> String {
        self.0.can("Hibernate")
    }

    fn can_hybrid_sleep(&self) -> String {
        self.0.can("HybridSleep")
    }

    fn can_suspend_then_hibernate(&self) -> String {
        self.0.can("SuspendThenHibernate")
    }

    /// Any session asked for is the one there is.
    fn get_session(&self, id: String) -> OwnedObjectPath {
        self.0.calls.note(format!("GetSession {id:?}"));
        path(SESSION)
    }

    #[zbus(name = "GetSessionByPID")]
    fn get_session_by_pid(&self, pid: u32) -> OwnedObjectPath {
        self.0.calls.note(format!("GetSessionByPID {pid}"));
        path(SESSION)
    }

    /// Id, user, user name, seat and path of each session.
    fn list_sessions(&self) -> Vec<(String, u32, String, String, OwnedObjectPath)> {
        self.0.calls.note("ListSessions");
        vec![(
            "1".to_owned(),
            1000,
            "zyxw".to_owned(),
            "seat0".to_owned(),
            path(SESSION),
        )]
    }

    /// Locks every session: here, the one.
    async fn lock_sessions(&self, #[zbus(connection)] bus: &Connection) -> fdo::Result<()> {
        self.0.calls.note("LockSessions");
        Session::lock_signal(&SignalEmitter::new(bus, SESSION)?).await?;
        Ok(())
    }

    async fn unlock_sessions(&self, #[zbus(connection)] bus: &Connection) -> fdo::Result<()> {
        self.0.calls.note("UnlockSessions");
        Session::unlock_signal(&SignalEmitter::new(bus, SESSION)?).await?;
        Ok(())
    }

    #[zbus(property)]
    fn block_inhibited(&self) -> String {
        self.0.inhibited("block")
    }

    #[zbus(property)]
    fn delay_inhibited(&self) -> String {
        self.0.inhibited("delay")
    }

    #[zbus(property, name = "InhibitDelayMaxUSec")]
    fn inhibit_delay_max_usec(&self) -> u64 {
        5_000_000
    }

    #[zbus(property)]
    fn preparing_for_sleep(&self) -> bool {
        self.0.state.lock().unwrap().preparing_for_sleep
    }

    #[zbus(property)]
    fn preparing_for_shutdown(&self) -> bool {
        self.0.state.lock().unwrap().preparing_for_shutdown
    }

    #[zbus(signal)]
    async fn prepare_for_sleep(emitter: &SignalEmitter<'_>, start: bool) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn prepare_for_shutdown(emitter: &SignalEmitter<'_>, start: bool) -> zbus::Result<()>;
}

/// The session, the same one at each of its paths.
struct Session(Shared);

#[interface(name = "org.freedesktop.login1.Session")]
impl Session {
    async fn lock(&self, #[zbus(connection)] bus: &Connection) -> fdo::Result<()> {
        self.0.calls.note("Lock");
        Session::lock_signal(&SignalEmitter::new(bus, SESSION)?).await?;
        Ok(())
    }

    async fn unlock(&self, #[zbus(connection)] bus: &Connection) -> fdo::Result<()> {
        self.0.calls.note("Unlock");
        Session::unlock_signal(&SignalEmitter::new(bus, SESSION)?).await?;
        Ok(())
    }

    fn activate(&self) {
        self.0.calls.note("Activate");
    }

    fn terminate(&self) {
        self.0.calls.note("Terminate");
    }

    async fn set_locked_hint(&self, locked: bool, #[zbus(connection)] bus: &Connection) {
        self.0.calls.note(format!("SetLockedHint {locked}"));
        let was = std::mem::replace(&mut self.0.state.lock().unwrap().locked, locked);
        if was != locked {
            let values = Props::from([("LockedHint", own(locked))]);
            changed(bus, SESSION, SESSION_INTERFACE, &values).await;
        }
    }

    async fn set_idle_hint(&self, idle: bool, #[zbus(connection)] bus: &Connection) {
        self.0.calls.note(format!("SetIdleHint {idle}"));
        let was = std::mem::replace(&mut self.0.state.lock().unwrap().idle, idle);
        if was != idle {
            let values = Props::from([("IdleHint", own(idle))]);
            changed(bus, SESSION, SESSION_INTERFACE, &values).await;
        }
    }

    /// Noted, as "SetBrightness backlight intel_backlight 400".
    fn set_brightness(&self, subsystem: String, name: String, brightness: u32) {
        self.0
            .calls
            .note(format!("SetBrightness {subsystem} {name} {brightness}"));
    }

    #[zbus(property)]
    fn id(&self) -> &str {
        "1"
    }

    #[zbus(property)]
    fn user(&self) -> (u32, OwnedObjectPath) {
        (1000, path(USER))
    }

    #[zbus(property)]
    fn name(&self) -> &str {
        "zyxw"
    }

    #[zbus(property)]
    fn seat(&self) -> (String, OwnedObjectPath) {
        ("seat0".to_owned(), path(SEAT))
    }

    #[zbus(property, name = "Type")]
    fn kind(&self) -> &str {
        "wayland"
    }

    #[zbus(property)]
    fn class(&self) -> &str {
        "user"
    }

    #[zbus(property)]
    fn state(&self) -> &str {
        if self.0.state.lock().unwrap().active {
            "active"
        } else {
            "online"
        }
    }

    #[zbus(property)]
    fn active(&self) -> bool {
        self.0.state.lock().unwrap().active
    }

    #[zbus(property)]
    fn locked_hint(&self) -> bool {
        self.0.state.lock().unwrap().locked
    }

    #[zbus(property)]
    fn idle_hint(&self) -> bool {
        self.0.state.lock().unwrap().idle
    }

    #[zbus(signal, name = "Lock")]
    async fn lock_signal(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal, name = "Unlock")]
    async fn unlock_signal(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

/// The user the session is of, at user/_1000 and at user/self.
struct User;

#[interface(name = "org.freedesktop.login1.User")]
impl User {
    #[zbus(property, name = "UID")]
    fn uid(&self) -> u32 {
        1000
    }

    #[zbus(property)]
    fn name(&self) -> &str {
        "zyxw"
    }

    /// The session the user's graphical session is.
    #[zbus(property)]
    fn display(&self) -> (String, OwnedObjectPath) {
        ("1".to_owned(), path(SESSION))
    }

    #[zbus(property)]
    fn sessions(&self) -> Vec<(String, OwnedObjectPath)> {
        vec![("1".to_owned(), path(SESSION))]
    }

    #[zbus(property)]
    fn state(&self) -> &str {
        "active"
    }
}

/// What a test sets, sends and reads back.
struct Stand(Shared);

#[interface(name = "org.yokoso.Stand")]
impl Stand {
    /// The session's Lock signal, as `loginctl lock-session` has logind send it.
    async fn lock(&self, #[zbus(connection)] bus: &Connection) -> fdo::Result<()> {
        println!("sending Lock");
        Session::lock_signal(&SignalEmitter::new(bus, SESSION)?).await?;
        Ok(())
    }

    async fn unlock(&self, #[zbus(connection)] bus: &Connection) -> fdo::Result<()> {
        println!("sending Unlock");
        Session::unlock_signal(&SignalEmitter::new(bus, SESSION)?).await?;
        Ok(())
    }

    /// PrepareForSleep, true going to sleep and false on waking, with the
    /// property that follows it.
    async fn prepare_for_sleep(&self, start: bool, #[zbus(connection)] bus: &Connection) -> fdo::Result<()> {
        println!("sending PrepareForSleep {start}");
        self.0.state.lock().unwrap().preparing_for_sleep = start;
        changed(bus, ROOT, MANAGER, &Props::from([("PreparingForSleep", own(start))])).await;
        Manager::prepare_for_sleep(&SignalEmitter::new(bus, ROOT)?, start).await?;
        Ok(())
    }

    async fn prepare_for_shutdown(&self, start: bool, #[zbus(connection)] bus: &Connection) -> fdo::Result<()> {
        println!("sending PrepareForShutdown {start}");
        self.0.state.lock().unwrap().preparing_for_shutdown = start;
        changed(bus, ROOT, MANAGER, &Props::from([("PreparingForShutdown", own(start))])).await;
        Manager::prepare_for_shutdown(&SignalEmitter::new(bus, ROOT)?, start).await?;
        Ok(())
    }

    /// Whether the session is the one in front.
    async fn active(&self, active: bool, #[zbus(connection)] bus: &Connection) {
        println!("session active {active}");
        self.0.state.lock().unwrap().active = active;
        let state = if active { "active" } else { "online" };
        let values = Props::from([("Active", own(active)), ("State", own(state))]);
        changed(bus, SESSION, SESSION_INTERFACE, &values).await;
    }

    /// What Can`action` answers: yes, no, challenge, na.
    fn can(&self, action: String, answer: String) -> fdo::Result<()> {
        if !ACTIONS.contains(&action.as_str()) {
            return Err(fdo::Error::InvalidArgs(format!("no action {action}")));
        }
        if !matches!(answer.as_str(), "yes" | "no" | "challenge" | "na") {
            return Err(fdo::Error::InvalidArgs(format!("no answer {answer}")));
        }
        println!("Can{action} says {answer}");
        self.0.state.lock().unwrap().can.insert(action, answer);
        Ok(())
    }

    /// The calls taken so far, the oldest first, with the inhibitors
    /// released among them.
    fn calls(&self) -> Vec<String> {
        self.0.calls.list()
    }

    fn clear(&self) {
        self.0.calls.clear();
    }
}

fn main() -> zbus::Result<()> {
    zbus::block_on(async {
        let shared = Shared {
            state: Arc::new(Mutex::new(State {
                can: HashMap::new(),
                inhibitors: Vec::new(),
                taken: 0,
                preparing_for_sleep: false,
                preparing_for_shutdown: false,
                active: true,
                locked: false,
                idle: false,
            })),
            calls: Calls::default(),
        };
        let bus = stand_in::bus().await?;
        let server = bus.object_server();
        server.at(ROOT, Manager(shared.clone())).await?;
        server.at(ROOT, Stand(shared.clone())).await?;
        for at in [
            SESSION,
            "/org/freedesktop/login1/session/auto",
            "/org/freedesktop/login1/session/self",
        ] {
            server.at(at, Session(shared.clone())).await?;
        }
        for at in [USER, "/org/freedesktop/login1/user/self"] {
            server.at(at, User).await?;
        }
        stand_in::serve(&bus, &[NAME]).await
    })
}
