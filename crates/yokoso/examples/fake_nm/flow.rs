//! What the manager does over time: connections on their way up and down,
//! the radio switched, scans, questions to the secret agent. Each change is
//! said on the bus as it happens, the way the manager says it.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use zbus::{Connection, ObjectPath};

use crate::faces;
use crate::model::Model;
use crate::names::{AGENT, AGENT_PATH, Face, Fault, Object, active, active_reason, ask, device, reason, secret};
use crate::settings::{self, CONNECTION, SECURITY, Settings, WIFI};

pub struct Nm {
    pub model: Mutex<Model>,
    pub bus: Connection,
}

pub type Hub = Arc<Nm>;

/// A step on the way: long enough to see, short enough for a test.
fn pause() {
    std::thread::sleep(Duration::from_millis(150));
}

/// Milliseconds since boot, the clock the manager stamps scans with.
pub fn boottime_ms() -> i64 {
    let uptime = std::fs::read_to_string("/proc/uptime").unwrap_or_default();
    let seconds: f64 = uptime.split(' ').next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
    (seconds * 1000.0) as i64
}

fn path(object: Object) -> ObjectPath<'static> {
    ObjectPath::try_from(object.path()).expect("a path")
}

impl Nm {
    pub fn with<T>(&self, f: impl FnOnce(&mut Model) -> T) -> T {
        f(&mut self.model.lock().unwrap())
    }

    pub fn record(&self, line: impl Into<String>) {
        self.with(|model| model.calls.push(line.into()));
    }

    /// Says the properties `names` of `object` changed: whoever caches them
    /// reads them again.
    pub async fn changed(&self, object: Object, face: Face, names: &[&str]) {
        let none: HashMap<&str, zbus::Variant<'_>> = HashMap::new();
        let _ = self
            .bus
            .emit_signal(
                None::<&str>,
                object.path(),
                "org.freedesktop.DBus.Properties",
                "PropertiesChanged",
                &(face.name(), none, names),
            )
            .await;
    }

    pub async fn emit<B>(&self, object: Object, face: Face, name: &str, body: &B)
    where
        B: serde::Serialize + zbus::zvariant::DynamicType,
    {
        let _ = self
            .bus
            .emit_signal(None::<&str>, object.path(), face.name(), name, body)
            .await;
    }

    /// Says what the manager's own properties depend on changed.
    pub async fn manager_changed(&self) {
        let names = [
            "ActiveConnections",
            "PrimaryConnection",
            "PrimaryConnectionType",
            "State",
            "Connectivity",
            "WirelessEnabled",
        ];
        self.changed(Object::Manager, Face::Manager, &names).await;
    }

    async fn device_to(&self, state: u32, why: u32) {
        let Some(change) = self.with(|model| model.to(state, why)) else {
            return;
        };
        self.emit(Object::Device, Face::Device, "StateChanged", &change).await;
        self.changed(
            Object::Device,
            Face::Device,
            &["State", "StateReason", "ActiveConnection"],
        )
        .await;
        self.changed(Object::Device, Face::Wireless, &["ActiveAccessPoint"])
            .await;
    }

    async fn active_to(&self, n: u32, state: u32, why: u32) {
        let Some(vpn) = self.with(|model| {
            let up = model.active.get_mut(&n)?;
            up.state = state;
            Some(up.vpn)
        }) else {
            return;
        };
        self.emit(Object::Active(n), Face::Active, "StateChanged", &(state, why))
            .await;
        self.changed(Object::Active(n), Face::Active, &["State", "Ip4Config"])
            .await;
        if vpn {
            let vpn_state = faces::vpn_state(state);
            self.emit(Object::Active(n), Face::Vpn, "VpnStateChanged", &(vpn_state, why))
                .await;
            self.changed(Object::Active(n), Face::Vpn, &["VpnState"]).await;
        }
        self.manager_changed().await;
    }

    pub async fn show_point(self: &Arc<Self>, n: u32) {
        let server = self.bus.object_server();
        let _ = server.at(Object::Point(n).path(), faces::Point(n, self.clone())).await;
        self.emit(
            Object::Device,
            Face::Wireless,
            "AccessPointAdded",
            &(path(Object::Point(n)),),
        )
        .await;
        self.changed(Object::Device, Face::Wireless, &["AccessPoints"]).await;
    }

    pub async fn hide_point(self: &Arc<Self>, n: u32) {
        let server = self.bus.object_server();
        let _ = server.remove::<faces::Point, _>(Object::Point(n).path()).await;
        self.emit(
            Object::Device,
            Face::Wireless,
            "AccessPointRemoved",
            &(path(Object::Point(n)),),
        )
        .await;
        self.changed(Object::Device, Face::Wireless, &["AccessPoints"]).await;
    }

    pub async fn show_saved(self: &Arc<Self>, n: u32) {
        let server = self.bus.object_server();
        let _ = server.at(Object::Saved(n).path(), faces::Saved(n, self.clone())).await;
        self.emit(
            Object::Settings,
            Face::Settings,
            "NewConnection",
            &(path(Object::Saved(n)),),
        )
        .await;
        self.changed(Object::Settings, Face::Settings, &["Connections"]).await;
    }

    pub async fn show_active(self: &Arc<Self>, n: u32) {
        let server = self.bus.object_server();
        let _ = server
            .at(Object::Active(n).path(), faces::Active(n, self.clone()))
            .await;
        if self.with(|model| model.active.get(&n).is_some_and(|up| up.vpn)) {
            let _ = server.at(Object::Active(n).path(), faces::Vpn(n, self.clone())).await;
        }
        self.manager_changed().await;
    }

    /// Takes the active connection `n` down: gone from the bus once down.
    pub async fn take_down(&self, n: u32, why: u32) {
        let on_device = self.with(|model| model.current == Some(n));
        self.active_to(n, active::DEACTIVATED, why).await;
        let up = self.with(|model| {
            if model.current == Some(n) {
                model.current = None;
            }
            model.active.remove(&n)
        });
        let server = self.bus.object_server();
        if up.as_ref().is_some_and(|up| up.vpn) {
            let _ = server.remove::<faces::Vpn, _>(Object::Active(n).path()).await;
        }
        let _ = server.remove::<faces::Active, _>(Object::Active(n).path()).await;
        if on_device {
            self.changed(Object::Device, Face::Device, &["ActiveConnection"]).await;
        }
        self.manager_changed().await;
    }
}

/// Starts the saved connection `saved`, on the point `point` where given:
/// the active connection it gets, on its way up on a thread of its own.
pub async fn activate(hub: &Hub, saved: u32, point: Option<u32>) -> Result<u32, Fault> {
    let start = hub.with(|model| {
        let Some(connection) = model.saved.get(&saved) else {
            return Err(Fault::new(
                "UnknownConnection",
                format!("Connection '{}' is not available", Object::Saved(saved).path()),
            ));
        };
        let wifi = connection.kind() == WIFI;
        if wifi && !model.wireless {
            return Err(Fault::new(
                "UnknownDevice",
                "No suitable device found for this connection (device wlan0 not available because device is not available).",
            ));
        }
        let point = if wifi {
            point.or_else(|| connection.ssid().and_then(|ssid| model.point_named(&ssid)))
        } else {
            None
        };
        let again = model.active_of(saved);
        let before = if wifi { model.current } else { None };
        let n = model.number();
        let up = model.up(saved, point, active::ACTIVATING);
        model.active.insert(n, up);
        if wifi {
            model.current = Some(n);
        }
        Ok((n, wifi, again, before))
    })?;
    let (n, wifi, again, before) = start;
    for old in [again, before].into_iter().flatten() {
        if old != n {
            hub.take_down(old, active_reason::DEVICE_DISCONNECTED).await;
        }
    }
    hub.show_active(n).await;
    if wifi {
        if before.is_some() {
            hub.device_to(device::DISCONNECTED, reason::NEW_ACTIVATION).await;
        }
        hub.changed(Object::Device, Face::Device, &["ActiveConnection"]).await;
    }
    let hub = hub.clone();
    std::thread::spawn(move || zbus::block_on(run(&hub, n, saved, wifi)));
    Ok(n)
}

/// Whether the active connection `n` is still the one being brought up.
fn going(hub: &Hub, n: u32) -> bool {
    hub.with(|model| model.active.get(&n).is_some_and(|up| up.state == active::ACTIVATING))
}

async fn run(hub: &Hub, n: u32, saved: u32, wifi: bool) {
    if !wifi {
        pause();
        if !going(hub, n) {
            return;
        }
        if let Some(why) = hub.with(|model| model.fail_next.take()) {
            hub.take_down(n, why).await;
            return;
        }
        hub.with(|model| stamp(model, saved));
        hub.active_to(n, active::ACTIVATED, active_reason::NONE).await;
        return;
    }
    for state in [device::PREPARE, device::CONFIG] {
        pause();
        if !going(hub, n) {
            return;
        }
        hub.device_to(state, reason::NONE).await;
    }
    if hub.with(|model| model.active[&n].point.is_none()) {
        fail(hub, n, reason::SSID_NOT_FOUND).await;
        return;
    }
    if let Err(why) = secrets(hub, n, saved).await {
        fail(hub, n, why).await;
        return;
    }
    if let Some(why) = hub.with(|model| model.fail_next.take()) {
        fail(hub, n, why).await;
        return;
    }
    pause();
    if !going(hub, n) {
        return;
    }
    hub.device_to(device::IP_CONFIG, reason::NONE).await;
    finish(hub, n).await;
}

/// Brings the active connection `n` the last step up, once the stand lets
/// it.
pub async fn finish(hub: &Hub, n: u32) {
    loop {
        pause();
        if !going(hub, n) {
            return;
        }
        if !hub.with(|model| model.hold) {
            break;
        }
    }
    if let Some(saved) = hub.with(|model| model.active[&n].saved) {
        hub.with(|model| stamp(model, saved));
    }
    hub.device_to(device::ACTIVATED, reason::NONE).await;
    hub.active_to(n, active::ACTIVATED, active_reason::NONE).await;
    hub.changed(Object::Device, Face::Wireless, &["ActiveAccessPoint"])
        .await;
}

/// Marks the saved connection `n` as up just now, for the next time the
/// radio comes on.
fn stamp(model: &mut Model, n: u32) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_secs());
    if let Some(saved) = model.saved.get_mut(&n) {
        settings::put(&mut saved.settings, CONNECTION, "timestamp", now);
    }
    model.last_used = Some(n);
}

/// The device fails with `why`, and its connection goes.
async fn fail(hub: &Hub, n: u32, why: u32) {
    hub.device_to(device::FAILED, why).await;
    let gone = if why == reason::NO_SECRETS {
        active_reason::NO_SECRETS
    } else {
        active_reason::DEVICE_DISCONNECTED
    };
    hub.take_down(n, gone).await;
    pause();
    hub.device_to(device::DISCONNECTED, reason::NONE).await;
}

/// Gets the secret the connection needs, from what is saved or from the
/// agent, and tries it: a wrong one is asked for anew, as the manager asks.
async fn secrets(hub: &Hub, n: u32, saved: u32) -> Result<(), u32> {
    let mut flags = ask::ALLOW_INTERACTION;
    for _ in 0..4 {
        let (needed, have, right, settings) = hub.with(|model| {
            let connection = &model.saved[&saved];
            let needed = settings::needed(&connection.settings);
            let have = needed.and_then(|(section, key)| settings::text(&connection.secrets, section, key));
            let right = connection.ssid().and_then(|ssid| model.passwords.get(&ssid).cloned());
            (needed, have, right, connection.settings.clone())
        });
        let Some((section, key)) = needed else {
            return Ok(());
        };
        let given = match have {
            Some(have) if flags & ask::REQUEST_NEW == 0 => have,
            _ => {
                hub.device_to(device::NEED_AUTH, reason::NONE).await;
                let answer = question(hub, saved, settings, section, flags).await?;
                let Some(given) = settings::text(&answer, section, key) else {
                    return Err(reason::NO_SECRETS);
                };
                hub.with(|model| {
                    let connection = model.saved.get_mut(&saved).expect("the connection");
                    if settings::kept(&connection.settings, section, key) & (secret::AGENT_OWNED | secret::NOT_SAVED)
                        == 0
                    {
                        settings::put(&mut connection.secrets, section, key, given.clone());
                    }
                });
                if !going(hub, n) {
                    return Err(reason::NONE);
                }
                hub.device_to(device::CONFIG, reason::NONE).await;
                given
            }
        };
        if section != SECURITY || right.is_none_or(|right| right == given) {
            return Ok(());
        }
        pause();
        flags |= ask::REQUEST_NEW;
    }
    Err(reason::NO_SECRETS)
}

/// Asks the registered agent for the secrets of `section`.
async fn question(hub: &Hub, saved: u32, settings: Settings, section: &str, flags: u32) -> Result<Settings, u32> {
    let Some(agent) = hub.with(|model| model.agent.clone()) else {
        return Err(reason::NO_SECRETS);
    };
    hub.record(format!("GetSecrets {section} {flags}"));
    let hints: Vec<String> = Vec::new();
    let body = (settings, path(Object::Saved(saved)), section, hints, flags);
    let reply = hub
        .bus
        .call_method(Some(agent.as_str()), AGENT_PATH, Some(AGENT), "GetSecrets", &body)
        .await
        .map_err(|_| reason::NO_SECRETS)?;
    let answer: Settings = reply.body().deserialize().map_err(|_| reason::NO_SECRETS)?;
    Ok(answer)
}

/// Takes down the active connection `n`, at the user's word.
pub async fn deactivate(hub: &Hub, n: u32) -> Result<(), Fault> {
    let on_device = hub.with(|model| model.active.contains_key(&n).then_some(model.current == Some(n)));
    let Some(on_device) = on_device else {
        return Err(Fault::new("ConnectionNotActive", "The connection was not active."));
    };
    if on_device {
        hub.device_to(device::DEACTIVATING, reason::USER_REQUESTED).await;
    }
    hub.active_to(n, active::DEACTIVATING, active_reason::USER_DISCONNECTED)
        .await;
    hub.take_down(n, active_reason::USER_DISCONNECTED).await;
    if on_device {
        hub.device_to(device::DISCONNECTED, reason::USER_REQUESTED).await;
    }
    Ok(())
}

/// Switches the Wi-Fi radio: off, its connection goes and no point is
/// seen; on, the points come back and the last network used comes up.
pub async fn radio(hub: &Hub, on: bool) {
    let (was, points, current) = hub.with(|model| {
        let was = model.wireless;
        let points: Vec<u32> = model.points.keys().copied().collect();
        (was, points, model.current)
    });
    if was == on {
        return;
    }
    if !on {
        if let Some(n) = current {
            hub.take_down(n, active_reason::DEVICE_DISCONNECTED).await;
        }
        hub.with(|model| model.wireless = false);
        for n in points {
            hub.hide_point(n).await;
        }
        hub.device_to(device::UNAVAILABLE, reason::NONE).await;
        hub.manager_changed().await;
        return;
    }
    hub.with(|model| model.wireless = true);
    for n in points {
        hub.show_point(n).await;
    }
    hub.device_to(device::DISCONNECTED, reason::SUPPLICANT_AVAILABLE).await;
    hub.manager_changed().await;
    if let Some(saved) = hub.with(|model| autoconnect(model)) {
        let _ = activate(hub, saved, None).await;
    }
}

/// The saved Wi-Fi network to bring up by itself: the last used of those in
/// reach.
fn autoconnect(model: &Model) -> Option<u32> {
    model
        .saved
        .iter()
        .filter(|(_, saved)| saved.kind() == WIFI)
        .filter(|(_, saved)| settings::flag(&saved.settings, CONNECTION, "autoconnect") != Some(false))
        .filter(|(_, saved)| saved.ssid().is_some_and(|ssid| model.point_named(&ssid).is_some()))
        .max_by_key(|(n, saved)| {
            (
                model.last_used == Some(**n),
                settings::number(&saved.settings, CONNECTION, "timestamp"),
                std::cmp::Reverse(**n),
            )
        })
        .map(|(n, _)| *n)
}

/// A scan: a moment later, every point seen anew and the scan's time.
pub fn scan(hub: &Hub) -> Result<(), Fault> {
    let start = hub.with(|model| {
        if !model.wireless {
            return Err(Fault::new(
                "Device.NotAllowed",
                "Scanning not allowed while unavailable",
            ));
        }
        Ok(!std::mem::replace(&mut model.scanning, true))
    })?;
    if start {
        let hub = hub.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            zbus::block_on(async {
                let now = boottime_ms();
                let points = hub.with(|model| {
                    model.scanning = false;
                    model.last_scan = now;
                    for point in model.points.values_mut() {
                        point.last_seen = (now / 1000) as i32;
                    }
                    model.visible()
                });
                for n in points {
                    hub.changed(Object::Point(n), Face::Point, &["LastSeen"]).await;
                }
                hub.changed(Object::Device, Face::Wireless, &["LastScan"]).await;
            });
        });
    }
    Ok(())
}

/// Forgets the saved connection `n`: down first where it is up.
pub async fn forget(hub: &Hub, n: u32) {
    if let Some(up) = hub.with(|model| model.active_of(n)) {
        let on_device = hub.with(|model| model.current == Some(up));
        hub.take_down(up, active_reason::CONNECTION_REMOVED).await;
        if on_device {
            hub.device_to(device::DISCONNECTED, reason::CONNECTION_REMOVED).await;
        }
    }
    hub.with(|model| model.saved.remove(&n));
    let _ = hub
        .bus
        .object_server()
        .remove::<crate::faces::Saved, _>(Object::Saved(n).path())
        .await;
    hub.emit(Object::Saved(n), Face::Saved, "Removed", &()).await;
    hub.emit(
        Object::Settings,
        Face::Settings,
        "ConnectionRemoved",
        &(path(Object::Saved(n)),),
    )
    .await;
    hub.changed(Object::Settings, Face::Settings, &["Connections"]).await;
}
