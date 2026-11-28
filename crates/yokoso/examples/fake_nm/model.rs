//! What the stand's network manager knows: the access points in the air,
//! the saved connections, the active ones, and the one Wi-Fi device.

use std::collections::{BTreeMap, HashMap};

use crate::names::{active, ap, device, global};
use crate::settings::{self, CONNECTION, SECURITY, Settings, VPN, WIFI};

/// An access point in reach.
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    pub ssid: Vec<u8>,
    pub strength: u8,
    pub flags: u32,
    pub wpa: u32,
    pub rsn: u32,
    pub frequency: u32,
    pub hw: String,
    /// When it was last seen by a scan, in seconds of boot time.
    pub last_seen: i32,
}

impl Point {
    /// A point named `ssid`, protected as `security` says: "open", "wep",
    /// "wpa", "wpa2", "wpa3" or "enterprise".
    pub fn new(n: u32, ssid: &str, strength: u8, security: &str) -> Point {
        let ccmp = ap::PAIR_CCMP | ap::GROUP_CCMP;
        let (flags, wpa, rsn) = match security {
            "wep" => (ap::PRIVACY, 0, 0),
            "wpa" => (ap::PRIVACY, ap::PAIR_TKIP | ap::GROUP_TKIP | ap::KEY_MGMT_PSK, 0),
            "wpa2" => (ap::PRIVACY, 0, ccmp | ap::KEY_MGMT_PSK),
            "wpa3" => (ap::PRIVACY, 0, ccmp | ap::KEY_MGMT_SAE),
            "enterprise" => (ap::PRIVACY, 0, ccmp | ap::KEY_MGMT_802_1X),
            _ => (0, 0, 0),
        };
        Point {
            ssid: ssid.as_bytes().to_vec(),
            strength,
            flags,
            wpa,
            rsn,
            frequency: if n.is_multiple_of(2) { 5180 } else { 2437 },
            hw: format!("02:00:00:00:{:02X}:{:02X}", n >> 8 & 0xff, n & 0xff),
            last_seen: 0,
        }
    }

    /// How a connection to this point manages its keys: none for an open one.
    pub fn key_mgmt(&self) -> Option<&'static str> {
        let both = self.wpa | self.rsn;
        if both & ap::KEY_MGMT_SAE != 0 {
            Some("sae")
        } else if both & ap::KEY_MGMT_802_1X != 0 {
            Some("wpa-eap")
        } else if both & ap::KEY_MGMT_PSK != 0 {
            Some("wpa-psk")
        } else if self.flags & ap::PRIVACY != 0 {
            Some("none")
        } else {
            None
        }
    }
}

/// A saved connection: what anyone may read, and its secrets apart.
#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
    pub settings: Settings,
    pub secrets: Settings,
}

impl Saved {
    pub fn id(&self) -> String {
        settings::text(&self.settings, CONNECTION, "id").unwrap_or_default()
    }

    pub fn kind(&self) -> String {
        settings::text(&self.settings, CONNECTION, "type").unwrap_or_default()
    }

    pub fn uuid(&self) -> String {
        settings::text(&self.settings, CONNECTION, "uuid").unwrap_or_default()
    }

    pub fn ssid(&self) -> Option<Vec<u8>> {
        settings::bytes(&self.settings, WIFI, "ssid")
    }
}

/// An active connection: one of the saved ones on its way up or up, or a
/// tunnel the manager sees but did not make.
#[derive(Clone, Debug, PartialEq)]
pub struct Up {
    pub saved: Option<u32>,
    pub id: String,
    pub uuid: String,
    pub kind: String,
    pub vpn: bool,
    pub state: u32,
    /// The access point it is on, for Wi-Fi.
    pub point: Option<u32>,
}

#[derive(Debug, Default)]
pub struct Model {
    pub wireless: bool,
    pub hardware: bool,
    /// Every point in reach; the device sees them while Wi-Fi is on.
    pub points: BTreeMap<u32, Point>,
    pub saved: BTreeMap<u32, Saved>,
    pub active: BTreeMap<u32, Up>,
    next: u32,
    pub device: u32,
    pub reason: u32,
    /// The active connection on the device.
    pub current: Option<u32>,
    /// When the last scan ended, in milliseconds of boot time; -1 for never.
    pub last_scan: i64,
    pub scanning: bool,
    /// The right passphrase per network, where the stand says one.
    pub passwords: HashMap<Vec<u8>, String>,
    /// The reason the next activation fails with, where the stand says so.
    pub fail_next: Option<u32>,
    /// The saved connection last up, the first to come back.
    pub last_used: Option<u32>,
    /// Activations stop short of up while held.
    pub hold: bool,
    /// The unique bus name of the registered secret agent.
    pub agent: Option<String>,
    /// What was asked of the manager, a line each.
    pub calls: Vec<String>,
}

impl Model {
    /// A number for a new object; numbers are never reused, as the manager
    /// never reuses a path.
    pub fn number(&mut self) -> u32 {
        self.next += 1;
        self.next
    }

    /// The points the device sees, by number.
    pub fn visible(&self) -> Vec<u32> {
        if self.wireless {
            self.points.keys().copied().collect()
        } else {
            Vec::new()
        }
    }

    /// The strongest visible point named `ssid`.
    pub fn point_named(&self, ssid: &[u8]) -> Option<u32> {
        self.visible()
            .into_iter()
            .filter(|n| self.points[n].ssid == ssid)
            .max_by_key(|n| self.points[n].strength)
    }

    /// The active connection of the saved one `n`.
    pub fn active_of(&self, n: u32) -> Option<u32> {
        self.active.iter().find(|(_, up)| up.saved == Some(n)).map(|(n, _)| *n)
    }

    /// The connection the default route goes by: the device's, once up.
    pub fn primary(&self) -> Option<u32> {
        self.current
            .filter(|n| self.active.get(n).is_some_and(|up| up.state == active::ACTIVATED))
    }

    pub fn state(&self) -> u32 {
        if self.primary().is_some() {
            global::CONNECTED_GLOBAL
        } else if self.active.values().any(|up| up.state == active::ACTIVATING) {
            global::CONNECTING
        } else {
            global::DISCONNECTED
        }
    }

    pub fn connectivity(&self) -> u32 {
        if self.primary().is_some() {
            global::CONNECTIVITY_FULL
        } else {
            global::CONNECTIVITY_NONE
        }
    }

    /// Saves `settings`, its secrets parted from it, and gives its number.
    pub fn save(&mut self, mut settings: Settings) -> u32 {
        let n = self.number();
        if settings::text(&settings, CONNECTION, "uuid").is_none() {
            let uuid = format!("5a7e0000-0000-4000-8000-{n:012x}");
            settings::put(&mut settings, CONNECTION, "uuid", uuid);
        }
        let secrets = settings::part(&mut settings);
        self.saved.insert(n, Saved { settings, secrets });
        n
    }

    /// The settings a new connection to the point `point` takes from it,
    /// where `settings` leave them out.
    pub fn complete(&self, settings: &mut Settings, point: Option<u32>) {
        let point = point.and_then(|n| self.points.get(&n));
        if let Some(point) = point {
            if settings::bytes(settings, WIFI, "ssid").is_none() {
                settings::put(settings, WIFI, "ssid", point.ssid.clone());
            }
            if let Some(key_mgmt) = point.key_mgmt()
                && settings::text(settings, SECURITY, "key-mgmt").is_none()
            {
                settings::put(settings, SECURITY, "key-mgmt", key_mgmt);
            }
        }
        let ssid = settings::bytes(settings, WIFI, "ssid");
        if settings::text(settings, CONNECTION, "type").is_none() && ssid.is_some() {
            settings::put(settings, CONNECTION, "type", WIFI);
        }
        if settings::text(settings, CONNECTION, "id").is_none()
            && let Some(ssid) = ssid
        {
            settings::put(settings, CONNECTION, "id", String::from_utf8_lossy(&ssid).into_owned());
        }
    }

    /// The device's state, and why, as it goes: whether it changed.
    pub fn to(&mut self, state: u32, reason: u32) -> Option<(u32, u32, u32)> {
        let old = self.device;
        (old != state).then(|| {
            self.device = state;
            self.reason = reason;
            (state, old, reason)
        })
    }

    /// The stand's network at first: three networks in reach, the open one
    /// up, and a VPN saved.
    pub fn stand() -> Model {
        let mut model = Model {
            wireless: true,
            hardware: true,
            device: device::DISCONNECTED,
            last_scan: -1,
            ..Model::default()
        };
        for (ssid, strength, security) in [
            ("Stand", 72, "open"),
            ("zyxw Home", 64, "wpa2"),
            ("zyxw Cafe", 48, "open"),
        ] {
            let n = model.number();
            model.points.insert(n, Point::new(n, ssid, strength, security));
        }
        let mut stand = Settings::new();
        model.complete(&mut stand, Some(1));
        let saved = model.save(stand);
        let mut vpn = Settings::new();
        settings::put(&mut vpn, CONNECTION, "id", "zyxw office");
        settings::put(&mut vpn, CONNECTION, "type", VPN);
        settings::put(&mut vpn, VPN, "service-type", "org.freedesktop.NetworkManager.openvpn");
        model.save(vpn);
        let n = model.number();
        let up = model.up(saved, Some(1), active::ACTIVATED);
        model.active.insert(n, up);
        model.current = Some(n);
        model.device = device::ACTIVATED;
        model
    }

    /// The saved connection `saved` as it starts on its way.
    pub fn up(&self, saved: u32, point: Option<u32>, state: u32) -> Up {
        let connection = &self.saved[&saved];
        let kind = connection.kind();
        Up {
            saved: Some(saved),
            id: connection.id(),
            uuid: connection.uuid(),
            vpn: kind == VPN,
            kind,
            state,
            point,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_tells_how_it_is_protected() {
        assert_eq!(Point::new(1, "a", 50, "open").key_mgmt(), None);
        assert_eq!(Point::new(1, "a", 50, "wep").key_mgmt(), Some("none"));
        assert_eq!(Point::new(1, "a", 50, "wpa").key_mgmt(), Some("wpa-psk"));
        assert_eq!(Point::new(1, "a", 50, "wpa2").key_mgmt(), Some("wpa-psk"));
        assert_eq!(Point::new(1, "a", 50, "wpa3").key_mgmt(), Some("sae"));
        assert_eq!(Point::new(1, "a", 50, "enterprise").key_mgmt(), Some("wpa-eap"));
        assert_eq!(Point::new(258, "a", 50, "open").hw, "02:00:00:00:01:02");
    }

    #[test]
    fn the_stand_starts_on_its_open_network() {
        let model = Model::stand();
        let up = model.primary().unwrap();
        assert_eq!(model.active[&up].id, "Stand");
        assert_eq!(model.state(), global::CONNECTED_GLOBAL);
        assert_eq!(model.visible().len(), 3);
        let vpn = model.saved.values().find(|saved| saved.kind() == VPN).unwrap();
        assert_eq!(vpn.id(), "zyxw office");
    }

    #[test]
    fn a_new_connection_takes_what_it_leaves_out_from_its_point() {
        let mut model = Model::stand();
        let home = model.point_named(b"zyxw Home").unwrap();
        let mut settings = Settings::new();
        settings::put(&mut settings, SECURITY, "psk", "zyxw-secret");
        model.complete(&mut settings, Some(home));
        assert_eq!(
            settings::text(&settings, CONNECTION, "id").as_deref(),
            Some("zyxw Home")
        );
        assert_eq!(settings::text(&settings, CONNECTION, "type").as_deref(), Some(WIFI));
        assert_eq!(
            settings::text(&settings, SECURITY, "key-mgmt").as_deref(),
            Some("wpa-psk")
        );
        let n = model.save(settings);
        let saved = &model.saved[&n];
        assert_eq!(
            settings::text(&saved.secrets, SECURITY, "psk").as_deref(),
            Some("zyxw-secret")
        );
        assert_eq!(settings::text(&saved.settings, SECURITY, "psk"), None);
        assert!(!saved.uuid().is_empty());
    }

    #[test]
    fn with_wifi_off_no_point_is_seen() {
        let mut model = Model::stand();
        model.wireless = false;
        assert!(model.visible().is_empty());
        assert_eq!(model.point_named(b"Stand"), None);
    }

    #[test]
    fn the_device_says_only_a_change() {
        let mut model = Model::stand();
        assert_eq!(model.to(device::ACTIVATED, 0), None);
        assert_eq!(
            model.to(device::DISCONNECTED, 39),
            Some((device::DISCONNECTED, device::ACTIVATED, 39))
        );
    }
}
