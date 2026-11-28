//! A BlueZ for the stand, on the bus it is given as the system's: an adapter
//! at /org/bluez/hci0 and devices under it, listed by the object manager at /
//! as the real one's are, each change said as the real one says it. A test
//! starts it from its `.before.sh`, before the shell:
//!
//!   . "${script%/*}/bluez.inc"
//!
//! and drives it by `org.yokoso.Stand`, beside the object manager:
//!
//!   bz AddDevice 'sa{sv}' AA:00:00:00:00:01 3 Name s Headphones Paired b true Percentage y 80
//!   bz SetDevice 'sa{sv}' AA:00:00:00:00:01 1 Connected b true
//!   bz RemoveDevice s AA:00:00:00:00:01
//!   bz Calls
//!   bz Clear
//!
//! A device is given by Device1's own names and types (Name, Alias, Icon,
//! Class, Paired, Bonded, Trusted, Blocked, Connected, RSSI, UUIDs), and
//! `Percentage` for its battery; what is not given is as BlueZ has it for a
//! device it knows nothing of. The battery's level is said only while the
//! device is connected, as the real one has it.
//!
//! What comes next, and how it goes:
//!
//!   bz AddNearby 'sa{sv}' AA:00:00:00:00:02 1 Name s Mouse
//!   bz Pairing ss confirm 123456
//!   bz Connecting s fail
//!   bz Power b false
//!   bz Authorize ss AA:00:00:00:00:01 0000110b-0000-1000-8000-00805f9b34fb
//!
//! A device nearby is not known until discovery finds it, one every
//! 0.7 s. The next Pair goes as told once, then just works again:
//! `just-works`, `confirm PASSKEY`, `pin PIN`, `passkey PASSKEY`, `display
//! PASSKEY` ask the agent as BlueZ would, `fail` fails. Connect takes
//! 0.3 s and `works`, `fail`s or, with `timeout`, answers only after 40 s.
//! The adapter powered off, every device is disconnected.
//!
//! `Calls` gives what was asked of it so far, a line each, the oldest first,
//! as its output has them; `Clear` forgets them.
//!
//! A test's agent is this same program, on the same bus:
//!
//!   "$fake_bluez" --agent yes 1234 >"$out/agent.log" &
//!
//! It registers itself as the default agent, writes each question it is
//! asked, and confirms and authorizes (`yes`) or rejects (`no`); a PIN or
//! passkey asked for is the word after.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use futures_util::future::{Either, select};
use zbus::{
    Connection, ObjectPath, OwnedObjectPath, OwnedVariant, Variant,
    fdo::{self, ObjectManager},
    interface,
    message::Header,
    names::InterfaceName,
};

const ADAPTER: &str = "/org/bluez/hci0";
const ADAPTER1: &str = "org.bluez.Adapter1";
const DEVICE1: &str = "org.bluez.Device1";
const BATTERY1: &str = "org.bluez.Battery1";
const AGENT1: &str = "org.bluez.Agent1";
const AGENT_MANAGER1: &str = "org.bluez.AgentManager1";

/// What BlueZ answers when it will not, by the names it has.
#[derive(zbus::DBusError, Debug)]
#[zbus(prefix = "org.bluez.Error")]
enum Error {
    #[zbus(error)]
    ZBus(zbus::Error),
    Failed(String),
    NotReady(String),
    InProgress(String),
    AlreadyExists(String),
    DoesNotExist(String),
    AuthenticationFailed(String),
    AuthenticationCanceled(String),
    AuthenticationRejected(String),
    /// An agent's: the question refused.
    Rejected(String),
    /// An agent's: the question dropped.
    Canceled(String),
}

/// How the next pairing goes: what the agent is asked, and the answer that
/// pairs.
#[derive(Clone, Debug, Default, PartialEq)]
enum Pairing {
    #[default]
    JustWorks,
    /// The agent is asked to confirm this passkey.
    Confirm(u32),
    /// The agent is asked for a PIN: this one pairs.
    Pin(String),
    /// The agent is asked for a passkey: this one pairs.
    Passkey(u32),
    /// The agent is shown this passkey, as typed on the device.
    Display(u32),
    /// It fails, no agent asked.
    Fail,
}

impl Pairing {
    fn parse(how: &str, value: &str) -> Result<Self, String> {
        let key = || value.parse::<u32>().ok().filter(|key| *key < 1_000_000);
        let pairing = match how {
            "just-works" => Some(Self::JustWorks),
            "confirm" => key().map(Self::Confirm),
            "pin" => (!value.is_empty()).then(|| Self::Pin(value.to_owned())),
            "passkey" => key().map(Self::Passkey),
            "display" => key().map(Self::Display),
            "fail" => Some(Self::Fail),
            _ => return Err(format!("{how}: no such pairing")),
        };
        pairing.ok_or_else(|| format!("{how}: {value:?} is no answer for it"))
    }
}

/// How a Connect goes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Connecting {
    #[default]
    Works,
    Fails,
    TimesOut,
}

impl Connecting {
    fn parse(how: &str) -> Result<Self, String> {
        match how {
            "works" => Ok(Self::Works),
            "fail" => Ok(Self::Fails),
            "timeout" => Ok(Self::TimesOut),
            _ => Err(format!("{how}: no such way to connect")),
        }
    }
}

/// Waits, on a thread of its own: with whatever runs the bus.
async fn later(ms: u64) {
    let (done, wait) = async_channel::bounded::<()>(1);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(ms));
        let _ = done.send_blocking(());
    });
    let _ = wait.recv().await;
}

/// An object's properties under one interface, by name, as they go on the
/// bus.
type Props = BTreeMap<&'static str, Variant<'static>>;

/// What a test may give of a device, each with its type on the bus:
/// Device1's own, and its battery's level.
const GIVEN: [(&str, &str); 12] = [
    ("Name", "s"),
    ("Alias", "s"),
    ("Icon", "s"),
    ("Class", "u"),
    ("Paired", "b"),
    ("Bonded", "b"),
    ("Trusted", "b"),
    ("Blocked", "b"),
    ("Connected", "b"),
    ("RSSI", "n"),
    ("UUIDs", "as"),
    ("Percentage", "y"),
];

/// What a test gave of a device, checked: the names there are, each of its
/// type.
fn given(properties: HashMap<String, OwnedVariant>) -> Result<Props, String> {
    let mut props = Props::new();
    for (name, value) in properties {
        let Some((known, kind)) = GIVEN.iter().find(|(known, _)| *known == name) else {
            return Err(format!("{name}: a device has no such property"));
        };
        let value = Variant::from(value);
        if value.value_signature().to_string() != *kind {
            return Err(format!("{name}: {} given where {kind} goes", value.value_signature()));
        }
        props.insert(known, value);
    }
    Ok(props)
}

/// A device's path under the adapter, as BlueZ makes it of the address; none
/// for what is no address.
fn path_of(address: &str) -> Option<String> {
    let parts: Vec<&str> = address.split(':').collect();
    let hex = |part: &&str| part.len() == 2 && part.bytes().all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(&b));
    (parts.len() == 6 && parts.iter().all(hex)).then(|| format!("{ADAPTER}/dev_{}", parts.join("_")))
}

/// The last part of a path: how a call is written down names its object.
fn leaf(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Properties of one object under one interface to say changed: the new
/// values, and the names of those that are no more.
#[derive(Debug, PartialEq)]
struct Said {
    path: String,
    interface: &'static str,
    changed: Props,
    invalidated: Vec<&'static str>,
}

/// What there is to tell the bus since it was last told.
#[derive(Debug, Default, PartialEq)]
struct Changes {
    said: Vec<Said>,
    gone: Vec<(String, &'static str)>,
    come: Vec<(String, &'static str)>,
}

#[derive(Default)]
struct State {
    /// What there is: each object's properties by its path, then by
    /// interface.
    objects: BTreeMap<String, BTreeMap<&'static str, Props>>,
    /// What the bus was told there is: the object server follows `objects`
    /// by it.
    served: BTreeSet<(String, &'static str)>,
    /// Properties changed and not said yet: path, interface, name.
    unsaid: Vec<(String, &'static str, &'static str)>,
    /// What a device has that is said only at times, by its path: its
    /// battery's level, while it is connected.
    latent: BTreeMap<String, Props>,
    /// Devices not known yet, for discovery to find, in the order it does:
    /// address and what is given of each.
    nearby: Vec<(String, Props)>,
    /// How the next Pair goes, and every Connect.
    pairing: Pairing,
    connecting: Connecting,
    /// The agent registered last, by its owner on the bus and its path; the
    /// one pairing asks.
    agent: Option<(String, OwnedObjectPath)>,
    /// Pairings under way, by the device's path: a word stops one.
    pairings: BTreeMap<String, async_channel::Sender<()>>,
    calls: Vec<String>,
}

impl State {
    /// An adapter, powered, with no devices.
    fn new() -> Self {
        let adapter = Props::from([
            ("Address", Variant::from("02:5A:59:58:57:00")),
            ("Name", Variant::from("stand")),
            ("Alias", Variant::from("stand")),
            ("Powered", Variant::from(true)),
            ("Discoverable", Variant::from(false)),
            ("Pairable", Variant::from(true)),
            ("Discovering", Variant::from(false)),
        ]);
        Self {
            objects: BTreeMap::from([(ADAPTER.to_owned(), BTreeMap::from([(ADAPTER1, adapter)]))]),
            ..Self::default()
        }
    }

    fn get(&self, path: &str, interface: &str, name: &str) -> Option<&Variant<'static>> {
        self.objects.get(path)?.get(interface)?.get(name)
    }

    fn flag(&self, path: &str, interface: &str, name: &str) -> bool {
        matches!(self.get(path, interface, name), Some(Variant::Bool(true)))
    }

    /// Keeps a property without a word of it; true if it changed. For what
    /// a caller writes: zbus says that itself.
    fn store(
        &mut self,
        path: &str,
        interface: &'static str,
        name: &'static str,
        value: impl Into<Variant<'static>>,
    ) -> bool {
        let value = value.into();
        let Some(object) = self.objects.get_mut(path) else {
            return false;
        };
        let props = object.entry(interface).or_default();
        if props.get(name) == Some(&value) {
            return false;
        }
        props.insert(name, value);
        true
    }

    /// A property as it is from now on, to be said if it changed.
    fn set(&mut self, path: &str, interface: &'static str, name: &'static str, value: impl Into<Variant<'static>>) {
        if self.store(path, interface, name, value) {
            self.unsaid.push((path.to_owned(), interface, name));
        }
    }

    /// The alias of what was given none: its name, or its address with
    /// dashes where it has no name.
    fn plain_alias(&self, path: &str, interface: &str) -> String {
        let text = |name| match self.get(path, interface, name) {
            Some(Variant::Str(text)) => Some(text.to_string()),
            _ => None,
        };
        text("Name").unwrap_or_else(|| text("Address").unwrap_or_default().replace(':', "-"))
    }

    /// A device among the adapter's, with what is given of it.
    fn add(&mut self, address: &str, path: &str, given: Props) {
        let device = Props::from([
            ("Address", Variant::from(address.to_owned())),
            ("Alias", Variant::from(address.replace(':', "-"))),
            ("Paired", Variant::from(false)),
            ("Bonded", Variant::from(false)),
            ("Trusted", Variant::from(false)),
            ("Blocked", Variant::from(false)),
            ("Connected", Variant::from(false)),
            ("UUIDs", Variant::from(Vec::<String>::new())),
            ("Adapter", Variant::from(ObjectPath::from_static_str_unchecked(ADAPTER))),
        ]);
        self.objects
            .insert(path.to_owned(), BTreeMap::from([(DEVICE1, device)]));
        self.put(path, given);
    }

    /// What a test gives of a device there is. An alias no one gave follows
    /// the name.
    fn put(&mut self, path: &str, given: Props) {
        let follows = !given.contains_key("Alias")
            && self.get(path, DEVICE1, "Alias") == Some(&Variant::from(self.plain_alias(path, DEVICE1)));
        for (name, value) in given {
            match name {
                "Percentage" => {
                    self.latent.entry(path.to_owned()).or_default().insert(name, value);
                }
                _ => self.set(path, DEVICE1, name, value),
            }
        }
        if follows {
            self.set(path, DEVICE1, "Alias", self.plain_alias(path, DEVICE1));
        }
        self.show(path);
    }

    /// What a device has only at times, there or not by what it is doing
    /// now.
    fn show(&mut self, path: &str) {
        let level = self.latent.get(path).and_then(|kept| kept.get("Percentage")).cloned();
        match level {
            Some(level) if self.flag(path, DEVICE1, "Connected") => self.set(path, BATTERY1, "Percentage", level),
            _ => {
                if let Some(object) = self.objects.get_mut(path) {
                    object.remove(BATTERY1);
                }
            }
        }
    }

    /// The device is no more; false if there was none.
    fn remove(&mut self, path: &str) -> bool {
        self.latent.remove(path);
        self.objects.remove(path).is_some()
    }

    fn devices(&self) -> Vec<String> {
        self.objects
            .iter()
            .filter(|(_, object)| object.contains_key(DEVICE1))
            .map(|(path, _)| path.clone())
            .collect()
    }

    /// A device connected or not, its battery with it.
    fn connect(&mut self, path: &str, on: bool) {
        self.set(path, DEVICE1, "Connected", on);
        self.show(path);
    }

    /// The adapter powered or not. Off, nothing is connected and nothing is
    /// looked for. `told`: the caller says Powered itself.
    fn power(&mut self, on: bool, told: bool) {
        if told {
            self.store(ADAPTER, ADAPTER1, "Powered", on);
        } else {
            self.set(ADAPTER, ADAPTER1, "Powered", on);
        }
        if !on {
            for path in self.devices() {
                self.connect(&path, false);
            }
            self.set(ADAPTER, ADAPTER1, "Discovering", false);
        }
    }

    /// The next device nearby, found: false if there is none, or nothing is
    /// looked for.
    fn find(&mut self) -> bool {
        if !self.flag(ADAPTER, ADAPTER1, "Discovering") || self.nearby.is_empty() {
            return false;
        }
        let (address, given) = self.nearby.remove(0);
        let path = path_of(&address).unwrap_or_default();
        self.add(&address, &path, given);
        true
    }

    fn called(&mut self, call: String) {
        println!("{call}");
        self.calls.push(call);
    }

    /// What changed since this was last asked: an interface new to the bus
    /// comes whole, with no word of its properties; one gone takes its
    /// changes with it.
    fn changes(&mut self) -> Changes {
        let now: BTreeSet<(String, &'static str)> = self
            .objects
            .iter()
            .flat_map(|(path, object)| object.keys().map(move |interface| (path.clone(), *interface)))
            .collect();
        let mut said: Vec<Said> = Vec::new();
        for (path, interface, name) in std::mem::take(&mut self.unsaid) {
            let known = (path, interface);
            if !self.served.contains(&known) || !now.contains(&known) {
                continue;
            }
            let (path, interface) = known;
            let at = said
                .iter()
                .position(|said| said.path == path && said.interface == interface)
                .unwrap_or_else(|| {
                    said.push(Said {
                        path: path.clone(),
                        interface,
                        changed: Props::new(),
                        invalidated: Vec::new(),
                    });
                    said.len() - 1
                });
            let said = &mut said[at];
            said.changed.remove(name);
            said.invalidated.retain(|gone| *gone != name);
            match self.get(&path, interface, name) {
                Some(value) => {
                    said.changed.insert(name, value.clone());
                }
                None => said.invalidated.push(name),
            }
        }
        let changes = Changes {
            said,
            gone: self.served.difference(&now).cloned().collect(),
            come: now.difference(&self.served).cloned().collect(),
        };
        self.served = now;
        changes
    }
}

/// What the interfaces share.
struct World {
    state: Mutex<State>,
    /// Held while the bus is told what changed: one telling at a time, in
    /// the order things happened.
    turn: (async_channel::Sender<()>, async_channel::Receiver<()>),
}

impl World {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    /// A property for its getter. One that is not there now is no property
    /// to a caller, and is left out of what is listed.
    fn prop<T>(&self, path: &str, interface: &str, name: &str) -> fdo::Result<T>
    where
        T: TryFrom<Variant<'static>>,
    {
        let value = self.state().get(path, interface, name).cloned();
        value
            .and_then(|value| T::try_from(value).ok())
            .ok_or_else(|| fdo::Error::InvalidArgs(format!("No such property '{name}'")))
    }

    /// A property a caller writes, kept and written down: zbus says it
    /// changed once the setter is done.
    fn write(&self, path: &str, interface: &'static str, name: &'static str, value: impl Into<Variant<'static>>) {
        let value = value.into();
        let mut state = self.state();
        let object = if interface == DEVICE1 {
            format!(" {}", leaf(path))
        } else {
            String::new()
        };
        state.called(format!("{}.Set{object} {name} {value}", leaf_of(interface)));
        state.store(path, interface, name, value);
    }

    /// An alias a caller writes: an empty one is the plain one again.
    fn rename(&self, path: &str, interface: &'static str, alias: String) {
        let alias = if alias.is_empty() {
            self.state().plain_alias(path, interface)
        } else {
            alias
        };
        self.write(path, interface, "Alias", alias);
    }

    /// Tells the bus what changed: properties as PropertiesChanged, an
    /// object's interface gone or come through the object server, whose
    /// object manager says so.
    async fn say(self: &Arc<Self>, bus: &Connection) {
        let _ = self.turn.0.send(()).await;
        let changes = self.state().changes();
        for said in &changes.said {
            let body = (said.interface, &said.changed, &said.invalidated);
            let sent = bus
                .emit_signal(
                    None::<&str>,
                    said.path.as_str(),
                    "org.freedesktop.DBus.Properties",
                    "PropertiesChanged",
                    &body,
                )
                .await;
            if let Err(error) = sent {
                eprintln!("fake_bluez: {}: {error}", said.path);
            }
        }
        let server = bus.object_server();
        for (path, interface) in &changes.gone {
            let name = InterfaceName::from_static_str_unchecked(interface);
            if let Err(error) = server.remove_named(path.as_str(), name).await {
                eprintln!("fake_bluez: {path}: {error}");
            }
        }
        for (path, interface) in changes.come {
            let world = self.clone();
            let served = match interface {
                ADAPTER1 => server.at(path.as_str(), Adapter(world)).await.map(drop),
                DEVICE1 => server
                    .at(
                        path.as_str(),
                        Device {
                            world,
                            path: path.clone(),
                        },
                    )
                    .await
                    .map(drop),
                _ => server
                    .at(
                        path.as_str(),
                        Battery {
                            world,
                            path: path.clone(),
                        },
                    )
                    .await
                    .map(drop),
            };
            if let Err(error) = served {
                eprintln!("fake_bluez: {path}: {error}");
            }
        }
        let _ = self.turn.1.recv().await;
    }
}

/// An interface's name without its prefix: how a call is written down.
fn leaf_of(interface: &str) -> &str {
    interface.rsplit('.').next().unwrap_or(interface)
}

struct Adapter(Arc<World>);

impl Adapter {
    fn prop<T: TryFrom<Variant<'static>>>(&self, name: &str) -> fdo::Result<T> {
        self.0.prop(ADAPTER, ADAPTER1, name)
    }
}

#[interface(name = "org.bluez.Adapter1")]
impl Adapter {
    #[zbus(property)]
    fn address(&self) -> fdo::Result<String> {
        self.prop("Address")
    }

    #[zbus(property)]
    fn name(&self) -> fdo::Result<String> {
        self.prop("Name")
    }

    #[zbus(property)]
    fn alias(&self) -> fdo::Result<String> {
        self.prop("Alias")
    }

    #[zbus(property)]
    fn set_alias(&self, alias: String) {
        self.0.rename(ADAPTER, ADAPTER1, alias);
    }

    #[zbus(property)]
    fn powered(&self) -> fdo::Result<bool> {
        self.prop("Powered")
    }

    #[zbus(property)]
    fn set_powered(&self, on: bool, #[zbus(connection)] bus: &Connection) {
        {
            let mut state = self.0.state();
            state.called(format!("Adapter1.Set Powered {on}"));
            state.power(on, true);
        }
        // Told once the setter is done: while it runs, the object server
        // cannot take the battery away.
        let (world, bus) = (self.0.clone(), bus.clone());
        std::thread::spawn(move || zbus::block_on(world.say(&bus)));
    }

    /// Looks for devices: those nearby come, one at a time, until it stops.
    async fn start_discovery(&self, #[zbus(connection)] bus: &Connection) -> Result<(), Error> {
        {
            let mut state = self.0.state();
            state.called("Adapter1.StartDiscovery".to_owned());
            if !state.flag(ADAPTER, ADAPTER1, "Powered") {
                return Err(Error::NotReady("Resource Not Ready".to_owned()));
            }
            if state.flag(ADAPTER, ADAPTER1, "Discovering") {
                return Err(Error::InProgress("Operation already in progress".to_owned()));
            }
            state.set(ADAPTER, ADAPTER1, "Discovering", true);
        }
        self.0.say(bus).await;
        let (world, bus) = (self.0.clone(), bus.clone());
        std::thread::spawn(move || {
            zbus::block_on(async {
                loop {
                    later(700).await;
                    let found = world.state().find();
                    if !found && !world.state().flag(ADAPTER, ADAPTER1, "Discovering") {
                        break;
                    }
                    if found {
                        world.say(&bus).await;
                    }
                }
            })
        });
        Ok(())
    }

    async fn stop_discovery(&self, #[zbus(connection)] bus: &Connection) -> Result<(), Error> {
        {
            let mut state = self.0.state();
            state.called("Adapter1.StopDiscovery".to_owned());
            if !state.flag(ADAPTER, ADAPTER1, "Discovering") {
                return Err(Error::Failed("No discovery started".to_owned()));
            }
            state.set(ADAPTER, ADAPTER1, "Discovering", false);
        }
        self.0.say(bus).await;
        Ok(())
    }

    /// Written down, by its keys and values: what a test may check.
    fn set_discovery_filter(&self, filter: HashMap<String, OwnedVariant>) {
        let filter: BTreeMap<String, OwnedVariant> = filter.into_iter().collect();
        let words: Vec<String> = filter
            .into_iter()
            .map(|(key, value)| format!("{key}={}", Variant::from(value)))
            .collect();
        self.0
            .state()
            .called(format!("Adapter1.SetDiscoveryFilter {}", words.join(" ")));
    }

    async fn remove_device(&self, device: OwnedObjectPath, #[zbus(connection)] bus: &Connection) -> Result<(), Error> {
        {
            let mut state = self.0.state();
            state.called(format!("Adapter1.RemoveDevice {}", leaf(device.as_str())));
            if !state.devices().iter().any(|path| path == device.as_str()) || !state.remove(device.as_str()) {
                return Err(Error::DoesNotExist("Does Not Exist".to_owned()));
            }
        }
        self.0.say(bus).await;
        Ok(())
    }

    #[zbus(property)]
    fn discoverable(&self) -> fdo::Result<bool> {
        self.prop("Discoverable")
    }

    #[zbus(property)]
    fn set_discoverable(&self, on: bool) {
        self.0.write(ADAPTER, ADAPTER1, "Discoverable", on);
    }

    #[zbus(property)]
    fn pairable(&self) -> fdo::Result<bool> {
        self.prop("Pairable")
    }

    #[zbus(property)]
    fn set_pairable(&self, on: bool) {
        self.0.write(ADAPTER, ADAPTER1, "Pairable", on);
    }

    #[zbus(property)]
    fn discovering(&self) -> fdo::Result<bool> {
        self.prop("Discovering")
    }
}

struct Device {
    world: Arc<World>,
    path: String,
}

impl Device {
    fn prop<T: TryFrom<Variant<'static>>>(&self, name: &str) -> fdo::Result<T> {
        self.world.prop(&self.path, DEVICE1, name)
    }
}

#[interface(name = "org.bluez.Device1")]
impl Device {
    #[zbus(property)]
    fn address(&self) -> fdo::Result<String> {
        self.prop("Address")
    }

    #[zbus(property)]
    fn name(&self) -> fdo::Result<String> {
        self.prop("Name")
    }

    #[zbus(property)]
    fn alias(&self) -> fdo::Result<String> {
        self.prop("Alias")
    }

    #[zbus(property)]
    fn set_alias(&self, alias: String) {
        self.world.rename(&self.path, DEVICE1, alias);
    }

    #[zbus(property)]
    fn icon(&self) -> fdo::Result<String> {
        self.prop("Icon")
    }

    #[zbus(property)]
    fn class(&self) -> fdo::Result<u32> {
        self.prop("Class")
    }

    #[zbus(property)]
    fn paired(&self) -> fdo::Result<bool> {
        self.prop("Paired")
    }

    #[zbus(property)]
    fn bonded(&self) -> fdo::Result<bool> {
        self.prop("Bonded")
    }

    #[zbus(property)]
    fn trusted(&self) -> fdo::Result<bool> {
        self.prop("Trusted")
    }

    #[zbus(property)]
    fn set_trusted(&self, on: bool) {
        self.world.write(&self.path, DEVICE1, "Trusted", on);
    }

    #[zbus(property)]
    fn blocked(&self) -> fdo::Result<bool> {
        self.prop("Blocked")
    }

    #[zbus(property)]
    fn connected(&self) -> fdo::Result<bool> {
        self.prop("Connected")
    }

    #[zbus(property, name = "RSSI")]
    fn rssi(&self) -> fdo::Result<i16> {
        self.prop("RSSI")
    }

    #[zbus(property, name = "UUIDs")]
    fn uuids(&self) -> fdo::Result<Vec<String>> {
        self.prop("UUIDs")
    }

    #[zbus(property)]
    fn adapter(&self) -> fdo::Result<OwnedObjectPath> {
        self.prop("Adapter")
    }

    /// Connects in a moment, or fails, or keeps the caller waiting, as told.
    async fn connect(&self, #[zbus(connection)] bus: &Connection) -> Result<(), Error> {
        let how = {
            let mut state = self.world.state();
            state.called(format!("Device1.Connect {}", leaf(&self.path)));
            if !state.flag(ADAPTER, ADAPTER1, "Powered") {
                return Err(Error::NotReady("Resource Not Ready".to_owned()));
            }
            state.connecting
        };
        match how {
            Connecting::Works => {
                later(300).await;
                self.world.state().connect(&self.path, true);
                self.world.say(bus).await;
                Ok(())
            }
            Connecting::Fails => {
                later(300).await;
                Err(Error::Failed("br-connection-create-socket".to_owned()))
            }
            Connecting::TimesOut => {
                later(40_000).await;
                Err(Error::Failed("br-connection-page-timeout".to_owned()))
            }
        }
    }

    async fn disconnect(&self, #[zbus(connection)] bus: &Connection) {
        {
            let mut state = self.world.state();
            state.called(format!("Device1.Disconnect {}", leaf(&self.path)));
            state.connect(&self.path, false);
        }
        self.world.say(bus).await;
    }

    /// Pairs as told, asking the agent what it must; paired, it is bonded.
    async fn pair(&self, #[zbus(connection)] bus: &Connection) -> Result<(), Error> {
        let (how, agent, stop) = {
            let mut state = self.world.state();
            state.called(format!("Device1.Pair {}", leaf(&self.path)));
            if !state.flag(ADAPTER, ADAPTER1, "Powered") {
                return Err(Error::NotReady("Resource Not Ready".to_owned()));
            }
            if state.flag(&self.path, DEVICE1, "Paired") {
                return Err(Error::AlreadyExists("Already Exists".to_owned()));
            }
            if state.pairings.contains_key(&self.path) {
                return Err(Error::InProgress("In Progress".to_owned()));
            }
            let (stop, stopped) = async_channel::bounded(1);
            state.pairings.insert(self.path.clone(), stop);
            (std::mem::take(&mut state.pairing), state.agent.clone(), stopped)
        };
        let asked = match select(Box::pin(self.agree(bus, how, agent.clone())), Box::pin(stop.recv())).await {
            Either::Left((answer, _)) => answer,
            Either::Right(_) => {
                if let Some((owner, path)) = &agent {
                    let _ = bus
                        .call_method(Some(owner.as_str()), path, Some(AGENT1), "Cancel", &())
                        .await;
                }
                Err(Error::AuthenticationCanceled("Authentication Canceled".to_owned()))
            }
        };
        let paired = {
            let mut state = self.world.state();
            state.pairings.remove(&self.path);
            let line = match &asked {
                Ok(()) => "paired".to_owned(),
                Err(error) => format!("not paired: {}", zbus::DBusError::name(error)),
            };
            state.called(format!("Device1.Pair {} {line}", leaf(&self.path)));
            if asked.is_ok() {
                state.set(&self.path, DEVICE1, "Paired", true);
                state.set(&self.path, DEVICE1, "Bonded", true);
            }
            asked.is_ok()
        };
        if paired {
            self.world.say(bus).await;
        }
        asked
    }

    async fn cancel_pairing(&self) -> Result<(), Error> {
        let mut state = self.world.state();
        state.called(format!("Device1.CancelPairing {}", leaf(&self.path)));
        match state.pairings.get(&self.path) {
            Some(stop) => {
                let _ = stop.try_send(());
                Ok(())
            }
            None => Err(Error::DoesNotExist("Does Not Exist".to_owned())),
        }
    }
}

impl Device {
    /// What the agent says to a pairing: nothing asked of it for one that
    /// just works or fails.
    async fn agree(
        &self,
        bus: &Connection,
        how: Pairing,
        agent: Option<(String, OwnedObjectPath)>,
    ) -> Result<(), Error> {
        let device = ObjectPath::try_from(self.path.clone()).map_err(|error| Error::Failed(error.to_string()))?;
        match (&how, &agent) {
            (Pairing::JustWorks, _) => {
                later(200).await;
                return Ok(());
            }
            (Pairing::Fail, _) => {
                later(200).await;
                return Err(Error::AuthenticationFailed("Authentication Failed".to_owned()));
            }
            (_, None) => return Err(Error::AuthenticationFailed("No agent to ask".to_owned())),
            _ => {}
        }
        let Some((owner, path)) = &agent else {
            return Err(Error::AuthenticationFailed("No agent to ask".to_owned()));
        };
        let owner = Some(owner.as_str());
        let asked = match &how {
            Pairing::Confirm(key) => {
                let body = (&device, *key);
                bus.call_method(owner, path, Some(AGENT1), "RequestConfirmation", &body)
                    .await
            }
            Pairing::Display(key) => {
                let body = (&device, *key, 6u16);
                bus.call_method(owner, path, Some(AGENT1), "DisplayPasskey", &body)
                    .await
            }
            Pairing::Pin(_) => {
                bus.call_method(owner, path, Some(AGENT1), "RequestPinCode", &(&device,))
                    .await
            }
            _ => {
                bus.call_method(owner, path, Some(AGENT1), "RequestPasskey", &(&device,))
                    .await
            }
        };
        let reply = match asked {
            Ok(reply) => reply,
            Err(zbus::Error::MethodError(name, _, _)) if name.as_str() == "org.bluez.Error.Canceled" => {
                return Err(Error::AuthenticationCanceled("Authentication Canceled".to_owned()));
            }
            Err(_) => return Err(Error::AuthenticationRejected("Authentication Rejected".to_owned())),
        };
        let right = match how {
            Pairing::Pin(pin) => reply.body().deserialize::<String>().is_ok_and(|given| given == pin),
            Pairing::Passkey(key) => reply.body().deserialize::<u32>().is_ok_and(|given| given == key),
            _ => true,
        };
        if !right {
            return Err(Error::AuthenticationFailed("Authentication Failed".to_owned()));
        }
        later(200).await;
        Ok(())
    }
}

struct Battery {
    world: Arc<World>,
    path: String,
}

#[interface(name = "org.bluez.Battery1")]
impl Battery {
    #[zbus(property)]
    fn percentage(&self) -> fdo::Result<u8> {
        self.world.prop(&self.path, BATTERY1, "Percentage")
    }
}

/// Where agents are registered, at /org/bluez. One is kept: the last.
struct Agents(Arc<World>);

/// Who sent a call, as the bus names it.
fn sender(header: &Header<'_>) -> Result<String, Error> {
    header
        .sender()
        .map(ToString::to_string)
        .ok_or_else(|| Error::Failed("no sender".to_owned()))
}

#[interface(name = "org.bluez.AgentManager1")]
impl Agents {
    fn register_agent(
        &self,
        agent: OwnedObjectPath,
        capability: String,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<(), Error> {
        let owner = sender(&header)?;
        let mut state = self.0.state();
        state.called(format!("AgentManager1.RegisterAgent {} {capability}", agent.as_str()));
        if state.agent.as_ref() == Some(&(owner.clone(), agent.clone())) {
            return Err(Error::AlreadyExists("Already Exists".to_owned()));
        }
        state.agent = Some((owner, agent));
        Ok(())
    }

    fn unregister_agent(&self, agent: OwnedObjectPath, #[zbus(header)] header: Header<'_>) -> Result<(), Error> {
        let owner = sender(&header)?;
        let mut state = self.0.state();
        state.called(format!("AgentManager1.UnregisterAgent {}", agent.as_str()));
        if state.agent.as_ref() != Some(&(owner, agent)) {
            return Err(Error::DoesNotExist("Does Not Exist".to_owned()));
        }
        state.agent = None;
        Ok(())
    }

    fn request_default_agent(&self, agent: OwnedObjectPath, #[zbus(header)] header: Header<'_>) -> Result<(), Error> {
        let owner = sender(&header)?;
        let mut state = self.0.state();
        state.called(format!("AgentManager1.RequestDefaultAgent {}", agent.as_str()));
        if state.agent.as_ref() != Some(&(owner, agent)) {
            return Err(Error::DoesNotExist("Does Not Exist".to_owned()));
        }
        Ok(())
    }
}

/// What a test says to the stand-in, beside the object manager.
struct Stand(Arc<World>);

impl Stand {
    /// The path of the device a test names, if there is one.
    fn device(&self, address: &str) -> fdo::Result<String> {
        path_of(address)
            .filter(|path| self.0.state().objects.contains_key(path))
            .ok_or_else(|| fdo::Error::InvalidArgs(format!("{address}: no such device")))
    }
}

#[interface(name = "org.yokoso.Stand")]
impl Stand {
    /// A device the adapter knows, as one paired before: there at once.
    async fn add_device(
        &self,
        address: &str,
        properties: HashMap<String, OwnedVariant>,
        #[zbus(connection)] bus: &Connection,
    ) -> fdo::Result<OwnedObjectPath> {
        let path = path_of(address).ok_or_else(|| fdo::Error::InvalidArgs(format!("{address}: no address")))?;
        let given = given(properties).map_err(fdo::Error::InvalidArgs)?;
        {
            let mut state = self.0.state();
            if state.objects.contains_key(&path) {
                return Err(fdo::Error::InvalidArgs(format!("{address}: there already")));
            }
            state.nearby.retain(|(known, _)| known != address);
            state.add(address, &path, given);
        }
        self.0.say(bus).await;
        OwnedObjectPath::try_from(path).map_err(|error| fdo::Error::Failed(error.to_string()))
    }

    /// What is given of a device, changed, as by the device itself.
    async fn set_device(
        &self,
        address: &str,
        properties: HashMap<String, OwnedVariant>,
        #[zbus(connection)] bus: &Connection,
    ) -> fdo::Result<()> {
        let path = self.device(address)?;
        let given = given(properties).map_err(fdo::Error::InvalidArgs)?;
        self.0.state().put(&path, given);
        self.0.say(bus).await;
        Ok(())
    }

    /// The device gone, as if it had never been seen.
    async fn remove_device(&self, address: &str, #[zbus(connection)] bus: &Connection) -> fdo::Result<()> {
        let path = self.device(address)?;
        self.0.state().remove(&path);
        self.0.say(bus).await;
        Ok(())
    }

    /// A device not known yet, for discovery to find.
    fn add_nearby(&self, address: &str, properties: HashMap<String, OwnedVariant>) -> fdo::Result<()> {
        let path = path_of(address).ok_or_else(|| fdo::Error::InvalidArgs(format!("{address}: no address")))?;
        let given = given(properties).map_err(fdo::Error::InvalidArgs)?;
        let mut state = self.0.state();
        if state.objects.contains_key(&path) || state.nearby.iter().any(|(known, _)| known == address) {
            return Err(fdo::Error::InvalidArgs(format!("{address}: there already")));
        }
        state.nearby.push((address.to_owned(), given));
        Ok(())
    }

    /// How the next Pair goes: `how`, with the passkey or PIN it needs.
    fn pairing(&self, how: &str, value: &str) -> fdo::Result<()> {
        self.0.state().pairing = Pairing::parse(how, value).map_err(fdo::Error::InvalidArgs)?;
        Ok(())
    }

    /// How every Connect goes from now on.
    fn connecting(&self, how: &str) -> fdo::Result<()> {
        self.0.state().connecting = Connecting::parse(how).map_err(fdo::Error::InvalidArgs)?;
        Ok(())
    }

    /// The adapter powered or not, as by its switch.
    async fn power(&self, on: bool, #[zbus(connection)] bus: &Connection) {
        self.0.state().power(on, false);
        self.0.say(bus).await;
    }

    /// A device asks to use a service of this machine: the agent's answer,
    /// `yes`, or the name of its error.
    async fn authorize(&self, address: &str, uuid: &str, #[zbus(connection)] bus: &Connection) -> fdo::Result<String> {
        let path = self.device(address)?;
        let device = ObjectPath::try_from(path).map_err(|error| fdo::Error::Failed(error.to_string()))?;
        let agent = self.0.state().agent.clone();
        let Some((owner, agent)) = agent else {
            return Err(fdo::Error::Failed("no agent".to_owned()));
        };
        let answer = bus
            .call_method(
                Some(owner.as_str()),
                &agent,
                Some(AGENT1),
                "AuthorizeService",
                &(&device, uuid),
            )
            .await;
        Ok(match answer {
            Ok(_) => "yes".to_owned(),
            Err(zbus::Error::MethodError(name, _, _)) => name.to_string(),
            Err(error) => error.to_string(),
        })
    }

    /// What was asked of the stand-in so far, the oldest first.
    fn calls(&self) -> Vec<String> {
        self.0.state().calls.clone()
    }

    /// Forgets the calls so far.
    fn clear(&self) {
        self.0.state().calls.clear();
    }
}

/// A test's agent: writes what it is asked, and answers as it was started.
struct Agent {
    yes: bool,
    /// The PIN or passkey it gives.
    key: String,
}

impl Agent {
    fn heard(&self, question: String) -> Result<(), Error> {
        println!("{question} -> {}", if self.yes { "yes" } else { "no" });
        if self.yes {
            Ok(())
        } else {
            Err(Error::Rejected("Rejected".to_owned()))
        }
    }
}

#[interface(name = "org.bluez.Agent1")]
impl Agent {
    fn release(&self) {
        println!("Release");
    }

    fn request_pin_code(&self, device: OwnedObjectPath) -> Result<String, Error> {
        self.heard(format!("RequestPinCode {} {}", leaf(device.as_str()), self.key))?;
        Ok(self.key.clone())
    }

    fn display_pin_code(&self, device: OwnedObjectPath, pin: String) {
        println!("DisplayPinCode {} {pin}", leaf(device.as_str()));
    }

    fn request_passkey(&self, device: OwnedObjectPath) -> Result<u32, Error> {
        self.heard(format!("RequestPasskey {} {}", leaf(device.as_str()), self.key))?;
        self.key.parse().map_err(|_| Error::Rejected("no passkey".to_owned()))
    }

    fn display_passkey(&self, device: OwnedObjectPath, passkey: u32, entered: u16) {
        println!("DisplayPasskey {} {passkey:06} {entered}", leaf(device.as_str()));
    }

    fn request_confirmation(&self, device: OwnedObjectPath, passkey: u32) -> Result<(), Error> {
        self.heard(format!("RequestConfirmation {} {passkey:06}", leaf(device.as_str())))
    }

    fn request_authorization(&self, device: OwnedObjectPath) -> Result<(), Error> {
        self.heard(format!("RequestAuthorization {}", leaf(device.as_str())))
    }

    fn authorize_service(&self, device: OwnedObjectPath, uuid: String) -> Result<(), Error> {
        self.heard(format!("AuthorizeService {} {uuid}", leaf(device.as_str())))
    }

    fn cancel(&self) {
        println!("Cancel");
    }
}

/// Serves as the default agent until stopped.
async fn agent(bus: &Connection, yes: bool, key: String) -> zbus::Result<()> {
    const PATH: &str = "/zyxw/agent";
    bus.object_server().at(PATH, Agent { yes, key }).await?;
    let path = ObjectPath::from_static_str_unchecked(PATH);
    let manager = Some(AGENT_MANAGER1);
    bus.call_method(
        Some("org.bluez"),
        "/org/bluez",
        manager,
        "RegisterAgent",
        &(&path, "KeyboardDisplay"),
    )
    .await?;
    bus.call_method(
        Some("org.bluez"),
        "/org/bluez",
        manager,
        "RequestDefaultAgent",
        &(&path,),
    )
    .await?;
    println!("agent registered");
    std::future::pending::<()>().await;
    Ok(())
}

fn main() -> zbus::Result<()> {
    // The stand's bus only: without its address this would be the machine's
    // own.
    if std::env::var_os("DBUS_SYSTEM_BUS_ADDRESS").is_none() {
        eprintln!("fake_bluez: no DBUS_SYSTEM_BUS_ADDRESS: it serves a stand's bus only");
        std::process::exit(1);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    zbus::block_on(async {
        let bus = Connection::system().await?;
        if args.first().is_some_and(|word| word == "--agent") {
            let yes = args.get(1).is_none_or(|word| word == "yes");
            return agent(&bus, yes, args.get(2).cloned().unwrap_or_default()).await;
        }
        let world = Arc::new(World {
            state: Mutex::new(State::new()),
            turn: async_channel::bounded(1),
        });
        let server = bus.object_server();
        server.at("/", ObjectManager).await?;
        server.at("/", Stand(world.clone())).await?;
        server.at("/org/bluez", Agents(world.clone())).await?;
        world.say(&bus).await;
        bus.request_name("org.bluez").await?;
        println!("serving org.bluez");
        std::future::pending::<()>().await;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ADDRESS: &str = "AA:00:00:00:00:01";

    fn path() -> String {
        path_of(ADDRESS).unwrap()
    }

    /// A state the bus knows all of, with one device as given.
    fn with_device(given: Props) -> State {
        let mut state = State::new();
        state.add(ADDRESS, &path(), given);
        state.changes();
        state
    }

    fn owned(value: impl Into<Variant<'static>>) -> OwnedVariant {
        value.into().try_into_owned().unwrap()
    }

    #[test]
    fn a_path_is_made_of_an_address_alone() {
        assert_eq!(path().as_str(), "/org/bluez/hci0/dev_AA_00_00_00_00_01");
        for wrong in [
            "",
            "AA:00:00:00:00",
            "AA:00:00:00:00:0",
            "aa:00:00:00:00:01",
            "AA-00-00-00-00-01",
        ] {
            assert_eq!(path_of(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn what_is_given_is_checked_by_name_and_type() {
        let fine = given(HashMap::from([
            ("Name".to_owned(), owned("Headphones")),
            ("RSSI".to_owned(), owned(-40i16)),
            ("Percentage".to_owned(), owned(80u8)),
        ]));
        assert_eq!(fine.unwrap().len(), 3);
        assert!(given(HashMap::from([("Nmae".to_owned(), owned("Headphones"))])).is_err());
        assert!(given(HashMap::from([("RSSI".to_owned(), owned(-40i32))])).is_err());
        assert!(given(HashMap::from([("Address".to_owned(), owned(ADDRESS))])).is_err());
    }

    #[test]
    fn a_new_device_comes_whole() {
        let mut state = State::new();
        state.changes();
        state.add(ADDRESS, &path(), Props::from([("Name", Variant::from("Headphones"))]));
        let changes = state.changes();
        assert_eq!(changes.come, [(path(), DEVICE1)]);
        assert!(changes.said.is_empty() && changes.gone.is_empty());
        assert_eq!(state.get(&path(), DEVICE1, "Alias"), Some(&Variant::from("Headphones")));
        assert!(!state.flag(&path(), DEVICE1, "Paired"));
        assert_eq!(state.changes(), Changes::default());
    }

    #[test]
    fn an_alias_follows_the_name_until_one_is_given() {
        let mut state = with_device(Props::new());
        assert_eq!(
            state.get(&path(), DEVICE1, "Alias"),
            Some(&Variant::from("AA-00-00-00-00-01"))
        );
        state.put(&path(), Props::from([("Name", Variant::from("Mouse"))]));
        assert_eq!(state.get(&path(), DEVICE1, "Alias"), Some(&Variant::from("Mouse")));
        state.put(&path(), Props::from([("Alias", Variant::from("Mine"))]));
        state.put(&path(), Props::from([("Name", Variant::from("Other"))]));
        assert_eq!(state.get(&path(), DEVICE1, "Alias"), Some(&Variant::from("Mine")));
    }

    #[test]
    fn changes_are_said_once_with_their_last_value() {
        let mut state = with_device(Props::new());
        state.set(&path(), DEVICE1, "Trusted", true);
        state.set(&path(), DEVICE1, "Trusted", true);
        state.set(&path(), DEVICE1, "Blocked", true);
        state.set(&path(), DEVICE1, "Blocked", false);
        state.set(ADAPTER, ADAPTER1, "Discovering", true);
        let said = state.changes().said;
        assert_eq!(said.len(), 2);
        assert_eq!((said[0].path.as_str(), said[0].interface), (path().as_str(), DEVICE1));
        let changed = Props::from([("Trusted", Variant::from(true)), ("Blocked", Variant::from(false))]);
        assert_eq!(said[0].changed, changed);
        assert_eq!(said[1].changed, Props::from([("Discovering", Variant::from(true))]));
        assert_eq!(state.changes(), Changes::default());
    }

    #[test]
    fn a_property_gone_is_said_by_its_name() {
        let mut state = with_device(Props::from([("RSSI", Variant::from(-40i16))]));
        state
            .objects
            .get_mut(&path())
            .unwrap()
            .get_mut(DEVICE1)
            .unwrap()
            .remove("RSSI");
        state.unsaid.push((path(), DEVICE1, "RSSI"));
        let said = state.changes().said;
        assert_eq!(said[0].invalidated, ["RSSI"]);
        assert!(said[0].changed.is_empty());
    }

    #[test]
    fn a_battery_is_there_while_its_device_is_connected() {
        let mut state = with_device(Props::from([("Percentage", Variant::from(80u8))]));
        assert_eq!(state.get(&path(), BATTERY1, "Percentage"), None);
        state.put(&path(), Props::from([("Connected", Variant::from(true))]));
        let changes = state.changes();
        assert_eq!(changes.come, [(path(), BATTERY1)]);
        assert_eq!(changes.said.len(), 1);
        state.put(&path(), Props::from([("Percentage", Variant::from(70u8))]));
        let said = state.changes().said;
        assert_eq!(said[0].changed, Props::from([("Percentage", Variant::from(70u8))]));
        state.put(&path(), Props::from([("Connected", Variant::from(false))]));
        assert_eq!(state.changes().gone, [(path(), BATTERY1)]);
    }

    #[test]
    fn a_device_removed_takes_its_changes_with_it() {
        let mut state = with_device(Props::new());
        state.set(&path(), DEVICE1, "Trusted", true);
        assert!(state.remove(&path()));
        let changes = state.changes();
        assert_eq!(changes.gone, [(path(), DEVICE1)]);
        assert!(changes.said.is_empty());
        assert!(!state.remove(&path()));
    }

    #[test]
    fn power_off_disconnects_every_device_and_stops_looking() {
        let mut state = with_device(Props::from([
            ("Connected", Variant::from(true)),
            ("Percentage", Variant::from(80u8)),
        ]));
        let other = path_of("AA:00:00:00:00:02").unwrap();
        state.add(
            "AA:00:00:00:00:02",
            &other,
            Props::from([("Connected", Variant::from(true))]),
        );
        state.set(ADAPTER, ADAPTER1, "Discovering", true);
        state.changes();
        state.power(false, false);
        assert!(!state.flag(&path(), DEVICE1, "Connected") && !state.flag(&other, DEVICE1, "Connected"));
        let changes = state.changes();
        assert_eq!(changes.gone, [(path(), BATTERY1)]);
        let adapter = changes.said.iter().find(|said| said.path == ADAPTER).unwrap();
        let off = Props::from([("Powered", Variant::from(false)), ("Discovering", Variant::from(false))]);
        assert_eq!(adapter.changed, off);
        state.power(true, true);
        assert!(state.flag(ADAPTER, ADAPTER1, "Powered"));
        assert!(state.changes().said.is_empty());
    }

    #[test]
    fn discovery_finds_those_nearby_one_at_a_time() {
        let mut state = State::new();
        state.changes();
        state
            .nearby
            .push((ADDRESS.to_owned(), Props::from([("Name", Variant::from("Mouse"))])));
        state.nearby.push(("AA:00:00:00:00:02".to_owned(), Props::new()));
        assert!(!state.find(), "found while not looking");
        state.set(ADAPTER, ADAPTER1, "Discovering", true);
        assert!(state.find());
        assert_eq!(state.get(&path(), DEVICE1, "Alias"), Some(&Variant::from("Mouse")));
        assert_eq!(state.devices(), [path()]);
        assert!(state.find());
        assert!(!state.find());
        assert_eq!(state.devices().len(), 2);
    }

    #[test]
    fn a_pairing_is_told_by_how_and_its_answer() {
        assert_eq!(Pairing::parse("confirm", "123456"), Ok(Pairing::Confirm(123456)));
        assert_eq!(Pairing::parse("pin", "0000"), Ok(Pairing::Pin("0000".to_owned())));
        assert_eq!(Pairing::parse("just-works", ""), Ok(Pairing::JustWorks));
        assert_eq!(Pairing::parse("fail", ""), Ok(Pairing::Fail));
        assert!(Pairing::parse("confirm", "1234567").is_err());
        assert!(Pairing::parse("passkey", "x").is_err());
        assert!(Pairing::parse("pin", "").is_err());
        assert!(Pairing::parse("guess", "1").is_err());
        assert_eq!(Connecting::parse("timeout"), Ok(Connecting::TimesOut));
        assert!(Connecting::parse("maybe").is_err());
    }
}
