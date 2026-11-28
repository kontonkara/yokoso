//! What NetworkManager calls things: where its objects are, the interfaces
//! they have, and the numbers it gives states, reasons and flags.

pub const NM: &str = "org.freedesktop.NetworkManager";
pub const ROOT: &str = "/org/freedesktop/NetworkManager";
/// Where an agent answers, on its own connection.
pub const AGENT_PATH: &str = "/org/freedesktop/NetworkManager/SecretAgent";
pub const AGENT: &str = "org.freedesktop.NetworkManager.SecretAgent";

/// One object the manager has on the bus.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Object {
    Manager,
    Settings,
    Agents,
    /// The one Wi-Fi device.
    Device,
    Point(u32),
    Saved(u32),
    Active(u32),
    Ip4(u32),
}

impl Object {
    pub fn path(self) -> String {
        match self {
            Object::Manager => ROOT.to_owned(),
            Object::Settings => format!("{ROOT}/Settings"),
            Object::Agents => format!("{ROOT}/AgentManager"),
            Object::Device => format!("{ROOT}/Devices/1"),
            Object::Point(n) => format!("{ROOT}/AccessPoint/{n}"),
            Object::Saved(n) => format!("{ROOT}/Settings/{n}"),
            Object::Active(n) => format!("{ROOT}/ActiveConnection/{n}"),
            Object::Ip4(n) => format!("{ROOT}/IP4Config/{n}"),
        }
    }

    /// The object a path names, whether or not it is there.
    pub fn at(path: &str) -> Option<Object> {
        let rest = path.strip_prefix(ROOT)?;
        let numbered = |prefix: &str| rest.strip_prefix(prefix)?.parse().ok();
        match rest {
            "" => Some(Object::Manager),
            "/Settings" => Some(Object::Settings),
            "/AgentManager" => Some(Object::Agents),
            "/Devices/1" => Some(Object::Device),
            _ => None
                .or_else(|| numbered("/AccessPoint/").map(Object::Point))
                .or_else(|| numbered("/Settings/").map(Object::Saved))
                .or_else(|| numbered("/ActiveConnection/").map(Object::Active))
                .or_else(|| numbered("/IP4Config/").map(Object::Ip4)),
        }
    }
}

/// The path of what may not be there: "/" for nothing, as the manager says.
pub fn path_of(object: Option<Object>) -> String {
    object.map_or_else(|| "/".to_owned(), Object::path)
}

/// An interface an object has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Face {
    Manager,
    Settings,
    Agents,
    Device,
    Wireless,
    Point,
    Saved,
    Active,
    Vpn,
    Ip4,
}

impl Face {
    pub fn name(self) -> &'static str {
        match self {
            Face::Manager => "org.freedesktop.NetworkManager",
            Face::Settings => "org.freedesktop.NetworkManager.Settings",
            Face::Agents => "org.freedesktop.NetworkManager.AgentManager",
            Face::Device => "org.freedesktop.NetworkManager.Device",
            Face::Wireless => "org.freedesktop.NetworkManager.Device.Wireless",
            Face::Point => "org.freedesktop.NetworkManager.AccessPoint",
            Face::Saved => "org.freedesktop.NetworkManager.Settings.Connection",
            Face::Active => "org.freedesktop.NetworkManager.Connection.Active",
            Face::Vpn => "org.freedesktop.NetworkManager.VPN.Connection",
            Face::Ip4 => "org.freedesktop.NetworkManager.IP4Config",
        }
    }
}

/// A device's states.
pub mod device {
    pub const UNAVAILABLE: u32 = 20;
    pub const DISCONNECTED: u32 = 30;
    pub const PREPARE: u32 = 40;
    pub const CONFIG: u32 = 50;
    pub const NEED_AUTH: u32 = 60;
    pub const IP_CONFIG: u32 = 70;
    pub const IP_CHECK: u32 = 80;
    pub const SECONDARIES: u32 = 90;
    pub const ACTIVATED: u32 = 100;
    pub const DEACTIVATING: u32 = 110;
    pub const FAILED: u32 = 120;
}

/// Why a device changed its state.
pub mod reason {
    pub const NONE: u32 = 0;
    pub const NO_SECRETS: u32 = 7;
    pub const SUPPLICANT_DISCONNECT: u32 = 8;
    pub const CONNECTION_REMOVED: u32 = 38;
    pub const USER_REQUESTED: u32 = 39;
    pub const SUPPLICANT_AVAILABLE: u32 = 42;
    pub const SSID_NOT_FOUND: u32 = 53;
    pub const NEW_ACTIVATION: u32 = 60;
}

/// An active connection's states.
pub mod active {
    pub const ACTIVATING: u32 = 1;
    pub const ACTIVATED: u32 = 2;
    pub const DEACTIVATING: u32 = 3;
    pub const DEACTIVATED: u32 = 4;
}

/// Why an active connection changed its state; a VPN's reasons are the same
/// numbers.
pub mod active_reason {
    pub const UNKNOWN: u32 = 0;
    pub const NONE: u32 = 1;
    pub const USER_DISCONNECTED: u32 = 2;
    pub const DEVICE_DISCONNECTED: u32 = 3;
    pub const NO_SECRETS: u32 = 9;
    pub const LOGIN_FAILED: u32 = 10;
    pub const CONNECTION_REMOVED: u32 = 11;
}

/// A VPN's states.
pub mod vpn {
    pub const PREPARE: u32 = 1;
    pub const CONNECT: u32 = 3;
    pub const IP_CONFIG_GET: u32 = 4;
    pub const ACTIVATED: u32 = 5;
    pub const FAILED: u32 = 6;
    pub const DISCONNECTED: u32 = 7;
}

/// The manager's own state, and how far the network reaches.
pub mod global {
    pub const DISCONNECTED: u32 = 20;
    pub const CONNECTING: u32 = 40;
    pub const CONNECTED_SITE: u32 = 60;
    pub const CONNECTED_GLOBAL: u32 = 70;

    pub const CONNECTIVITY_NONE: u32 = 1;
    pub const CONNECTIVITY_FULL: u32 = 4;
}

/// What an access point announces about itself.
pub mod ap {
    pub const PRIVACY: u32 = 0x1;

    pub const PAIR_TKIP: u32 = 0x4;
    pub const PAIR_CCMP: u32 = 0x8;
    pub const GROUP_TKIP: u32 = 0x40;
    pub const GROUP_CCMP: u32 = 0x80;
    pub const KEY_MGMT_PSK: u32 = 0x100;
    pub const KEY_MGMT_802_1X: u32 = 0x200;
    pub const KEY_MGMT_SAE: u32 = 0x400;
    pub const KEY_MGMT_OWE: u32 = 0x800;
}

/// What the manager says with a question to an agent.
pub mod ask {
    pub const ALLOW_INTERACTION: u32 = 0x1;
    pub const REQUEST_NEW: u32 = 0x2;
    pub const USER_REQUESTED: u32 = 0x4;
}

/// How a secret is kept, by the flags beside it in the settings.
pub mod secret {
    pub const AGENT_OWNED: u32 = 0x1;
    pub const NOT_SAVED: u32 = 0x2;
    pub const NOT_REQUIRED: u32 = 0x4;
}

/// A call refused, as the manager refuses it: the error's name, and words.
#[derive(Clone, Debug, PartialEq)]
pub struct Fault {
    pub name: String,
    pub text: String,
}

impl Fault {
    /// An error of the manager's: `kind` goes after its name.
    pub fn new(kind: &str, text: impl Into<String>) -> Fault {
        Fault {
            name: format!("{NM}.{kind}"),
            text: text.into(),
        }
    }
}

/// Refused on the bus under its own name, as the manager refuses.
impl zbus::DBusError for Fault {
    fn create_reply(&self, call: &zbus::message::Header<'_>) -> zbus::Result<zbus::Message> {
        zbus::Message::error(call, self.name.as_str()).build(&(self.text.as_str(),))
    }

    fn name(&self) -> zbus::names::ErrorName<'_> {
        zbus::names::ErrorName::try_from(self.name.as_str()).expect("an error name")
    }

    fn description(&self) -> Option<&str> {
        Some(&self.text)
    }
}

impl From<zbus::Error> for Fault {
    fn from(error: zbus::Error) -> Fault {
        Fault {
            name: "org.freedesktop.zbus.Error".to_owned(),
            text: error.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_name_objects_both_ways() {
        for object in [
            Object::Manager,
            Object::Settings,
            Object::Agents,
            Object::Device,
            Object::Point(3),
            Object::Saved(12),
            Object::Active(7),
            Object::Ip4(1),
        ] {
            assert_eq!(Object::at(&object.path()), Some(object));
        }
        assert_eq!(Object::at("/"), None);
        assert_eq!(Object::at("/org/freedesktop/NetworkManager/Settings/x"), None);
        assert_eq!(Object::at("/org/freedesktop/NetworkManager/Devices/2"), None);
        assert_eq!(path_of(None), "/");
        assert_eq!(
            path_of(Some(Object::Point(2))),
            "/org/freedesktop/NetworkManager/AccessPoint/2"
        );
    }
}
