//! The manager's objects on the bus, each reading what it says from the
//! model: the manager itself, its settings and agent manager, the Wi-Fi
//! device, access points, saved and active connections.

use std::collections::HashMap;

use zbus::{OwnedObjectPath, OwnedVariant, interface, message::Header};

use crate::flow::{self, Hub};
use crate::names::{Face, Fault, Object, active, path_of, vpn};
use crate::settings::{self, Settings, WIFI};

fn owned(path: String) -> OwnedObjectPath {
    OwnedObjectPath::try_from(path).expect("a path")
}

/// The object `path` names, where it is one of `kind`'s.
fn number(path: &OwnedObjectPath, kind: fn(u32) -> Object) -> Option<u32> {
    let object = Object::at(path.as_str())?;
    let n = match object {
        Object::Point(n) | Object::Saved(n) | Object::Active(n) | Object::Ip4(n) => n,
        _ => return None,
    };
    (kind(n) == object).then_some(n)
}

/// What a VPN says of itself, by its active connection's state.
pub fn vpn_state(state: u32) -> u32 {
    match state {
        active::ACTIVATING => vpn::CONNECT,
        active::ACTIVATED => vpn::ACTIVATED,
        _ => vpn::DISCONNECTED,
    }
}

fn unknown(what: &OwnedObjectPath) -> Fault {
    Fault::new("UnknownConnection", format!("Connection '{what}' is not available"))
}

pub struct Manager(pub Hub);

#[interface(name = "org.freedesktop.NetworkManager")]
impl Manager {
    async fn activate_connection(
        &self,
        connection: OwnedObjectPath,
        device: OwnedObjectPath,
        specific_object: OwnedObjectPath,
    ) -> Result<OwnedObjectPath, Fault> {
        let _ = device;
        self.0.record(format!("ActivateConnection {connection}"));
        let saved = number(&connection, Object::Saved).ok_or_else(|| unknown(&connection))?;
        let point = number(&specific_object, Object::Point);
        let n = flow::activate(&self.0, saved, point).await?;
        Ok(owned(Object::Active(n).path()))
    }

    /// Saves a new connection from what `connection` gives and what the
    /// point `specific_object` tells, and starts it.
    async fn add_and_activate_connection(
        &self,
        connection: Settings,
        device: OwnedObjectPath,
        specific_object: OwnedObjectPath,
    ) -> Result<(OwnedObjectPath, OwnedObjectPath), Fault> {
        let _ = device;
        let mut connection = connection;
        let point = number(&specific_object, Object::Point);
        let saved = self.0.with(|model| {
            model.complete(&mut connection, point);
            let mut secrets = connection.clone();
            let secrets = settings::part(&mut secrets);
            settings::check(&connection, &secrets)?;
            Ok::<_, Fault>(model.save(connection))
        })?;
        let id = self.0.with(|model| model.saved[&saved].id());
        self.0.record(format!("AddAndActivateConnection {id}"));
        self.0.show_saved(saved).await;
        let n = flow::activate(&self.0, saved, point).await?;
        Ok((owned(Object::Saved(saved).path()), owned(Object::Active(n).path())))
    }

    async fn deactivate_connection(&self, active_connection: OwnedObjectPath) -> Result<(), Fault> {
        self.0.record(format!("DeactivateConnection {active_connection}"));
        let n = number(&active_connection, Object::Active)
            .ok_or_else(|| Fault::new("ConnectionNotActive", "The connection was not active."))?;
        flow::deactivate(&self.0, n).await
    }

    fn get_devices(&self) -> Vec<OwnedObjectPath> {
        vec![owned(Object::Device.path())]
    }

    fn get_all_devices(&self) -> Vec<OwnedObjectPath> {
        vec![owned(Object::Device.path())]
    }

    fn check_connectivity(&self) -> u32 {
        self.0.with(|model| model.connectivity())
    }

    #[zbus(property)]
    fn wireless_enabled(&self) -> bool {
        self.0.with(|model| model.wireless)
    }

    #[zbus(property)]
    fn set_wireless_enabled(&mut self, on: bool) {
        self.0.record(format!("WirelessEnabled {on}"));
        // Off the object being set, which is held while its setter runs:
        // the radio adds and removes other objects.
        let hub = self.0.clone();
        std::thread::spawn(move || zbus::block_on(flow::radio(&hub, on)));
    }

    #[zbus(property)]
    fn wireless_hardware_enabled(&self) -> bool {
        self.0.with(|model| model.hardware)
    }

    #[zbus(property)]
    fn networking_enabled(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn primary_connection(&self) -> OwnedObjectPath {
        owned(path_of(self.0.with(|model| model.primary()).map(Object::Active)))
    }

    #[zbus(property)]
    fn primary_connection_type(&self) -> String {
        self.0.with(|model| {
            model
                .primary()
                .map(|n| model.active[&n].kind.clone())
                .unwrap_or_default()
        })
    }

    #[zbus(property)]
    fn active_connections(&self) -> Vec<OwnedObjectPath> {
        self.0
            .with(|model| model.active.keys().map(|n| owned(Object::Active(*n).path())).collect())
    }

    #[zbus(property)]
    fn devices(&self) -> Vec<OwnedObjectPath> {
        vec![owned(Object::Device.path())]
    }

    #[zbus(property)]
    fn state(&self) -> u32 {
        self.0.with(|model| model.state())
    }

    #[zbus(property)]
    fn connectivity(&self) -> u32 {
        self.0.with(|model| model.connectivity())
    }

    #[zbus(property)]
    fn version(&self) -> &str {
        "1.54.0"
    }
}

pub struct SettingsFace(pub Hub);

#[interface(name = "org.freedesktop.NetworkManager.Settings")]
impl SettingsFace {
    fn list_connections(&self) -> Vec<OwnedObjectPath> {
        self.0
            .with(|model| model.saved.keys().map(|n| owned(Object::Saved(*n).path())).collect())
    }

    fn get_connection_by_uuid(&self, uuid: &str) -> Result<OwnedObjectPath, Fault> {
        self.0
            .with(|model| {
                model
                    .saved
                    .iter()
                    .find(|(_, saved)| saved.uuid() == uuid)
                    .map(|(n, _)| *n)
            })
            .map(|n| owned(Object::Saved(n).path()))
            .ok_or_else(|| Fault::new("Settings.InvalidConnection", "No connection with the UUID was found."))
    }

    async fn add_connection(&self, connection: Settings) -> Result<OwnedObjectPath, Fault> {
        let mut secrets = connection.clone();
        let secrets = settings::part(&mut secrets);
        settings::check(&connection, &secrets)?;
        let n = self.0.with(|model| model.save(connection));
        let id = self.0.with(|model| model.saved[&n].id());
        self.0.record(format!("AddConnection {id}"));
        self.0.show_saved(n).await;
        Ok(owned(Object::Saved(n).path()))
    }

    #[zbus(property)]
    fn connections(&self) -> Vec<OwnedObjectPath> {
        self.list_connections()
    }

    #[zbus(property)]
    fn can_modify(&self) -> bool {
        true
    }
}

pub struct Agents(pub Hub);

#[interface(name = "org.freedesktop.NetworkManager.AgentManager")]
impl Agents {
    fn register(&self, identifier: &str, #[zbus(header)] header: Header<'_>) {
        self.register_with_capabilities(identifier, 0, header);
    }

    fn register_with_capabilities(&self, identifier: &str, capabilities: u32, #[zbus(header)] header: Header<'_>) {
        let _ = capabilities;
        let sender = header.sender().map(|name| name.to_string());
        self.0.record(format!("Register {identifier}"));
        self.0.with(|model| model.agent = sender);
    }

    fn unregister(&self, #[zbus(header)] header: Header<'_>) {
        let sender = header.sender().map(|name| name.to_string());
        self.0.record("Unregister");
        self.0.with(|model| {
            if model.agent == sender {
                model.agent = None;
            }
        });
    }
}

pub struct Device(pub Hub);

#[interface(name = "org.freedesktop.NetworkManager.Device")]
impl Device {
    async fn disconnect(&self) -> Result<(), Fault> {
        self.0.record("Disconnect");
        let current = self.0.with(|model| model.current);
        let n = current.ok_or_else(|| Fault::new("Device.NotActive", "This device is not active"))?;
        flow::deactivate(&self.0, n).await
    }

    #[zbus(property)]
    fn state(&self) -> u32 {
        self.0.with(|model| model.device)
    }

    #[zbus(property)]
    fn state_reason(&self) -> (u32, u32) {
        self.0.with(|model| (model.device, model.reason))
    }

    #[zbus(property)]
    fn interface(&self) -> &str {
        "wlan0"
    }

    #[zbus(property)]
    fn device_type(&self) -> u32 {
        // Wi-Fi.
        2
    }

    #[zbus(property)]
    fn managed(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn active_connection(&self) -> OwnedObjectPath {
        owned(path_of(self.0.with(|model| model.current).map(Object::Active)))
    }
}

pub struct Wireless(pub Hub);

#[interface(name = "org.freedesktop.NetworkManager.Device.Wireless")]
impl Wireless {
    fn get_access_points(&self) -> Vec<OwnedObjectPath> {
        self.access_points()
    }

    fn get_all_access_points(&self) -> Vec<OwnedObjectPath> {
        self.access_points()
    }

    fn request_scan(&self, options: HashMap<String, OwnedVariant>) -> Result<(), Fault> {
        let _ = options;
        self.0.record("RequestScan");
        flow::scan(&self.0)
    }

    #[zbus(property)]
    fn access_points(&self) -> Vec<OwnedObjectPath> {
        self.0.with(|model| {
            model
                .visible()
                .into_iter()
                .map(|n| owned(Object::Point(n).path()))
                .collect()
        })
    }

    #[zbus(property)]
    fn active_access_point(&self) -> OwnedObjectPath {
        let point = self.0.with(|model| {
            let n = model.current?;
            let up = model.active.get(&n)?;
            (up.state == active::ACTIVATED || model.device >= crate::names::device::CONFIG).then_some(up.point?)
        });
        owned(path_of(point.map(Object::Point)))
    }

    #[zbus(property)]
    fn last_scan(&self) -> i64 {
        self.0.with(|model| model.last_scan)
    }

    #[zbus(property)]
    fn hw_address(&self) -> &str {
        "02:00:00:00:00:00"
    }
}

pub struct Point(pub u32, pub Hub);

impl Point {
    fn read<T: Default>(&self, f: impl FnOnce(&crate::model::Point) -> T) -> T {
        self.1
            .with(|model| model.points.get(&self.0).map(f).unwrap_or_default())
    }
}

#[interface(name = "org.freedesktop.NetworkManager.AccessPoint")]
impl Point {
    #[zbus(property)]
    fn ssid(&self) -> Vec<u8> {
        self.read(|point| point.ssid.clone())
    }

    #[zbus(property)]
    fn strength(&self) -> u8 {
        self.read(|point| point.strength)
    }

    #[zbus(property)]
    fn flags(&self) -> u32 {
        self.read(|point| point.flags)
    }

    #[zbus(property)]
    fn wpa_flags(&self) -> u32 {
        self.read(|point| point.wpa)
    }

    #[zbus(property)]
    fn rsn_flags(&self) -> u32 {
        self.read(|point| point.rsn)
    }

    #[zbus(property)]
    fn frequency(&self) -> u32 {
        self.read(|point| point.frequency)
    }

    #[zbus(property)]
    fn hw_address(&self) -> String {
        self.read(|point| point.hw.clone())
    }

    #[zbus(property)]
    fn mode(&self) -> u32 {
        // Infrastructure.
        2
    }

    #[zbus(property)]
    fn max_bitrate(&self) -> u32 {
        self.read(|point| if point.frequency > 5000 { 866_700 } else { 144_400 })
    }

    #[zbus(property)]
    fn last_seen(&self) -> i32 {
        self.read(|point| point.last_seen)
    }
}

pub struct Saved(pub u32, pub Hub);

impl Saved {
    fn gone(&self) -> Fault {
        unknown(&owned(Object::Saved(self.0).path()))
    }
}

#[interface(name = "org.freedesktop.NetworkManager.Settings.Connection")]
impl Saved {
    fn get_settings(&self) -> Result<Settings, Fault> {
        self.1
            .with(|model| model.saved.get(&self.0).map(|saved| saved.settings.clone()))
            .ok_or_else(|| self.gone())
    }

    /// The secrets of one section, as the manager gives them to who may
    /// read them.
    fn get_secrets(&self, setting_name: &str) -> Result<Settings, Fault> {
        let secrets = self
            .1
            .with(|model| model.saved.get(&self.0).map(|saved| saved.secrets.clone()))
            .ok_or_else(|| self.gone())?;
        let section = secrets.get(setting_name).cloned().unwrap_or_default();
        Ok(Settings::from([(setting_name.to_owned(), section)]))
    }

    /// Takes new settings whole; secrets in them replace those kept, and
    /// those left out stay.
    async fn update(&self, properties: Settings) -> Result<(), Fault> {
        self.1.record(format!("Update {}", Object::Saved(self.0).path()));
        let mut properties = properties;
        let given = settings::part(&mut properties);
        self.1.with(|model| {
            let saved = model.saved.get_mut(&self.0).ok_or_else(|| self.gone())?;
            let mut secrets = saved.secrets.clone();
            for (section, values) in given {
                secrets.entry(section).or_default().extend(values);
            }
            if settings::text(&properties, crate::settings::CONNECTION, "uuid").is_none() {
                settings::put(&mut properties, crate::settings::CONNECTION, "uuid", saved.uuid());
            }
            settings::check(&properties, &secrets)?;
            saved.settings = properties;
            saved.secrets = secrets;
            Ok::<_, Fault>(())
        })?;
        self.1.emit(Object::Saved(self.0), Face::Saved, "Updated", &()).await;
        Ok(())
    }

    async fn delete(&self) -> Result<(), Fault> {
        self.1.record(format!("Delete {}", Object::Saved(self.0).path()));
        if !self.1.with(|model| model.saved.contains_key(&self.0)) {
            return Err(self.gone());
        }
        let hub = self.1.clone();
        let n = self.0;
        // Off the object being removed, so the reply goes first.
        std::thread::spawn(move || zbus::block_on(flow::forget(&hub, n)));
        Ok(())
    }

    #[zbus(property)]
    fn unsaved(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn flags(&self) -> u32 {
        0
    }

    #[zbus(property)]
    fn filename(&self) -> String {
        self.1
            .with(|model| model.saved.get(&self.0).map(|saved| saved.uuid()))
            .map(|uuid| format!("/run/NetworkManager/system-connections/{uuid}.nmconnection"))
            .unwrap_or_default()
    }
}

pub struct Active(pub u32, pub Hub);

impl Active {
    fn read<T: Default>(&self, f: impl FnOnce(&crate::model::Up) -> T) -> T {
        self.1
            .with(|model| model.active.get(&self.0).map(f).unwrap_or_default())
    }
}

#[interface(name = "org.freedesktop.NetworkManager.Connection.Active")]
impl Active {
    #[zbus(property)]
    fn id(&self) -> String {
        self.read(|up| up.id.clone())
    }

    #[zbus(property)]
    fn uuid(&self) -> String {
        self.read(|up| up.uuid.clone())
    }

    #[zbus(property, name = "Type")]
    fn kind(&self) -> String {
        self.read(|up| up.kind.clone())
    }

    #[zbus(property)]
    fn vpn(&self) -> bool {
        self.read(|up| up.vpn)
    }

    #[zbus(property)]
    fn state(&self) -> u32 {
        self.read(|up| up.state)
    }

    #[zbus(property)]
    fn connection(&self) -> OwnedObjectPath {
        owned(path_of(self.read(|up| up.saved).map(Object::Saved)))
    }

    #[zbus(property)]
    fn specific_object(&self) -> OwnedObjectPath {
        owned(path_of(self.read(|up| up.point).map(Object::Point)))
    }

    #[zbus(property)]
    fn devices(&self) -> Vec<OwnedObjectPath> {
        if self.read(|up| up.kind == WIFI) {
            vec![owned(Object::Device.path())]
        } else {
            vec![]
        }
    }

    #[zbus(property)]
    fn default(&self) -> bool {
        self.1.with(|model| model.primary() == Some(self.0))
    }

    #[zbus(property)]
    fn ip4_config(&self) -> OwnedObjectPath {
        let up = self.read(|up| up.kind == WIFI && up.state == active::ACTIVATED);
        owned(path_of(up.then_some(Object::Ip4(1))))
    }
}

pub struct Vpn(pub u32, pub Hub);

#[interface(name = "org.freedesktop.NetworkManager.VPN.Connection")]
impl Vpn {
    #[zbus(property)]
    fn vpn_state(&self) -> u32 {
        vpn_state(self.1.with(|model| model.active.get(&self.0).map_or(0, |up| up.state)))
    }

    #[zbus(property)]
    fn banner(&self) -> &str {
        ""
    }
}

pub struct Ip4;

#[interface(name = "org.freedesktop.NetworkManager.IP4Config")]
impl Ip4 {
    #[zbus(property)]
    fn address_data(&self) -> Vec<HashMap<String, OwnedVariant>> {
        vec![HashMap::from([("address".to_owned(), settings::own("192.168.1.5"))])]
    }
}
