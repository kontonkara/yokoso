//! What logind is asked to do to the machine: suspend, hibernate, restart,
//! power off; and whether it can. Each asked once, on a thread of its own,
//! never on a timer; without logind nothing can be done, and it says so.

use zbus::{Connection, Proxy};

const LOGIND: &str = "org.freedesktop.login1";
const PATH: &str = "/org/freedesktop/login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";

/// What can be done to the machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    Suspend,
    Hibernate,
    Reboot,
    Off,
}

impl Power {
    pub const ALL: [Power; 4] = [Power::Suspend, Power::Hibernate, Power::Reboot, Power::Off];

    /// The manager's method that does it; `Can` before it asks whether.
    pub fn method(self) -> &'static str {
        match self {
            Power::Suspend => "Suspend",
            Power::Hibernate => "Hibernate",
            Power::Reboot => "Reboot",
            Power::Off => "PowerOff",
        }
    }
}

/// What logind says it can do: None while it has not been asked, or did
/// not answer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Can {
    pub suspend: Option<bool>,
    pub hibernate: Option<bool>,
    pub reboot: Option<bool>,
    pub poweroff: Option<bool>,
}

impl Can {
    pub fn of(&self, what: Power) -> Option<bool> {
        match what {
            Power::Suspend => self.suspend,
            Power::Hibernate => self.hibernate,
            Power::Reboot => self.reboot,
            Power::Off => self.poweroff,
        }
    }

    fn set(&mut self, what: Power, can: Option<bool>) {
        match what {
            Power::Suspend => self.suspend = can,
            Power::Hibernate => self.hibernate = can,
            Power::Reboot => self.reboot = can,
            Power::Off => self.poweroff = can,
        }
    }
}

async fn manager(bus: &Connection) -> zbus::Result<Proxy<'_>> {
    Proxy::new(bus, LOGIND, PATH, MANAGER).await
}

/// Whether logind can do `what` now: only its plain "yes" is one; "challenge"
/// would ask for a password this has no way to show.
pub async fn can(bus: &Connection, what: Power) -> zbus::Result<bool> {
    let answer: String = manager(bus)
        .await?
        .call(format!("Can{}", what.method()).as_str(), &())
        .await?;
    Ok(answer == "yes")
}

/// Has logind do `what`, asking nobody: no password prompt comes of it.
pub async fn act(bus: &Connection, what: Power) -> zbus::Result<()> {
    manager(bus).await?.call::<_, _, ()>(what.method(), &(false,)).await
}

/// All logind can do, asked on a thread of its own and given to `send`.
pub fn ask(send: impl FnOnce(Can) + Send + 'static) {
    let spawned = std::thread::Builder::new().name("logind-can".into()).spawn(move || {
        let answered = zbus::block_on(async {
            let bus = Connection::system().await?;
            let mut all = Can::default();
            for what in Power::ALL {
                all.set(what, Some(can(&bus, what).await.unwrap_or(false)));
            }
            zbus::Result::Ok(all)
        });
        // No bus at all: nothing of it can be done.
        send(answered.unwrap_or(Can {
            suspend: Some(false),
            hibernate: Some(false),
            reboot: Some(false),
            poweroff: Some(false),
        }));
    });
    if let Err(error) = spawned {
        tracing::warn!(%error, "no thread for logind");
    }
}

/// Has logind do `what`, on a thread of its own: the interface never waits
/// on it.
pub fn start(what: Power) {
    let spawned = std::thread::Builder::new().name("logind-act".into()).spawn(move || {
        let done = zbus::block_on(async {
            let bus = Connection::system().await?;
            act(&bus, what).await
        });
        if let Err(error) = done {
            tracing::warn!(%error, method = what.method(), "logind did not do it");
        }
    });
    if let Err(error) = spawned {
        tracing::warn!(%error, "no thread for logind");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_it_can_is_kept_by_what() {
        let mut can = Can::default();
        assert_eq!(can.of(Power::Hibernate), None);
        can.set(Power::Hibernate, Some(true));
        can.set(Power::Off, Some(false));
        assert_eq!(can.of(Power::Hibernate), Some(true));
        assert_eq!(can.of(Power::Off), Some(false));
        assert_eq!(can.of(Power::Suspend), None);
    }
}
