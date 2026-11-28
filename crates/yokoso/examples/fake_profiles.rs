//! A power-profiles-daemon for the stand, on the bus it is given as the
//! system's: the profile set as the shell asks, and at a word from the test
//! a profile set from elsewhere, performance held back, a profile held:
//!
//!   busctl --user call org.freedesktop.UPower.PowerProfiles /stand stand.Profiles Active s performance
//!   busctl --user call org.freedesktop.UPower.PowerProfiles /stand stand.Profiles Degraded s lap-detected
//!   busctl --user call org.freedesktop.UPower.PowerProfiles /stand stand.Profiles Hold ss power-saver zyxw.Player
//!   busctl --user call org.freedesktop.UPower.PowerProfiles /stand stand.Profiles Release
//!
//! With `--legacy` it goes by the daemon's older name, net.hadess.PowerProfiles.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use zbus::{Connection, OwnedVariant, Variant, interface};

const NAME: &str = "org.freedesktop.UPower.PowerProfiles";
const PATH: &str = "/org/freedesktop/UPower/PowerProfiles";
const OLD_NAME: &str = "net.hadess.PowerProfiles";
const OLD_PATH: &str = "/net/hadess/PowerProfiles";
const PROFILES: [&str; 3] = ["power-saver", "balanced", "performance"];

struct State {
    active: String,
    degraded: String,
    /// The profile held and the application holding it.
    hold: Option<(String, String)>,
}

type Shared = Arc<Mutex<State>>;
type Dict = HashMap<String, OwnedVariant>;

fn dict(pairs: &[(&str, &str)]) -> Dict {
    pairs
        .iter()
        .map(|(key, value)| {
            (
                (*key).to_owned(),
                Variant::from(*value).try_to_owned().expect("a plain value"),
            )
        })
        .collect()
}

fn profiles() -> Vec<Dict> {
    PROFILES
        .iter()
        .map(|name| dict(&[("Profile", name), ("Driver", "stand")]))
        .collect()
}

fn holds(state: &Shared) -> Vec<Dict> {
    let state = state.lock().unwrap();
    state
        .hold
        .iter()
        .map(|(profile, application)| {
            dict(&[
                ("Profile", profile),
                ("ApplicationId", application),
                ("Reason", "asked on the stand"),
            ])
        })
        .collect()
}

fn set(state: &Shared, profile: String) -> zbus::fdo::Result<()> {
    if !PROFILES.contains(&profile.as_str()) {
        return Err(zbus::fdo::Error::InvalidArgs(format!("no profile named {profile}")));
    }
    println!("set {profile}");
    state.lock().unwrap().active = profile;
    Ok(())
}

struct Daemon(Shared);

#[interface(name = "org.freedesktop.UPower.PowerProfiles")]
impl Daemon {
    #[zbus(property)]
    fn active_profile(&self) -> String {
        self.0.lock().unwrap().active.clone()
    }

    #[zbus(property)]
    fn set_active_profile(&mut self, profile: String) -> zbus::fdo::Result<()> {
        set(&self.0, profile)
    }

    #[zbus(property)]
    fn profiles(&self) -> Vec<Dict> {
        profiles()
    }

    #[zbus(property)]
    fn performance_degraded(&self) -> String {
        self.0.lock().unwrap().degraded.clone()
    }

    #[zbus(property)]
    fn active_profile_holds(&self) -> Vec<Dict> {
        holds(&self.0)
    }
}

/// The same under the daemon's older name.
struct Legacy(Shared);

#[interface(name = "net.hadess.PowerProfiles")]
impl Legacy {
    #[zbus(property)]
    fn active_profile(&self) -> String {
        self.0.lock().unwrap().active.clone()
    }

    #[zbus(property)]
    fn set_active_profile(&mut self, profile: String) -> zbus::fdo::Result<()> {
        set(&self.0, profile)
    }

    #[zbus(property)]
    fn profiles(&self) -> Vec<Dict> {
        profiles()
    }

    #[zbus(property)]
    fn performance_degraded(&self) -> String {
        self.0.lock().unwrap().degraded.clone()
    }

    #[zbus(property)]
    fn active_profile_holds(&self) -> Vec<Dict> {
        holds(&self.0)
    }
}

/// Says some properties of the daemon changed: the shell reads them again
/// whatever they are.
async fn changed(bus: &Connection, legacy: bool) {
    let none: HashMap<&str, Variant<'_>> = HashMap::new();
    let (name, path) = if legacy { (OLD_NAME, OLD_PATH) } else { (NAME, PATH) };
    let _ = bus
        .emit_signal(
            None::<&str>,
            path,
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
            &(name, none, Vec::<&str>::new()),
        )
        .await;
}

struct Stand {
    shared: Shared,
    legacy: bool,
}

#[interface(name = "stand.Profiles")]
impl Stand {
    /// The profile set from elsewhere, as another program would.
    async fn active(&self, profile: String, #[zbus(connection)] bus: &Connection) {
        self.shared.lock().unwrap().active = profile;
        changed(bus, self.legacy).await;
    }

    /// Why performance is held back; nothing for not at all.
    async fn degraded(&self, reason: String, #[zbus(connection)] bus: &Connection) {
        self.shared.lock().unwrap().degraded = reason;
        changed(bus, self.legacy).await;
    }

    /// `application` holding `profile`, which is the one in use from then on.
    async fn hold(&self, profile: String, application: String, #[zbus(connection)] bus: &Connection) {
        {
            let mut state = self.shared.lock().unwrap();
            state.active = profile.clone();
            state.hold = Some((profile, application));
        }
        changed(bus, self.legacy).await;
    }

    async fn release(&self, #[zbus(connection)] bus: &Connection) {
        self.shared.lock().unwrap().hold = None;
        changed(bus, self.legacy).await;
    }
}

fn main() -> zbus::Result<()> {
    let legacy = std::env::args().any(|word| word == "--legacy");
    zbus::block_on(async {
        let shared = Arc::new(Mutex::new(State {
            active: "balanced".into(),
            degraded: String::new(),
            hold: None,
        }));
        let bus = Connection::system().await?;
        let server = bus.object_server();
        if legacy {
            server.at(OLD_PATH, Legacy(shared.clone())).await?;
        } else {
            server.at(PATH, Daemon(shared.clone())).await?;
        }
        server.at("/stand", Stand { shared, legacy }).await?;
        bus.request_name(if legacy { OLD_NAME } else { NAME }).await?;
        std::future::pending::<()>().await;
        Ok(())
    })
}
