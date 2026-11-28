//! power-profiles-daemon: the power profile in use, the ones there are, why
//! performance is held back and who holds a profile, from the system bus.
//! Read once, then again on each change it signals or as it comes and goes;
//! nothing is asked on a timer.

use std::collections::HashMap;

use futures_util::{FutureExt, StreamExt, stream::select_all};
use zbus::{
    Connection, MatchRule, MessageStream, OwnedVariant, Proxy,
    proxy::{Builder, CacheProperties},
};

/// The daemon's names, the newer first: the same interface under both, the
/// name of the interface that of the bus.
const DAEMONS: [(&str, &str); 2] = [
    (
        "org.freedesktop.UPower.PowerProfiles",
        "/org/freedesktop/UPower/PowerProfiles",
    ),
    ("net.hadess.PowerProfiles", "/net/hadess/PowerProfiles"),
];

/// A power profile, as the daemon has them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    Saver,
    Balanced,
    Performance,
}

impl Profile {
    /// All of them, in the order they are cycled and shown.
    pub const ALL: [Self; 3] = [Self::Saver, Self::Balanced, Self::Performance];

    /// Its name on the bus.
    pub fn name(self) -> &'static str {
        match self {
            Self::Saver => "power-saver",
            Self::Balanced => "balanced",
            Self::Performance => "performance",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|profile| profile.name() == name)
    }
}

/// An application holding a profile for as long as it needs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hold {
    pub profile: Profile,
    pub reason: String,
    pub application: String,
}

/// What the daemon says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profiles {
    pub active: Profile,
    /// The ones this machine has: performance is not everywhere.
    pub offered: Vec<Profile>,
    /// Why performance is held back, in the daemon's word ("lap-detected",
    /// "high-operating-temperature"); empty while it is not.
    pub degraded: String,
    pub holds: Vec<Hold>,
}

type Dict = HashMap<String, OwnedVariant>;

fn word(dict: &Dict, key: &str) -> String {
    dict.get(key)
        .and_then(|value| String::try_from(value.clone()).ok())
        .unwrap_or_default()
}

async fn proxy(bus: &Connection, name: &'static str, path: &'static str) -> zbus::Result<Proxy<'static>> {
    Builder::<Proxy>::new(bus)
        .destination(name)
        .path(path)
        .interface(name)
        .cache_properties(CacheProperties::No)
        .build()
        .await
}

async fn read_from(daemon: &Proxy<'_>) -> zbus::Result<Profiles> {
    let active: String = daemon.get_property("ActiveProfile").await?;
    let active =
        Profile::from_name(&active).ok_or_else(|| zbus::Error::Failure(format!("a profile named {active}")))?;
    let listed: Vec<Dict> = daemon.get_property("Profiles").await.unwrap_or_default();
    let held: Vec<Dict> = daemon.get_property("ActiveProfileHolds").await.unwrap_or_default();
    let mut offered: Vec<Profile> = listed
        .iter()
        .filter_map(|one| Profile::from_name(&word(one, "Profile")))
        .collect();
    if !offered.contains(&active) {
        offered.push(active);
    }
    offered.sort_by_key(|profile| Profile::ALL.iter().position(|one| one == profile));
    offered.dedup();
    Ok(Profiles {
        active,
        offered,
        degraded: daemon.get_property("PerformanceDegraded").await.unwrap_or_default(),
        holds: held
            .iter()
            .filter_map(|one| {
                Some(Hold {
                    profile: Profile::from_name(&word(one, "Profile"))?,
                    reason: word(one, "Reason"),
                    application: word(one, "ApplicationId"),
                })
            })
            .collect(),
    })
}

/// What the daemon says, under the first of its names that answers; None
/// with no daemon.
async fn read(bus: &Connection) -> Option<Profiles> {
    for (name, path) in DAEMONS {
        if let Ok(daemon) = proxy(bus, name, path).await
            && let Ok(profiles) = read_from(&daemon).await
        {
            return Some(profiles);
        }
    }
    None
}

async fn watch(send: &impl Fn(Option<Profiles>) -> bool) -> zbus::Result<()> {
    // Signals on a connection of their own, as the network's.
    let listening = Connection::system().await?;
    let bus = Connection::system().await?;
    let mut streams = Vec::new();
    for (name, path) in DAEMONS {
        let changed = MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface("org.freedesktop.DBus.Properties")
            .member("PropertiesChanged")
            .path(path)
            .build()?;
        streams.push(MessageStream::for_match_rule(changed, &listening, None).await?.boxed());
        // The daemon coming or going: it is started when first asked for.
        let owner = MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender("org.freedesktop.DBus")
            .member("NameOwnerChanged")
            .arg(0, name)
            .build()?;
        streams.push(MessageStream::for_match_rule(owner, &listening, None).await?.boxed());
    }
    let mut wakes = select_all(streams);
    if !send(read(&bus).await) {
        return Ok(());
    }
    while wakes.next().await.is_some() {
        // A burst is read once.
        while let Some(Some(_)) = wakes.next().now_or_never() {}
        if !send(read(&bus).await) {
            return Ok(());
        }
    }
    Err(zbus::Error::Failure("the system bus went away".into()))
}

/// Watches the power profile on a thread of its own: None while there is no
/// daemon, what it says once there is one.
pub fn listen(send: impl Fn(Option<Profiles>) -> bool + Send + 'static) {
    let spawned = std::thread::Builder::new()
        .name("power-profiles".into())
        .spawn(move || {
            if let Err(error) = zbus::block_on(watch(&send)) {
                tracing::warn!(%error, "no power profiles");
                send(None);
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "no thread for the power profiles");
    }
}

async fn set_on(bus: &Connection, profile: Profile) -> zbus::Result<()> {
    let mut last = zbus::Error::Failure("no power-profiles-daemon".into());
    for (name, path) in DAEMONS {
        let daemon = proxy(bus, name, path).await?;
        match daemon.set_property("ActiveProfile", profile.name()).await {
            Ok(()) => return Ok(()),
            Err(error) => last = error.into(),
        }
    }
    Err(last)
}

/// Asks the daemon for `profile`, on a thread of its own: what comes of it
/// is heard as a change; `refused` is called where the daemon won't.
pub fn set(profile: Profile, refused: impl FnOnce() + Send + 'static) {
    let spawned = std::thread::Builder::new().name("power-profile".into()).spawn(move || {
        let asked = zbus::block_on(async { set_on(&Connection::system().await?, profile).await });
        if let Err(error) = asked {
            tracing::warn!(%error, profile = profile.name(), "the power profile was not set");
            refused();
        }
    });
    if let Err(error) = spawned {
        tracing::warn!(%error, "no thread to set the power profile");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_go_by_the_names_the_daemon_gives_them() {
        for profile in Profile::ALL {
            assert_eq!(Profile::from_name(profile.name()), Some(profile));
        }
        assert_eq!(Profile::from_name("power-saver"), Some(Profile::Saver));
        assert_eq!(Profile::from_name("turbo"), None);
    }
}
