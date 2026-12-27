//! Wi-Fi and VPNs through NetworkManager: the networks in reach, joining
//! one, with a password where it wants one, leaving it, forgetting it, and
//! the VPNs turned on and off. All of it on a thread of its own: what is
//! asked goes in on a channel, what it finds comes back whenever it changed,
//! and it reads only while something looks at it.

use std::{collections::HashMap, time::Duration};

use futures_util::{FutureExt, StreamExt};
use zbus::{
    Connection, MatchRule, MessageStream, OwnedObjectPath, OwnedVariant, Proxy, Variant,
    proxy::{Builder, CacheProperties},
};

const NM: &str = "org.freedesktop.NetworkManager";
const ROOT: &str = "/org/freedesktop/NetworkManager";
const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const WIRELESS: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const POINT: &str = "org.freedesktop.NetworkManager.AccessPoint";
const SETTINGS_PATH: &str = "/org/freedesktop/NetworkManager/Settings";
const SETTINGS: &str = "org.freedesktop.NetworkManager.Settings";
const SAVED: &str = "org.freedesktop.NetworkManager.Settings.Connection";
const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const AGENTS_PATH: &str = "/org/freedesktop/NetworkManager/AgentManager";
const AGENTS: &str = "org.freedesktop.NetworkManager.AgentManager";
const AGENT_PATH: &str = "/org/freedesktop/NetworkManager/SecretAgent";
/// What the shell calls itself as NetworkManager's secret agent.
const AGENT_ID: &str = "yokoso.wifi";
/// How long a password that its saved network would not take is kept for
/// NetworkManager to ask for.
const OFFER: Duration = Duration::from_secs(60);
const WIFI: &str = "802-11-wireless";
const WIFI_SECURITY: &str = "802-11-wireless-security";

/// What a network wants of whoever joins it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Security {
    Open,
    /// A password: WPA2, or WPA2 and WPA3 both.
    Personal,
    /// A password, WPA3 only.
    Sae,
    /// A company network: a name and a password, PEAP with MSCHAPv2.
    Enterprise,
    /// The old key nothing should use any more: shown, not joined.
    Wep,
}

impl Security {
    pub fn secured(self) -> bool {
        self != Security::Open
    }

    /// Whether it can be joined from here.
    pub fn supported(self) -> bool {
        matches!(
            self,
            Security::Open | Security::Personal | Security::Sae | Security::Enterprise
        )
    }

    pub fn name(self) -> &'static str {
        match self {
            Security::Open => "open",
            Security::Personal => "personal",
            Security::Sae => "sae",
            Security::Enterprise => "enterprise",
            Security::Wep => "wep",
        }
    }
}

/// What an access point's flags say it wants: its privacy flag, and how its
/// keys are managed under WPA and under RSN.
pub fn security(flags: u32, wpa: u32, rsn: u32) -> Security {
    const PRIVACY: u32 = 0x1;
    const PSK: u32 = 0x100;
    const ENTERPRISE: u32 = 0x200 | 0x2000;
    const SAE: u32 = 0x400;
    const OWE: u32 = 0x800 | 0x1000;
    let keys = wpa | rsn;
    if keys & ENTERPRISE != 0 {
        Security::Enterprise
    } else if keys & PSK != 0 {
        Security::Personal
    } else if keys & SAE != 0 {
        Security::Sae
    } else if flags & PRIVACY != 0 && keys & OWE == 0 {
        Security::Wep
    } else {
        Security::Open
    }
}

/// An access point as NetworkManager lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub path: String,
    pub ssid: String,
    /// Percent.
    pub strength: u8,
    pub security: Security,
}

/// A network: every access point of one name as one, its strongest speaking
/// for it.
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    pub ssid: String,
    pub strength: u8,
    pub security: Security,
    /// NetworkManager has a connection for it.
    pub saved: bool,
    /// The one the Wi-Fi is on.
    pub active: bool,
    /// Its strongest access point.
    pub path: String,
}

/// The networks of `seen`, one per name, the strongest access point of each;
/// the one the Wi-Fi is on first, then the saved, then by strength. The ones
/// that don't say their name are left out.
pub fn merge(seen: &[Seen], saved: &[&str], on: Option<&str>) -> Vec<Point> {
    let mut points: Vec<Point> = Vec::new();
    for point in seen.iter().filter(|point| !point.ssid.is_empty()) {
        match points.iter_mut().find(|known| known.ssid == point.ssid) {
            Some(known) if known.strength >= point.strength => {}
            Some(known) => {
                known.strength = point.strength;
                known.security = point.security;
                known.path = point.path.clone();
            }
            None => points.push(Point {
                ssid: point.ssid.clone(),
                strength: point.strength,
                security: point.security,
                saved: saved.contains(&point.ssid.as_str()),
                active: on == Some(point.ssid.as_str()),
                path: point.path.clone(),
            }),
        }
    }
    points.sort_by(|a, b| {
        (b.active, b.saved, b.strength)
            .cmp(&(a.active, a.saved, a.strength))
            .then_with(|| a.ssid.cmp(&b.ssid))
    });
    points
}

/// A VPN NetworkManager has a connection for.
#[derive(Clone, Debug, PartialEq)]
pub struct Vpn {
    pub name: String,
    pub up: bool,
    /// On its way up.
    pub connecting: bool,
}

/// Where a try at a network is.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Connecting,
    /// It wants a password: the first time, or as the one it had was wrong.
    /// `named` asks for the account name too, as a company network does.
    Password {
        wrong: bool,
        named: bool,
    },
    /// It failed, and why, in words to show.
    Failed(&'static str),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Trying {
    pub ssid: String,
    pub step: Step,
}

/// Why a try failed, from the reason NetworkManager's device gives.
pub fn reason(code: u32) -> &'static str {
    match code {
        // No secrets: none given, or the ones given turned down.
        7 => "Wrong password",
        // The supplicant gave up waiting.
        11 => "Timed out",
        // No address: none offered, or the asking failed.
        5 | 15 | 16 | 17 => "No address given",
        // The network was not found.
        53 => "Out of reach",
        _ => "Couldn't connect",
    }
}

/// A try after the Wi-Fi device came to `state` for the reason `why`, on
/// the network `on` where it is up: over once up on the one tried, failed
/// where the device says so, else as it was.
pub fn step(trying: Option<Trying>, state: u32, why: u32, on: Option<&str>) -> Option<Trying> {
    const ACTIVATED: u32 = 100;
    const FAILED: u32 = 120;
    let trying = trying?;
    match (&trying.step, state) {
        (_, ACTIVATED) if on == Some(trying.ssid.as_str()) => None,
        (Step::Connecting | Step::Password { .. }, FAILED) => Some(Trying {
            ssid: trying.ssid,
            step: Step::Failed(reason(why)),
        }),
        _ => Some(trying),
    }
}

/// The Wi-Fi as it shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wifi {
    /// NetworkManager answered.
    pub known: bool,
    /// There is a Wi-Fi device.
    pub device: bool,
    pub enabled: bool,
    /// Not turned off by a switch or a key.
    pub hardware: bool,
    pub points: Vec<Point>,
    pub vpns: Vec<Vpn>,
    pub trying: Option<Trying>,
    /// The network wants a sign-in page before it lets traffic through.
    pub portal: bool,
    /// Where that page is asked for. Empty until NetworkManager says.
    pub portal_uri: String,
}

/// What is asked of it. Never printed: a password is in it.
pub enum Ask {
    /// Something looks at the Wi-Fi, or nothing does any more.
    Watch(bool),
    Enable(bool),
    Scan,
    /// Join the network of this name. A password where one was typed, and
    /// the account name of a company network. `hidden` is one that does not
    /// broadcast its name: there is no access point to point at.
    Connect {
        ssid: String,
        password: Option<String>,
        identity: Option<String>,
        hidden: bool,
    },
    /// The try given up, a password asked for not given.
    Cancel,
    Disconnect,
    /// Every connection saved for the network of this name, deleted.
    Forget(String),
    /// The VPN of this name up or down.
    Vpn(String, bool),
}

type Dict = HashMap<String, OwnedVariant>;
type Settings = HashMap<String, Dict>;

async fn proxy<'a>(bus: &Connection, path: &'a str, interface: &'a str) -> zbus::Result<Proxy<'a>> {
    Builder::<Proxy>::new(bus)
        .destination(NM)
        .path(path)
        .interface(interface)
        .cache_properties(CacheProperties::No)
        .build()
        .await
}

/// Every property of `interface` at `path`, in one question.
async fn all(bus: &Connection, path: &str, interface: &str) -> zbus::Result<Dict> {
    proxy(bus, path, "org.freedesktop.DBus.Properties")
        .await?
        .call("GetAll", &(interface,))
        .await
}

fn get<T: TryFrom<OwnedVariant>>(dict: &Dict, key: &str) -> Option<T> {
    dict.get(key).and_then(|value| T::try_from(value.clone()).ok())
}

fn path(name: &str) -> OwnedObjectPath {
    OwnedObjectPath::try_from(name).unwrap_or_default()
}

/// The objects a method lists, or the property that holds the same.
async fn paths(proxy: &Proxy<'_>, method: &str, property: &str) -> Vec<OwnedObjectPath> {
    match proxy.call(method, &()).await {
        Ok(paths) => paths,
        Err(_) => proxy.get_property(property).await.unwrap_or_default(),
    }
}

/// The name a network's settings give it, if they are a Wi-Fi's.
fn ssid_of(settings: &Settings) -> Option<String> {
    let bytes: Vec<u8> = get(settings.get(WIFI)?, "ssid")?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The settings of a connection to make for the network `ssid`: its name
/// and, where it wants one, the password. A company network also takes the
/// account `identity`. `hidden` is a network that does not broadcast.
pub fn fresh<'a>(
    ssid: &'a str,
    security: Security,
    identity: Option<&'a str>,
    password: Option<&'a str>,
    hidden: bool,
) -> HashMap<&'static str, HashMap<&'static str, Variant<'a>>> {
    let mut wireless = HashMap::from([
        ("ssid", Variant::from(ssid.as_bytes().to_vec())),
        ("mode", Variant::from("infrastructure")),
    ]);
    if hidden {
        wireless.insert("hidden", Variant::from(true));
    }
    let mut settings = HashMap::from([
        (
            "connection",
            HashMap::from([("id", Variant::from(ssid)), ("type", Variant::from(WIFI))]),
        ),
        (WIFI, wireless),
    ]);
    match security {
        Security::Open | Security::Wep => {}
        Security::Personal | Security::Sae => {
            if let Some(password) = password {
                let keys = if security == Security::Sae { "sae" } else { "wpa-psk" };
                settings.insert(
                    WIFI_SECURITY,
                    HashMap::from([("key-mgmt", Variant::from(keys)), ("psk", Variant::from(password))]),
                );
            }
        }
        Security::Enterprise => {
            settings.insert(WIFI_SECURITY, HashMap::from([("key-mgmt", Variant::from("wpa-eap"))]));
            let mut eap = HashMap::from([
                ("eap", Variant::from(vec!["peap".to_owned()])),
                ("phase2-auth", Variant::from("mschapv2")),
            ]);
            if let Some(identity) = identity {
                eap.insert("identity", Variant::from(identity));
            }
            if let Some(password) = password {
                eap.insert("password", Variant::from(password));
            }
            settings.insert("802-1x", eap);
        }
    }
    settings
}

/// A connection NetworkManager keeps.
#[derive(Clone, Debug, PartialEq)]
struct Saved {
    path: String,
    name: String,
    uuid: String,
    kind: String,
    /// The network it is for, if it is a Wi-Fi's.
    ssid: Option<String>,
}

/// A connection that is up or on its way.
#[derive(Clone, Debug, PartialEq)]
struct Live {
    path: String,
    name: String,
    uuid: String,
    /// 1 on its way up, 2 up.
    state: u32,
}

/// The saved connections that are VPNs, each with whether it is up.
fn vpns(saved: &[Saved], live: &[Live]) -> Vec<Vpn> {
    let mut vpns: Vec<Vpn> = saved
        .iter()
        .filter(|saved| saved.kind == "vpn" || saved.kind == "wireguard")
        .map(|saved| {
            let state = live_of(saved, live).map(|live| live.state);
            Vpn {
                name: saved.name.clone(),
                up: state == Some(2),
                connecting: state == Some(1),
            }
        })
        .collect();
    vpns.sort_by(|a, b| a.name.cmp(&b.name));
    vpns
}

/// The live connection that is `saved` brought up: the one with its id, or
/// with its name where the ids are not told.
fn live_of<'a>(saved: &Saved, live: &'a [Live]) -> Option<&'a Live> {
    live.iter().find(|live| {
        if saved.uuid.is_empty() || live.uuid.is_empty() {
            live.name == saved.name
        } else {
            live.uuid == saved.uuid
        }
    })
}

/// What NetworkManager said when last asked.
#[derive(Default)]
struct Known {
    enabled: bool,
    hardware: bool,
    /// The Wi-Fi device, its state and the reason for it.
    device: Option<String>,
    state: u32,
    why: u32,
    seen: Vec<Seen>,
    /// The network the Wi-Fi is up on.
    on: Option<String>,
    saved: Vec<Saved>,
    live: Vec<Live>,
    portal: bool,
    portal_uri: String,
}

impl Known {
    fn points(&self) -> Vec<Point> {
        let saved: Vec<&str> = self.saved.iter().filter_map(|saved| saved.ssid.as_deref()).collect();
        merge(&self.seen, &saved, self.on.as_deref())
    }
}

async fn read_saved(bus: &Connection) -> zbus::Result<Vec<Saved>> {
    let settings = proxy(bus, SETTINGS_PATH, SETTINGS).await?;
    let mut list = Vec::new();
    for path in paths(&settings, "ListConnections", "Connections").await {
        let connection = proxy(bus, path.as_str(), SAVED).await?;
        // One deleted between the two questions is no longer one.
        let Ok(all) = connection.call::<_, _, Settings>("GetSettings", &()).await else {
            continue;
        };
        let about = all.get("connection");
        list.push(Saved {
            path: path.to_string(),
            name: about.and_then(|about| get(about, "id")).unwrap_or_default(),
            uuid: about.and_then(|about| get(about, "uuid")).unwrap_or_default(),
            kind: about.and_then(|about| get(about, "type")).unwrap_or_default(),
            ssid: ssid_of(&all),
        });
    }
    Ok(list)
}

async fn read(bus: &Connection, saved: Vec<Saved>) -> zbus::Result<Known> {
    const WIFI_DEVICE: u32 = 2;
    const ACTIVATED: u32 = 100;
    let root = proxy(bus, ROOT, NM).await?;
    // 2 is a captive portal. The check address is where a browser is sent;
    // an older NetworkManager has no such property.
    let connectivity: u32 = root.get_property("Connectivity").await.unwrap_or(0);
    let mut known = Known {
        enabled: root.get_property("WirelessEnabled").await?,
        hardware: root.get_property("WirelessHardwareEnabled").await.unwrap_or(true),
        saved,
        portal: connectivity == 2,
        portal_uri: root
            .get_property("ConnectivityCheckUri")
            .await
            .unwrap_or_else(|_| "http://nmcheck.gnome.org/".into()),
        ..Known::default()
    };
    for path in paths(&root, "GetDevices", "Devices").await {
        let device = proxy(bus, path.as_str(), DEVICE).await?;
        if device.get_property::<u32>("DeviceType").await.unwrap_or(0) != WIFI_DEVICE {
            continue;
        }
        known.state = device.get_property("State").await.unwrap_or(0);
        known.why = device
            .get_property::<(u32, u32)>("StateReason")
            .await
            .map(|(_, why)| why)
            .unwrap_or(0);
        known.device = Some(path.to_string());
        break;
    }
    if let Some(device) = &known.device {
        let wireless = proxy(bus, device, WIRELESS).await?;
        let on: OwnedObjectPath = wireless.get_property("ActiveAccessPoint").await.unwrap_or_default();
        for path in paths(&wireless, "GetAllAccessPoints", "AccessPoints").await {
            // One gone between the two questions is no longer in reach.
            let Ok(point) = all(bus, path.as_str(), POINT).await else {
                continue;
            };
            let name: Vec<u8> = get(&point, "Ssid").unwrap_or_default();
            let seen = Seen {
                path: path.to_string(),
                ssid: String::from_utf8_lossy(&name).into_owned(),
                strength: get(&point, "Strength").unwrap_or(0),
                security: security(
                    get(&point, "Flags").unwrap_or(0),
                    get(&point, "WpaFlags").unwrap_or(0),
                    get(&point, "RsnFlags").unwrap_or(0),
                ),
            };
            if path == on && known.state == ACTIVATED {
                known.on = Some(seen.ssid.clone());
            }
            known.seen.push(seen);
        }
    }
    let live: Vec<OwnedObjectPath> = root.get_property("ActiveConnections").await.unwrap_or_default();
    for path in live {
        let Ok(active) = all(bus, path.as_str(), ACTIVE).await else {
            continue;
        };
        known.live.push(Live {
            path: path.to_string(),
            name: get(&active, "Id").unwrap_or_default(),
            uuid: get(&active, "Uuid").unwrap_or_default(),
            state: get(&active, "State").unwrap_or(0),
        });
    }
    Ok(known)
}

/// NetworkManager asking for a network's password, and the way to answer:
/// the password, or none for no.
struct Wanted {
    ssid: String,
    /// The connection it asks about.
    path: String,
    /// The password it had was turned down.
    again: bool,
    /// It may wait for someone to type.
    interactive: bool,
    /// A company network: the account name as well as the password.
    eap: bool,
    /// The password, and the account name where `eap`.
    reply: async_channel::Sender<Option<(String, Option<String>)>>,
}

enum FromAgent {
    Wanted(Wanted),
    /// The question about this connection taken back.
    Cancelled(String),
}

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.freedesktop.NetworkManager.SecretAgent")]
enum AgentError {
    #[zbus(error)]
    ZBus(zbus::Error),
    NoSecrets(String),
    UserCanceled(String),
}

/// The shell as NetworkManager's secret agent: asked for a Wi-Fi password
/// it has none of, it asks whoever is at the page, and waits.
struct Agent {
    wanted: async_channel::Sender<FromAgent>,
}

#[zbus::interface(name = "org.freedesktop.NetworkManager.SecretAgent")]
impl Agent {
    #[allow(clippy::too_many_arguments)] // The agent's own method, as it is called.
    async fn get_secrets(
        &self,
        connection: Settings,
        connection_path: OwnedObjectPath,
        setting_name: String,
        _hints: Vec<String>,
        flags: u32,
        #[zbus(header)] header: zbus::message::Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> Result<Settings, AgentError> {
        // Only NetworkManager itself asks: the bus says who sent it, and a
        // password is never handed to another.
        let owner = zbus::fdo::DBusProxy::new(bus)
            .await?
            .get_name_owner(zbus::names::BusName::try_from(NM)?)
            .await
            .map_err(|error| zbus::Error::FDO(Box::new(error)))?;
        if header.sender().map(|sender| sender.as_str()) != Some(owner.as_str()) {
            tracing::warn!("a password was asked for by someone else");
            return Err(AgentError::NoSecrets("only NetworkManager is answered".into()));
        }
        const INTERACTIVE: u32 = 0x1;
        const NEW: u32 = 0x2;
        let keys: String = connection
            .get(WIFI_SECURITY)
            .and_then(|security| get(security, "key-mgmt"))
            .unwrap_or_default();
        let eap = setting_name == "802-1x" || keys == "wpa-eap";
        let psk = setting_name == WIFI_SECURITY && (keys == "wpa-psk" || keys == "sae");
        let ssid = ssid_of(&connection).filter(|_| eap || psk);
        let Some(ssid) = ssid else {
            return Err(AgentError::NoSecrets("only a Wi-Fi password is asked for here".into()));
        };
        let (reply, answer) = async_channel::bounded(1);
        let wanted = Wanted {
            ssid,
            path: connection_path.to_string(),
            again: flags & NEW != 0,
            interactive: flags & INTERACTIVE != 0,
            eap,
            reply,
        };
        if self.wanted.send(FromAgent::Wanted(wanted)).await.is_err() {
            return Err(AgentError::NoSecrets("nobody to ask".into()));
        }
        match answer.recv().await {
            Ok(Some((password, identity))) => {
                if eap {
                    let mut section =
                        HashMap::from([("password".to_owned(), Variant::from(password.as_str()).try_to_owned()?)]);
                    if let Some(identity) = identity {
                        section.insert("identity".to_owned(), Variant::from(identity).try_to_owned()?);
                    }
                    Ok(HashMap::from([("802-1x".to_owned(), section)]))
                } else {
                    let psk = Variant::from(password.as_str()).try_to_owned()?;
                    Ok(HashMap::from([(
                        WIFI_SECURITY.to_owned(),
                        HashMap::from([("psk".to_owned(), psk)]),
                    )]))
                }
            }
            Ok(None) => Err(AgentError::UserCanceled("no password given".into())),
            Err(_) => Err(AgentError::NoSecrets("the question was taken back".into())),
        }
    }

    async fn cancel_get_secrets(&self, connection_path: OwnedObjectPath, _setting_name: String) {
        let _ = self
            .wanted
            .send(FromAgent::Cancelled(connection_path.to_string()))
            .await;
    }

    /// Nothing is kept here: NetworkManager keeps what it is given.
    async fn save_secrets(&self, _connection: Settings, _connection_path: OwnedObjectPath) {}

    async fn delete_secrets(&self, _connection: Settings, _connection_path: OwnedObjectPath) {}
}

enum Wake {
    Signal(Option<zbus::Message>),
    /// NetworkManager came, or went.
    Owner,
    Ask(Ask),
    Agent(FromAgent),
}

/// The thread's side of it all.
struct Service {
    bus: Connection,
    known: Known,
    /// The saved connections as last read, until one of them changes.
    saved: Option<Vec<Saved>>,
    trying: Option<Trying>,
    /// A password typed for a saved network that could not be saved into
    /// it, and the account name of a company network: given when
    /// NetworkManager asks, and kept no longer than that.
    offered: Option<(String, String, Option<String>, std::time::Instant)>,
    /// NetworkManager waiting for a password.
    pending: Option<Wanted>,
}

impl Service {
    async fn refresh(&mut self) -> zbus::Result<()> {
        let saved = match self.saved.clone() {
            Some(saved) => saved,
            None => read_saved(&self.bus).await?,
        };
        self.saved = Some(saved.clone());
        self.known = read(&self.bus, saved).await?;
        self.trying = step(
            self.trying.take(),
            self.known.state,
            self.known.why,
            self.known.on.as_deref(),
        );
        Ok(())
    }

    fn shown(&self) -> Wifi {
        Wifi {
            known: true,
            device: self.known.device.is_some(),
            enabled: self.known.enabled,
            hardware: self.known.hardware,
            points: self.known.points(),
            vpns: vpns(&self.known.saved, &self.known.live),
            trying: self.trying.clone(),
            portal: self.known.portal,
            portal_uri: self.known.portal_uri.clone(),
        }
    }

    /// A signal from NetworkManager: what it makes stale, and where a try
    /// at a network went, as the device's states pass faster than they are
    /// read.
    fn heard(&mut self, message: &zbus::Message) {
        let header = message.header();
        let from = header.path().map(|path| path.as_str().to_owned()).unwrap_or_default();
        if from.starts_with(SETTINGS_PATH) || from == ROOT {
            self.saved = None;
        }
        let state_changed = header.member().is_some_and(|member| member.as_str() == "StateChanged")
            && header.interface().is_some_and(|interface| interface.as_str() == DEVICE);
        if state_changed
            && self.known.device.as_deref() == Some(from.as_str())
            && let Ok((state, _before, why)) = message.body().deserialize::<(u32, u32, u32)>()
        {
            self.trying = step(self.trying.take(), state, why, None);
        }
    }

    /// The question waiting, answered with no.
    fn refuse(&mut self) {
        if let Some(pending) = self.pending.take() {
            let _ = pending.reply.try_send(None);
        }
    }

    fn agent(&mut self, from: FromAgent) {
        match from {
            FromAgent::Wanted(wanted) => {
                let kept = self
                    .offered
                    .take_if(|(ssid, _, _, at)| *ssid == wanted.ssid && at.elapsed() < OFFER);
                if let Some((_, password, identity, _)) = kept {
                    let _ = wanted.reply.try_send(Some((password, identity)));
                    return;
                }
                if !wanted.interactive {
                    let _ = wanted.reply.try_send(None);
                    return;
                }
                self.refuse();
                self.trying = Some(Trying {
                    ssid: wanted.ssid.clone(),
                    step: Step::Password {
                        wrong: wanted.again,
                        named: wanted.eap,
                    },
                });
                self.pending = Some(wanted);
            }
            FromAgent::Cancelled(path) => {
                // Dropped, its waiting ends.
                self.pending.take_if(|pending| pending.path == path);
            }
        }
    }

    fn fail(&mut self, ssid: String, why: &'static str) {
        self.trying = Some(Trying {
            ssid,
            step: Step::Failed(why),
        });
    }

    /// The password of a saved connection set anew, and the account name
    /// where `identity` is one. Whether it took.
    async fn rekey(&self, saved: &str, password: &str, identity: Option<&str>) -> bool {
        let Ok(connection) = proxy(&self.bus, saved, SAVED).await else {
            return false;
        };
        let Ok(mut all) = connection.call::<_, _, Settings>("GetSettings", &()).await else {
            return false;
        };
        if identity.is_some() {
            let Ok(password) = Variant::from(password).try_to_owned() else {
                return false;
            };
            let eap = all.entry("802-1x".to_owned()).or_default();
            eap.insert("password".to_owned(), password);
            if let Some(identity) = identity.and_then(|identity| Variant::from(identity).try_to_owned().ok()) {
                eap.insert("identity".to_owned(), identity);
            }
            if let Ok(eap_method) = Variant::from(vec!["peap".to_owned()]).try_to_owned() {
                eap.entry("eap".to_owned()).or_insert(eap_method);
            }
            if let Ok(phase) = Variant::from("mschapv2").try_to_owned() {
                eap.entry("phase2-auth".to_owned()).or_insert(phase);
            }
            if let Ok(keys) = Variant::from("wpa-eap").try_to_owned() {
                let security = all.entry(WIFI_SECURITY.to_owned()).or_default();
                security.insert("key-mgmt".to_owned(), keys);
                security.remove("psk");
            }
        } else {
            let (Ok(psk), Ok(keys)) = (
                Variant::from(password).try_to_owned(),
                Variant::from("wpa-psk").try_to_owned(),
            ) else {
                return false;
            };
            let security = all.entry(WIFI_SECURITY.to_owned()).or_default();
            security.insert("psk".to_owned(), psk);
            security.entry("key-mgmt".to_owned()).or_insert(keys);
        }
        connection.call_method("Update", &(all,)).await.is_ok()
    }

    async fn connect(&mut self, ssid: String, password: Option<String>, identity: Option<String>, hidden: bool) {
        // A password for the one NetworkManager is asking about.
        if let Some(pending) = self.pending.take() {
            if pending.ssid == ssid
                && let Some(password) = &password
            {
                let _ = pending.reply.try_send(Some((password.clone(), identity.clone())));
                self.trying = Some(Trying {
                    ssid,
                    step: Step::Connecting,
                });
                return;
            }
            let _ = pending.reply.try_send(None);
        }
        let Some(device) = self.known.device.clone() else {
            return self.fail(ssid, "No Wi-Fi device");
        };
        let point = self.known.points().into_iter().find(|point| point.ssid == ssid);
        let saved = (!hidden).then(|| {
            self.known
                .saved
                .iter()
                .find(|saved| saved.ssid.as_deref() == Some(ssid.as_str()))
                .map(|saved| saved.path.clone())
        });
        let saved = saved.flatten();
        let target = path(if hidden {
            "/"
        } else {
            point.as_ref().map_or("/", |point| point.path.as_str())
        });
        let Ok(root) = proxy(&self.bus, ROOT, NM).await else {
            return self.fail(ssid, "Couldn't connect");
        };
        let asked = if let Some(saved) = saved {
            if let Some(password) = &password
                && !self.rekey(&saved, password, identity.as_deref()).await
            {
                self.offered = Some((
                    ssid.clone(),
                    password.clone(),
                    identity.clone(),
                    std::time::Instant::now(),
                ));
            }
            root.call_method("ActivateConnection", &(path(&saved), path(&device), target))
                .await
        } else if hidden {
            if ssid.is_empty() {
                return self.fail(ssid, "Out of reach");
            }
            let security = if identity.as_ref().is_some_and(|name| !name.is_empty()) {
                Security::Enterprise
            } else if password.is_some() {
                Security::Personal
            } else {
                Security::Open
            };
            if security == Security::Enterprise && password.is_none() {
                self.trying = Some(Trying {
                    ssid,
                    step: Step::Password {
                        wrong: false,
                        named: true,
                    },
                });
                return;
            }
            let settings = fresh(&ssid, security, identity.as_deref(), password.as_deref(), true);
            root.call_method("AddAndActivateConnection", &(settings, path(&device), target))
                .await
        } else {
            let Some(point) = point else {
                return self.fail(ssid, "Out of reach");
            };
            if !point.security.supported() {
                return self.fail(ssid, "Not supported yet");
            }
            let named = point.security == Security::Enterprise;
            let ready = if named {
                password.is_some() && identity.as_ref().is_some_and(|name| !name.is_empty())
            } else {
                !point.security.secured() || password.is_some()
            };
            if !ready {
                self.trying = Some(Trying {
                    ssid,
                    step: Step::Password { wrong: false, named },
                });
                return;
            }
            let settings = fresh(&ssid, point.security, identity.as_deref(), password.as_deref(), false);
            root.call_method("AddAndActivateConnection", &(settings, path(&device), target))
                .await
        };
        self.saved = None;
        match asked {
            Ok(_) => {
                self.trying = Some(Trying {
                    ssid,
                    step: Step::Connecting,
                });
            }
            Err(error) => {
                tracing::warn!(%error, "NetworkManager would not start on a network");
                self.fail(ssid, "Couldn't connect");
            }
        }
    }

    async fn act(&mut self, ask: Ask) {
        // What is asked goes by what NetworkManager says now.
        if let Err(error) = self.refresh().await {
            tracing::warn!(%error, "no word from NetworkManager on the Wi-Fi");
            return;
        }
        let done = match ask {
            Ask::Watch(_) => Ok(()),
            Ask::Enable(on) => match proxy(&self.bus, ROOT, NM).await {
                Ok(root) => root
                    .set_property("WirelessEnabled", on)
                    .await
                    .map_err(zbus::Error::from),
                Err(error) => Err(error),
            },
            Ask::Scan => {
                // Turned down where one has just been made, or the Wi-Fi
                // is off: nothing to say of it.
                if let Some(device) = &self.known.device {
                    let none = HashMap::<&str, Variant<'_>>::new();
                    let _ = self.call(device, WIRELESS, "RequestScan", &(none,)).await;
                }
                Ok(())
            }
            Ask::Connect {
                ssid,
                password,
                identity,
                hidden,
            } => {
                self.connect(ssid, password, identity, hidden).await;
                Ok(())
            }
            Ask::Cancel => {
                self.refuse();
                self.trying = None;
                Ok(())
            }
            Ask::Disconnect => {
                self.refuse();
                self.trying = None;
                match &self.known.device {
                    Some(device) => self.call(device, DEVICE, "Disconnect", &()).await,
                    None => Ok(()),
                }
            }
            Ask::Forget(ssid) => {
                let mut done = Ok(());
                for saved in &self.known.saved {
                    if saved.ssid.as_deref() == Some(ssid.as_str()) {
                        done = self.call(&saved.path, SAVED, "Delete", &()).await.and(done);
                    }
                }
                if self.trying.as_ref().is_some_and(|trying| trying.ssid == ssid) {
                    self.refuse();
                    self.trying = None;
                }
                self.saved = None;
                done
            }
            Ask::Vpn(name, on) => {
                let saved = self
                    .known
                    .saved
                    .iter()
                    .find(|saved| (saved.kind == "vpn" || saved.kind == "wireguard") && saved.name == name);
                match (saved, on) {
                    (Some(saved), true) => {
                        self.call(
                            ROOT,
                            NM,
                            "ActivateConnection",
                            &(path(&saved.path), path("/"), path("/")),
                        )
                        .await
                    }
                    (Some(saved), false) => match live_of(saved, &self.known.live) {
                        Some(live) => self.call(ROOT, NM, "DeactivateConnection", &(path(&live.path),)).await,
                        None => Ok(()),
                    },
                    (None, _) => Ok(()),
                }
            }
        };
        if let Err(error) = done {
            tracing::warn!(%error, "NetworkManager would not do what was asked of the Wi-Fi");
        }
    }

    async fn call<B>(&self, at: &str, interface: &str, method: &str, body: &B) -> zbus::Result<()>
    where
        B: serde::Serialize + zbus::DynamicType,
    {
        proxy(&self.bus, at, interface)
            .await?
            .call_method(method, body)
            .await
            .map(drop)
    }
}

async fn run(
    send: &impl Fn(Wifi) -> bool,
    asks: async_channel::Receiver<Ask>,
    watching: &mut bool,
    last: &mut Option<Wifi>,
) -> zbus::Result<()> {
    // Signals on a connection of their own, as the status has them: a burst
    // of them must not fill the queue the answers come through.
    let listening = Connection::system().await?;
    let bus = Connection::system().await?;
    let (wanted, from_agent) = async_channel::unbounded();
    bus.object_server().at(AGENT_PATH, Agent { wanted }).await?;
    let agents = proxy(&bus, AGENTS_PATH, AGENTS).await?;
    if let Err(error) = agents.call_method("Register", &(AGENT_ID,)).await {
        tracing::warn!(%error, "not NetworkManager's secret agent: a password it lacks will not be asked for");
    }
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(NM)
        .build()?;
    let signals = MessageStream::for_match_rule(rule, &listening, None).await?;
    // NetworkManager come anew knows no agent: it is told again.
    let owners = zbus::fdo::DBusProxy::new(&listening)
        .await?
        .receive_name_owner_changed_with_args(&[(0, NM)])
        .await?;
    let mut wakes = futures_util::stream::select_all([
        signals.map(|message| Wake::Signal(message.ok())).boxed(),
        owners.map(|_| Wake::Owner).boxed(),
        asks.map(Wake::Ask).boxed(),
        from_agent.map(Wake::Agent).boxed(),
    ]);
    let mut service = Service {
        bus,
        known: Known::default(),
        saved: None,
        trying: None,
        offered: None,
        pending: None,
    };
    let mut stale = true;
    loop {
        if *watching && stale {
            service.refresh().await?;
            let now = service.shown();
            if last.as_ref() != Some(&now) {
                if !send(now.clone()) {
                    return Ok(());
                }
                *last = Some(now);
            }
        }
        stale = false;
        let mut next = wakes.next().await;
        if next.is_none() {
            return Ok(());
        }
        // A burst is read once.
        while let Some(wake) = next {
            match wake {
                Wake::Signal(Some(message)) => service.heard(&message),
                Wake::Signal(None) => {}
                Wake::Owner => {
                    // Gone, this fails, and says nothing new.
                    let _ = agents.call_method("Register", &(AGENT_ID,)).await;
                    service.saved = None;
                    // A password was kept for the NetworkManager that went.
                    service.offered = None;
                }
                Wake::Ask(Ask::Watch(on)) => *watching = on,
                Wake::Ask(ask) => service.act(ask).await,
                Wake::Agent(from) => service.agent(from),
            }
            stale = true;
            next = wakes.next().now_or_never().flatten();
        }
    }
}

/// The Wi-Fi on a thread of its own: `send` hears it as it changes while
/// it is watched; what is sent on the returned channel is asked of it.
pub fn listen(send: impl Fn(Wifi) -> bool + Send + 'static) -> async_channel::Sender<Ask> {
    let (asks, heard) = async_channel::unbounded();
    let spawned = std::thread::Builder::new().name("wifi".into()).spawn(move || {
        let mut watching = false;
        let mut said = false;
        // What was last sent: the same is not sent twice.
        let mut last = None;
        loop {
            match zbus::block_on(run(&send, heard.clone(), &mut watching, &mut last)) {
                Ok(()) => return,
                Err(error) => {
                    if !said {
                        tracing::warn!(%error, "no Wi-Fi from NetworkManager");
                        said = true;
                    }
                    if last != Some(Wifi::default()) {
                        if !send(Wifi::default()) {
                            return;
                        }
                        last = Some(Wifi::default());
                    }
                }
            }
            std::thread::sleep(Duration::from_secs(5));
        }
    });
    if let Err(error) = spawned {
        tracing::warn!(%error, "no thread for the Wi-Fi");
    }
    asks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(path: &str, ssid: &str, strength: u8, security: Security) -> Seen {
        Seen {
            path: path.into(),
            ssid: ssid.into(),
            strength,
            security,
        }
    }

    #[test]
    fn an_access_points_flags_say_what_it_wants() {
        assert_eq!(security(0, 0, 0), Security::Open);
        assert_eq!(security(1, 0, 0x100), Security::Personal);
        assert_eq!(security(1, 0x100, 0), Security::Personal);
        // WPA2 and WPA3 both: a password either way.
        assert_eq!(security(1, 0, 0x100 | 0x400), Security::Personal);
        assert_eq!(security(1, 0, 0x400), Security::Sae);
        assert_eq!(security(1, 0, 0x200), Security::Enterprise);
        assert_eq!(security(1, 0, 0x2000), Security::Enterprise);
        // Privacy with no word on the keys is the old WEP; with OWE it is open to all.
        assert_eq!(security(1, 0, 0), Security::Wep);
        assert_eq!(security(1, 0, 0x800), Security::Open);
        assert!(Security::Sae.supported() && Security::Sae.secured());
        assert!(Security::Enterprise.supported() && Security::Enterprise.secured());
        assert!(!Security::Wep.supported());
        assert!(!Security::Open.secured());
    }

    #[test]
    fn access_points_of_one_name_are_one_network_its_strongest() {
        let all = [
            seen("/1", "Home", 40, Security::Personal),
            seen("/2", "Home", 80, Security::Personal),
            seen("/3", "Cafe", 90, Security::Open),
            seen("/4", "", 99, Security::Open),
            seen("/5", "Office", 30, Security::Enterprise),
            seen("/6", "Home", 60, Security::Personal),
        ];
        let points = merge(&all, &["Office"], Some("Home"));
        let names: Vec<&str> = points.iter().map(|point| point.ssid.as_str()).collect();
        // The one it is on, then the saved, then by strength; the nameless left out.
        assert_eq!(names, ["Home", "Office", "Cafe"]);
        assert_eq!((points[0].strength, points[0].path.as_str()), (80, "/2"));
        assert!(points[0].active && !points[0].saved);
        assert!(points[1].saved && !points[1].active);
        assert_eq!(points[2].security, Security::Open);
    }

    #[test]
    fn a_try_ends_up_on_the_network_or_failed_with_a_reason() {
        let trying = |step| {
            Some(Trying {
                ssid: "Home".into(),
                step,
            })
        };
        // On its way: nothing yet.
        assert_eq!(step(trying(Step::Connecting), 50, 0, None), trying(Step::Connecting));
        // Up on it: over.
        assert_eq!(step(trying(Step::Connecting), 100, 0, Some("Home")), None);
        // Up on another: still trying.
        assert_eq!(
            step(trying(Step::Connecting), 100, 0, Some("Cafe")),
            trying(Step::Connecting)
        );
        assert_eq!(
            step(trying(Step::Connecting), 120, 7, None),
            trying(Step::Failed("Wrong password"))
        );
        assert_eq!(
            step(
                trying(Step::Password {
                    wrong: true,
                    named: false
                }),
                120,
                11,
                None
            ),
            trying(Step::Failed("Timed out"))
        );
        assert_eq!(
            step(trying(Step::Connecting), 120, 53, None),
            trying(Step::Failed("Out of reach"))
        );
        assert_eq!(
            step(trying(Step::Connecting), 120, 1, None),
            trying(Step::Failed("Couldn't connect"))
        );
        // A failure stays said until something else is asked.
        assert_eq!(
            step(trying(Step::Failed("Timed out")), 30, 0, None),
            trying(Step::Failed("Timed out"))
        );
        assert_eq!(step(None, 120, 7, None), None);
    }

    #[test]
    fn a_new_networks_settings_carry_its_name_and_its_password_where_it_wants_one() {
        let open = fresh("Cafe", Security::Open, None, None, false);
        assert!(open.contains_key("connection") && open.contains_key(WIFI));
        assert!(!open.contains_key(WIFI_SECURITY));
        assert_eq!(open[WIFI]["ssid"], Variant::from(b"Cafe".to_vec()));
        let secured = fresh("Home", Security::Personal, None, Some("secret12"), false);
        assert_eq!(secured[WIFI_SECURITY]["key-mgmt"], Variant::from("wpa-psk"));
        assert_eq!(secured[WIFI_SECURITY]["psk"], Variant::from("secret12"));
        let newest = fresh("Home", Security::Sae, None, Some("secret12"), false);
        assert_eq!(newest[WIFI_SECURITY]["key-mgmt"], Variant::from("sae"));
        let office = fresh("Office", Security::Enterprise, Some("ada"), Some("secret"), false);
        assert_eq!(office[WIFI_SECURITY]["key-mgmt"], Variant::from("wpa-eap"));
        assert_eq!(office["802-1x"]["identity"], Variant::from("ada"));
        assert_eq!(office["802-1x"]["password"], Variant::from("secret"));
        assert_eq!(office["802-1x"]["phase2-auth"], Variant::from("mschapv2"));
        let quiet = fresh("Quiet", Security::Personal, None, Some("secret12"), true);
        assert_eq!(quiet[WIFI]["hidden"], Variant::from(true));
    }

    #[test]
    fn the_vpns_are_the_saved_ones_each_up_or_not() {
        let saved = |name: &str, kind: &str, uuid: &str| Saved {
            path: format!("/{name}"),
            name: name.into(),
            uuid: uuid.into(),
            kind: kind.into(),
            ssid: None,
        };
        let live = |name: &str, uuid: &str, state| Live {
            path: format!("/live/{name}"),
            name: name.into(),
            uuid: uuid.into(),
            state,
        };
        let all = [
            saved("work", "vpn", "a"),
            saved("Home", WIFI, "b"),
            saved("tunnel", "wireguard", "c"),
            saved("away", "vpn", ""),
        ];
        let up = [live("renamed", "c", 2), live("away", "", 1)];
        let vpns = vpns(&all, &up);
        let said: Vec<(&str, bool, bool)> = vpns.iter().map(|v| (v.name.as_str(), v.up, v.connecting)).collect();
        assert_eq!(
            said,
            [("away", false, true), ("tunnel", true, false), ("work", false, false)]
        );
    }
}
