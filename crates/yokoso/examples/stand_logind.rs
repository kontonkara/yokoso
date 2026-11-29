//! logind for the stand, on the bus it is given as the system's, as little
//! of it as the idle test asks: one session, the delay on sleep, the hints
//! and the power methods, each call a line on stdout, and a line when the
//! delay is let go. At a word from the test the session is told to lock,
//! and the machine said to be about to sleep, or awake again:
//!
//!   busctl --user call org.freedesktop.login1 /stand stand.Login Lock
//!   busctl --user call org.freedesktop.login1 /stand stand.Login Sleep b true

use std::{
    collections::HashMap,
    io::Read,
    sync::atomic::{AtomicBool, Ordering},
};

use zbus::{Connection, OwnedFd, OwnedObjectPath, Variant, interface};

const ROOT: &str = "/org/freedesktop/login1";
const SESSION: &str = "/org/freedesktop/login1/session/zyxw";

fn session() -> OwnedObjectPath {
    OwnedObjectPath::try_from(SESSION).expect("a path")
}

struct Manager;

#[interface(name = "org.freedesktop.login1.Manager")]
impl Manager {
    fn get_session(&self, id: &str) -> OwnedObjectPath {
        println!("GetSession {id}");
        session()
    }

    #[zbus(name = "GetSessionByPID")]
    fn get_session_by_pid(&self, _pid: u32) -> OwnedObjectPath {
        println!("GetSessionByPID");
        session()
    }

    /// The delay: held until the other end of what this gives is closed.
    fn inhibit(&self, what: &str, who: &str, why: &str, mode: &str) -> zbus::fdo::Result<OwnedFd> {
        let (mut ours, theirs) = std::io::pipe().map_err(|error| zbus::fdo::Error::Failed(error.to_string()))?;
        println!("Inhibit {what} {who} {mode}: {why}");
        let what = what.to_owned();
        std::thread::spawn(move || {
            let _ = ours.read(&mut [0]);
            println!("Released {what}");
        });
        Ok(OwnedFd::from(std::os::fd::OwnedFd::from(theirs)))
    }

    fn suspend(&self, interactive: bool) {
        println!("Suspend {interactive}");
    }

    fn hibernate(&self, interactive: bool) {
        println!("Hibernate {interactive}");
    }

    fn reboot(&self, interactive: bool) {
        println!("Reboot {interactive}");
    }

    fn power_off(&self, interactive: bool) {
        println!("PowerOff {interactive}");
    }
}

struct Session {
    locked: AtomicBool,
}

#[interface(name = "org.freedesktop.login1.Session")]
impl Session {
    fn set_idle_hint(&self, idle: bool) {
        println!("SetIdleHint {idle}");
    }

    /// Said as logind says it: the property changed, and those listening
    /// are told, as the lock screen's word that it is up.
    async fn set_locked_hint(&self, locked: bool, #[zbus(connection)] bus: &Connection) {
        println!("SetLockedHint {locked}");
        if self.locked.swap(locked, Ordering::SeqCst) == locked {
            return;
        }
        let values = HashMap::from([("LockedHint".to_owned(), Variant::from(locked))]);
        let sent = bus
            .emit_signal(
                None::<&str>,
                SESSION,
                "org.freedesktop.DBus.Properties",
                "PropertiesChanged",
                &("org.freedesktop.login1.Session", values, Vec::<&str>::new()),
            )
            .await;
        if let Err(error) = sent {
            println!("no PropertiesChanged: {error}");
        }
    }

    #[zbus(property)]
    fn locked_hint(&self) -> bool {
        self.locked.load(Ordering::SeqCst)
    }
}

struct Stand;

#[interface(name = "stand.Login")]
impl Stand {
    /// The session is told to lock.
    async fn lock(&self, #[zbus(connection)] bus: &Connection) -> zbus::fdo::Result<()> {
        bus.emit_signal(None::<&str>, SESSION, "org.freedesktop.login1.Session", "Lock", &())
            .await
            .map_err(|error| zbus::fdo::Error::Failed(error.to_string()))
    }

    /// The machine is about to sleep, or has woken.
    async fn sleep(&self, start: bool, #[zbus(connection)] bus: &Connection) -> zbus::fdo::Result<()> {
        bus.emit_signal(
            None::<&str>,
            ROOT,
            "org.freedesktop.login1.Manager",
            "PrepareForSleep",
            &(start,),
        )
        .await
        .map_err(|error| zbus::fdo::Error::Failed(error.to_string()))
    }
}

fn main() -> zbus::Result<()> {
    zbus::block_on(async {
        // Never the machine's own bus: only where the stand gives one.
        if std::env::var_os("DBUS_SYSTEM_BUS_ADDRESS").is_none() {
            return Err(zbus::Error::Failure("DBUS_SYSTEM_BUS_ADDRESS is not set".into()));
        }
        let bus = Connection::system().await?;
        let server = bus.object_server();
        server.at(ROOT, Manager).await?;
        server
            .at(
                SESSION,
                Session {
                    locked: AtomicBool::new(false),
                },
            )
            .await?;
        server.at("/stand", Stand).await?;
        bus.request_name("org.freedesktop.login1").await?;
        std::future::pending::<()>().await;
        Ok(())
    })
}
