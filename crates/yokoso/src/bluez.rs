//! BlueZ, on the system bus: the adapter, its devices, and the pairing agent
//! the shell is to it. Read whole on BlueZ's own signals, a burst of them
//! once; never on a timer. What the page asks comes on a channel; each thing
//! asked runs on a thread of its own, as pairing waits for the user, and
//! says how it ended.

// Until the page is here to use it.
#![allow(dead_code)]

use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::Duration,
};

use futures_util::{FutureExt, StreamExt, stream::select_all};
use zbus::{
    Connection, MatchRule, MessageStream, ObjectPath, OwnedObjectPath, OwnedVariant, Proxy,
    fdo::DBusProxy,
    proxy::{Builder, CacheProperties},
};

const BLUEZ: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";
const BATTERY: &str = "org.bluez.Battery1";
/// Where the shell's pairing agent is on the bus.
const AGENT: &str = "/org/yokoso/agent";

/// A device the adapter knows: paired once, or heard nearby.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    /// Its object on the bus.
    pub path: String,
    pub address: String,
    /// What it is called: the name given it here, else its own.
    pub name: String,
    /// Whether it has a name at all: one without is only an address.
    pub named: bool,
    /// The icon BlueZ names for its kind: "audio-headset", "input-mouse".
    pub icon: String,
    pub paired: bool,
    pub trusted: bool,
    pub connected: bool,
    /// How loud it was heard, in dBm: only while looking for devices.
    pub rssi: Option<i16>,
    /// Percent, where it tells.
    pub battery: Option<u8>,
}

/// The adapter and what it knows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Radio {
    /// Its object on the bus.
    pub path: String,
    pub powered: bool,
    /// Looking for devices nearby.
    pub discovering: bool,
    /// Connected ones first, then paired ones, then the rest, each by name.
    pub devices: Vec<Device>,
}

/// What BlueZ says.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Blue {
    /// No BlueZ on the bus.
    #[default]
    Absent,
    /// BlueZ, and no adapter.
    NoAdapter,
    Up(Radio),
}

/// What the user says to a question of the agent's.
#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    Yes,
    No,
    /// A PIN or a passkey typed.
    Code(String),
}

/// What the page asks.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Power(bool),
    /// Looking for devices nearby, or no more.
    Discover(bool),
    /// These by the device's path.
    Connect(String),
    Disconnect(String),
    /// Paired, then trusted and connected.
    Pair(String),
    /// A pairing under way given up.
    CancelPair(String),
    Forget(String),
    /// The answer to what the agent asked.
    Answer(Reply),
}

impl Ask {
    /// The device it is about, and the word for it in what is said back.
    fn about(&self) -> (&str, &'static str) {
        match self {
            Ask::Power(_) => ("", "power"),
            Ask::Discover(_) => ("", "discover"),
            Ask::Connect(path) => (path, "connect"),
            Ask::Disconnect(path) => (path, "disconnect"),
            Ask::Pair(path) => (path, "pair"),
            Ask::CancelPair(path) => (path, "cancel"),
            Ask::Forget(path) => (path, "forget"),
            Ask::Answer(_) => ("", "answer"),
        }
    }
}

/// What BlueZ wants to know, or shows, of a device being paired.
#[derive(Clone, Debug, PartialEq)]
pub enum Asked {
    /// A code to be the same here and on the device: yes or no.
    Confirm(String),
    /// A yes or no, with no code.
    Accept,
    /// A service of a device not trusted, by its UUID: yes or no.
    Service(String),
    /// A PIN to type here.
    Pin,
    /// A passkey, six digits, to type here.
    Passkey,
    /// A code to type on the device; nothing to answer.
    Show(String),
}

/// A question of the agent's, about the device at `device`.
#[derive(Clone, Debug, PartialEq)]
pub struct Prompt {
    pub device: String,
    pub asked: Asked,
}

/// What the page hears.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    State(Blue),
    /// The question there is now, or none any more.
    Prompt(Option<Prompt>),
    /// Something asked is over: `what` of the device at `device`, and why
    /// it failed if it did.
    Done {
        device: String,
        what: &'static str,
        error: Option<String>,
    },
}

/// Everything BlueZ has, as its object manager tells it.
pub type Objects = HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedVariant>>>;

fn property<T: TryFrom<OwnedVariant>>(properties: &HashMap<String, OwnedVariant>, name: &str) -> Option<T> {
    properties.get(name).cloned().and_then(|value| T::try_from(value).ok())
}

/// The first adapter there is, by its path, and the devices under it:
/// connected ones first, then paired ones, then by name.
pub fn radio(objects: &Objects) -> Blue {
    let Some((path, adapter)) = objects
        .iter()
        .filter_map(|(path, interfaces)| Some((path.as_str(), interfaces.get(ADAPTER)?)))
        .min_by_key(|(path, _)| *path)
    else {
        return Blue::NoAdapter;
    };
    let under = format!("{path}/");
    let mut devices: Vec<Device> = objects
        .iter()
        .filter(|(device, _)| device.as_str().starts_with(&under))
        .filter_map(|(device, interfaces)| {
            let properties = interfaces.get(DEVICE)?;
            let address: String = property(properties, "Address").unwrap_or_default();
            let name: Option<String> = property(properties, "Name");
            let alias: Option<String> = property(properties, "Alias");
            Some(Device {
                path: device.to_string(),
                named: name.as_ref().is_some_and(|name| !name.is_empty()),
                name: alias
                    .filter(|alias| !alias.is_empty())
                    .or(name)
                    .unwrap_or_else(|| address.clone()),
                address,
                icon: property(properties, "Icon").unwrap_or_default(),
                paired: property(properties, "Paired").unwrap_or(false),
                trusted: property(properties, "Trusted").unwrap_or(false),
                connected: property(properties, "Connected").unwrap_or(false),
                rssi: property(properties, "RSSI"),
                battery: interfaces
                    .get(BATTERY)
                    .and_then(|battery| property(battery, "Percentage")),
            })
        })
        .collect();
    devices.sort_by(|a, b| {
        (b.connected, b.paired)
            .cmp(&(a.connected, a.paired))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.address.cmp(&b.address))
    });
    Blue::Up(Radio {
        path: path.to_owned(),
        powered: property(adapter, "Powered").unwrap_or(false),
        discovering: property(adapter, "Discovering").unwrap_or(false),
        devices,
    })
}

/// Why something failed, in words for the page: BlueZ's error by its name,
/// and what it said with it.
pub fn why(name: &str, said: &str) -> String {
    let short = name.strip_prefix("org.bluez.Error.").unwrap_or(name);
    match short {
        "AuthenticationFailed" => "The code was wrong, or it refused".into(),
        "AuthenticationCanceled" => "Pairing was called off".into(),
        "AuthenticationRejected" => "It refused to pair".into(),
        "AuthenticationTimeout" => "It didn't answer in time".into(),
        "ConnectionAttemptFailed" => "Couldn't reach it".into(),
        "NotReady" => "Bluetooth is off".into(),
        "InProgress" => "Already on its way".into(),
        "AlreadyExists" => "Already paired".into(),
        "AlreadyConnected" => "Already connected".into(),
        "NotAvailable" | "DoesNotExist" => "It isn't there any more".into(),
        "Failed" if said.contains("page-timeout") || said.contains("Host is down") => "Out of reach, or off".into(),
        "Failed" if said.contains("profile-unavailable") => "Nothing here it can connect to".into(),
        _ if !said.is_empty() => said.to_owned(),
        _ => short.to_owned(),
    }
}

fn reason(error: &zbus::Error) -> String {
    match error {
        zbus::Error::MethodError(name, said, _) => why(name.as_str(), said.as_deref().unwrap_or_default()),
        zbus::Error::FDO(error) => why("", &error.to_string()),
        other => other.to_string(),
    }
}

async fn proxy<'a>(bus: &Connection, path: &'a str, interface: &'a str) -> zbus::Result<Proxy<'a>> {
    Builder::<Proxy>::new(bus)
        .destination(BLUEZ)
        .path(path)
        .interface(interface)
        .cache_properties(CacheProperties::No)
        .build()
        .await
}

async fn read(bus: &Connection) -> zbus::Result<Blue> {
    let manager = proxy(bus, "/", "org.freedesktop.DBus.ObjectManager").await?;
    let objects: Objects = manager.call("GetManagedObjects", &()).await?;
    Ok(radio(&objects))
}

/// The one waiting for the user's answer, if a question is open.
type Waiting = Arc<Mutex<Option<async_channel::Sender<Reply>>>>;

/// The pairing agent: what BlueZ asks of it goes to the page as a prompt,
/// and the call waits for what the user does.
struct Agent {
    prompts: async_channel::Sender<Option<Prompt>>,
    waiting: Waiting,
}

/// How the agent says no, in BlueZ's words.
#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.bluez.Error")]
enum Refused {
    #[zbus(error)]
    ZBus(zbus::Error),
    Rejected(String),
    Canceled(String),
}

impl Agent {
    /// Asks the page, and waits: for an answer, or for BlueZ to call the
    /// question off.
    async fn ask(&self, device: &ObjectPath<'_>, asked: Asked) -> Result<Reply, Refused> {
        let (answer, heard) = async_channel::bounded(1);
        *self.waiting.lock().expect("not poisoned") = Some(answer);
        let prompt = Prompt {
            device: device.to_string(),
            asked,
        };
        let _ = self.prompts.send(Some(prompt)).await;
        match heard.recv().await {
            Ok(Reply::No) => Err(Refused::Rejected("Refused".into())),
            Ok(reply) => Ok(reply),
            Err(_) => Err(Refused::Canceled("Called off".into())),
        }
    }

    /// A code for the user to type on the device: shown, nothing waited for.
    async fn show(&self, device: &ObjectPath<'_>, code: String) {
        let prompt = Prompt {
            device: device.to_string(),
            asked: Asked::Show(code),
        };
        let _ = self.prompts.send(Some(prompt)).await;
    }
}

#[zbus::interface(name = "org.bluez.Agent1")]
impl Agent {
    fn release(&self) {}

    async fn request_pin_code(&self, device: ObjectPath<'_>) -> Result<String, Refused> {
        match self.ask(&device, Asked::Pin).await? {
            Reply::Code(code) => Ok(code),
            _ => Err(Refused::Rejected("No code".into())),
        }
    }

    async fn display_pin_code(&self, device: ObjectPath<'_>, pincode: String) {
        self.show(&device, pincode).await;
    }

    async fn request_passkey(&self, device: ObjectPath<'_>) -> Result<u32, Refused> {
        match self.ask(&device, Asked::Passkey).await? {
            Reply::Code(code) => code
                .trim()
                .parse()
                .map_err(|_| Refused::Rejected("Not a number".into())),
            _ => Err(Refused::Rejected("No code".into())),
        }
    }

    async fn display_passkey(&self, device: ObjectPath<'_>, passkey: u32, _entered: u16) {
        self.show(&device, format!("{passkey:06}")).await;
    }

    async fn request_confirmation(&self, device: ObjectPath<'_>, passkey: u32) -> Result<(), Refused> {
        self.ask(&device, Asked::Confirm(format!("{passkey:06}")))
            .await
            .map(drop)
    }

    async fn request_authorization(&self, device: ObjectPath<'_>) -> Result<(), Refused> {
        self.ask(&device, Asked::Accept).await.map(drop)
    }

    async fn authorize_service(&self, device: ObjectPath<'_>, uuid: String) -> Result<(), Refused> {
        self.ask(&device, Asked::Service(uuid)).await.map(drop)
    }

    /// BlueZ calls the question off: the one waiting hears its channel
    /// close, and the page that there is nothing to answer.
    async fn cancel(&self) {
        self.waiting.lock().expect("not poisoned").take();
        let _ = self.prompts.send(None).await;
    }
}

/// Does what was asked, to the adapter at `radio`.
async fn carry(bus: &Connection, radio: &str, ask: &Ask) -> zbus::Result<()> {
    let adapter = proxy(bus, radio, ADAPTER).await?;
    match ask {
        Ask::Power(on) => adapter.set_property("Powered", *on).await?,
        Ask::Discover(true) => adapter.call_method("StartDiscovery", &()).await.map(drop)?,
        Ask::Discover(false) => adapter.call_method("StopDiscovery", &()).await.map(drop)?,
        Ask::Connect(path) => {
            let device = proxy(bus, path, DEVICE).await?;
            device.call_method("Connect", &()).await?;
        }
        Ask::Disconnect(path) => {
            let device = proxy(bus, path, DEVICE).await?;
            device.call_method("Disconnect", &()).await?;
        }
        Ask::Pair(path) => {
            let device = proxy(bus, path, DEVICE).await?;
            // An adapter that is not pairable pairs and keeps no key: it is
            // for as long as this takes, and then as it was.
            let pairable: bool = adapter.get_property("Pairable").await.unwrap_or(true);
            if !pairable {
                adapter.set_property("Pairable", true).await?;
            }
            let paired = device.call_method("Pair", &()).await;
            if !pairable {
                let _ = adapter.set_property("Pairable", false).await;
            }
            paired?;
            device.set_property("Trusted", true).await?;
            device.call_method("Connect", &()).await?;
        }
        Ask::CancelPair(path) => {
            let device = proxy(bus, path, DEVICE).await?;
            device.call_method("CancelPairing", &()).await?;
        }
        Ask::Forget(path) => {
            let device = ObjectPath::try_from(path.as_str())?;
            adapter.call_method("RemoveDevice", &(device,)).await?;
        }
        Ask::Answer(_) => {}
    }
    Ok(())
}

enum Wake {
    /// BlueZ signalled: something of its objects changed.
    Changed,
    /// Its name on the bus changed hands.
    Gone,
    Ask(Ask),
    Prompt(Option<Prompt>),
    Done(Said),
}

async fn run(send: &impl Fn(Said) -> bool, asks: async_channel::Receiver<Ask>) -> zbus::Result<()> {
    // Signals on a connection of their own: on the one that asks, a burst of
    // them filling its queue would hold back the replies, for ever.
    let listening = Connection::system().await?;
    let bus = Connection::system().await?;
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(BLUEZ)
        .build()?;
    let signals = MessageStream::for_match_rule(rule, &listening, None).await?;
    let owners = DBusProxy::new(&listening)
        .await?
        .receive_name_owner_changed_with_args(&[(0, BLUEZ)])
        .await?;
    let mut blue = read(&bus).await?;
    // The agent, on the connection that asks: BlueZ calls it there.
    let (prompts, prompted) = async_channel::unbounded();
    let waiting = Waiting::default();
    let agent = Agent {
        prompts,
        waiting: waiting.clone(),
    };
    bus.object_server().at(AGENT, agent).await?;
    let agents = proxy(&bus, "/org/bluez", "org.bluez.AgentManager1").await?;
    let path = ObjectPath::try_from(AGENT)?;
    match agents.call_method("RegisterAgent", &(&path, "KeyboardDisplay")).await {
        Ok(_) => {
            if let Err(error) = agents.call_method("RequestDefaultAgent", &(&path,)).await {
                tracing::warn!(%error, "not the default pairing agent");
            }
        }
        Err(error) => tracing::warn!(%error, "no pairing agent with BlueZ"),
    }
    if !send(Said::State(blue.clone())) {
        return Ok(());
    }
    let (done, ended) = async_channel::unbounded();
    let mut wakes = select_all([
        signals.map(|_| Wake::Changed).boxed(),
        owners.map(|_| Wake::Gone).boxed(),
        asks.map(Wake::Ask).boxed(),
        prompted.map(Wake::Prompt).boxed(),
        ended.map(Wake::Done).boxed(),
    ]);
    // What came while a burst of signals was read past.
    let mut kept = VecDeque::new();
    loop {
        let wake = match kept.pop_front() {
            Some(wake) => wake,
            None => match wakes.next().await {
                Some(wake) => wake,
                None => return Ok(()),
            },
        };
        let said = match wake {
            Wake::Changed => {
                // A burst is read once.
                while let Some(Some(next)) = wakes.next().now_or_never() {
                    if !matches!(next, Wake::Changed) {
                        kept.push_back(next);
                    }
                }
                let now = read(&bus).await?;
                if now == blue {
                    continue;
                }
                blue = now;
                Said::State(blue.clone())
            }
            Wake::Gone => return Err(zbus::Error::Failure("BlueZ went away".into())),
            Wake::Ask(Ask::Answer(reply)) => {
                if let Some(answer) = waiting.lock().expect("not poisoned").take() {
                    let _ = answer.try_send(reply);
                }
                Said::Prompt(None)
            }
            Wake::Ask(ask) => {
                let (device, what) = ask.about();
                let device = device.to_owned();
                let Blue::Up(radio) = &blue else {
                    let error = Some("No Bluetooth adapter".to_owned());
                    if !send(Said::Done { device, what, error }) {
                        return Ok(());
                    }
                    continue;
                };
                let (bus, done, radio) = (bus.clone(), done.clone(), radio.path.clone());
                let spawned = std::thread::Builder::new().name("bluez-ask".into()).spawn(move || {
                    let error = zbus::block_on(carry(&bus, &radio, &ask))
                        .err()
                        .map(|error| reason(&error));
                    let _ = done.send_blocking(Said::Done { device, what, error });
                });
                if let Err(error) = spawned {
                    tracing::warn!(%error, "no thread for what was asked of BlueZ");
                }
                continue;
            }
            Wake::Prompt(prompt) => Said::Prompt(prompt),
            Wake::Done(said) => said,
        };
        if !send(said) {
            return Ok(());
        }
    }
}

/// Waits for BlueZ to take its name on the bus; whether there was a wait.
async fn appears() -> zbus::Result<bool> {
    let bus = Connection::system().await?;
    let dbus = DBusProxy::new(&bus).await?;
    let mut owners = dbus.receive_name_owner_changed_with_args(&[(0, BLUEZ)]).await?;
    if dbus.name_has_owner(BLUEZ.try_into()?).await? {
        return Ok(false);
    }
    while let Some(change) = owners.next().await {
        if change.args()?.new_owner().is_some() {
            return Ok(true);
        }
    }
    Err(zbus::Error::Failure("the bus went away".into()))
}

/// BlueZ on a thread of its own: `send` hears what it says; what is sent on
/// the returned channel is asked of it. Without BlueZ it says so, and waits
/// for it to come to the bus.
pub fn listen(send: impl Fn(Said) -> bool + Send + 'static) -> async_channel::Sender<Ask> {
    let (asks, heard) = async_channel::unbounded();
    let spawned = std::thread::Builder::new().name("bluez".into()).spawn(move || {
        let mut said = false;
        loop {
            match zbus::block_on(run(&send, heard.clone())) {
                Ok(()) => return,
                Err(error) => {
                    if !said {
                        tracing::info!(%error, "no BlueZ");
                        said = true;
                    }
                }
            }
            if !send(Said::Prompt(None)) || !send(Said::State(Blue::Absent)) {
                return;
            }
            // There and failing all the same, or no bus: a while between
            // tries.
            if !matches!(zbus::block_on(appears()), Ok(true)) {
                std::thread::sleep(Duration::from_secs(5));
            }
        }
    });
    if let Err(error) = spawned {
        tracing::warn!(%error, "no thread for BlueZ");
    }
    asks
}

#[cfg(test)]
mod tests {
    use zbus::Variant;

    use super::*;

    fn object(
        path: &str,
        interface: &str,
        properties: Vec<(&str, Variant<'static>)>,
    ) -> (OwnedObjectPath, HashMap<String, HashMap<String, OwnedVariant>>) {
        let properties = properties
            .into_iter()
            .map(|(name, value)| (name.to_owned(), OwnedVariant::try_from(value).expect("a value")))
            .collect();
        (
            OwnedObjectPath::try_from(path).expect("a path"),
            HashMap::from([(interface.to_owned(), properties)]),
        )
    }

    fn device(
        path: &str,
        name: &str,
        paired: bool,
        connected: bool,
    ) -> (OwnedObjectPath, HashMap<String, HashMap<String, OwnedVariant>>) {
        object(
            path,
            DEVICE,
            vec![
                ("Address", Variant::from(format!("AA:{}", &path[path.len() - 2..]))),
                ("Name", Variant::from(name.to_owned())),
                ("Alias", Variant::from(name.to_owned())),
                ("Icon", Variant::from("audio-headset")),
                ("Paired", Variant::from(paired)),
                ("Connected", Variant::from(connected)),
            ],
        )
    }

    #[test]
    fn no_adapter_among_the_objects_is_said() {
        let objects: Objects = [device("/org/bluez/hci0/dev_01", "Buds", true, false)].into();
        assert_eq!(radio(&objects), Blue::NoAdapter);
        assert_eq!(radio(&Objects::new()), Blue::NoAdapter);
    }

    #[test]
    fn devices_come_connected_first_then_paired_then_by_name() {
        let objects: Objects = [
            object(
                "/org/bluez/hci0",
                ADAPTER,
                vec![("Powered", Variant::from(true)), ("Discovering", Variant::from(true))],
            ),
            device("/org/bluez/hci0/dev_01", "zeta", false, false),
            device("/org/bluez/hci0/dev_02", "Mouse", true, false),
            device("/org/bluez/hci0/dev_03", "Buds", true, true),
            device("/org/bluez/hci0/dev_04", "Alpha", false, false),
            // Another adapter's device is not this one's.
            device("/org/bluez/hci1/dev_05", "Other", true, true),
        ]
        .into();
        let Blue::Up(radio) = radio(&objects) else {
            panic!("no adapter");
        };
        assert_eq!(radio.path, "/org/bluez/hci0");
        assert!(radio.powered && radio.discovering);
        let names: Vec<&str> = radio.devices.iter().map(|device| device.name.as_str()).collect();
        assert_eq!(names, ["Buds", "Mouse", "Alpha", "zeta"]);
        assert_eq!(radio.devices[0].icon, "audio-headset");
        assert_eq!(radio.devices[0].address, "AA:03");
    }

    #[test]
    fn a_device_tells_its_battery_and_one_with_no_name_goes_by_its_address() {
        let (path, mut buds) = device("/org/bluez/hci0/dev_01", "Buds", true, true);
        buds.extend(object("/", BATTERY, vec![("Percentage", Variant::from(80u8))]).1);
        let objects: Objects = [
            object("/org/bluez/hci0", ADAPTER, vec![("Powered", Variant::from(false))]),
            (path, buds),
            object(
                "/org/bluez/hci0/dev_02",
                DEVICE,
                vec![("Address", Variant::from("AA:02")), ("RSSI", Variant::from(-60i16))],
            ),
        ]
        .into();
        let Blue::Up(radio) = radio(&objects) else {
            panic!("no adapter");
        };
        assert!(!radio.powered);
        assert_eq!(radio.devices[0].battery, Some(80));
        assert!(radio.devices[0].named);
        assert_eq!(radio.devices[1].name, "AA:02");
        assert!(!radio.devices[1].named);
        assert_eq!(radio.devices[1].rssi, Some(-60));
        assert_eq!(radio.devices[1].battery, None);
    }

    #[test]
    fn why_it_failed_is_said_in_plain_words() {
        assert_eq!(
            why("org.bluez.Error.AuthenticationCanceled", ""),
            "Pairing was called off"
        );
        assert_eq!(
            why("org.bluez.Error.Failed", "br-connection-page-timeout"),
            "Out of reach, or off"
        );
        assert_eq!(why("org.bluez.Error.Failed", "Something else"), "Something else");
        assert_eq!(why("org.bluez.Error.Odd", ""), "Odd");
    }
}
