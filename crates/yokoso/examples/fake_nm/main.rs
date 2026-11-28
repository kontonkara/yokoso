//! A network manager for the stand, on the bus it is given as the system's,
//! with NetworkManager's own objects, interfaces and paths: the Wi-Fi radio,
//! one Wi-Fi device and the access points it sees, saved connections with
//! their secrets, active ones on their way up and down, a VPN, and a secret
//! agent asked where a secret is missing or wrong. The stand drives it, and
//! reads what was asked of it, with a word on its own interface:
//!
//!   busctl --user call org.freedesktop.NetworkManager /stand stand.Network Wifi b false
//!   busctl --user call org.freedesktop.NetworkManager /stand stand.Network Vpn b true
//!   busctl --user call org.freedesktop.NetworkManager /stand stand.Network Connecting b true
//!   busctl --user call org.freedesktop.NetworkManager /stand stand.Network Strength y 40
//!   busctl --user call org.freedesktop.NetworkManager /stand stand.Network Burst u 500
//!   busctl --user call org.freedesktop.NetworkManager /stand stand.Network AddPoint sys "zyxw Lab" 50 wpa3
//!   busctl --user call org.freedesktop.NetworkManager /stand stand.Network RemovePoint s "zyxw Lab"
//!   busctl --user call org.freedesktop.NetworkManager /stand stand.Network PointStrength sy "zyxw Lab" 20
//!   busctl --user call org.freedesktop.NetworkManager /stand stand.Network Password ss "zyxw Home" zyxw-secret
//!   busctl --user call org.freedesktop.NetworkManager /stand stand.Network FailNext u 8
//!   busctl --user call org.freedesktop.NetworkManager /stand stand.Network Hardware b false
//!   busctl --user call org.freedesktop.NetworkManager /stand stand.Network Calls
//!
//! Its numbers start where the stand's network does: three networks in reach
//! ("Stand", open and up; "zyxw Home", WPA2; "zyxw Cafe", open), the "zyxw
//! office" VPN saved.
//!
//! Started as `fake_nm agent PSK...` it is a secret agent instead.

mod agent;
mod faces;
mod flow;
mod model;
// The manager's numbers whole, as it has them, not only those used here.
#[allow(dead_code)]
mod names;
mod settings;

use std::sync::{Arc, Mutex};

use zbus::{Connection, OwnedObjectPath, interface};

use flow::{Hub, Nm};
use model::{Point, Up};
use names::{Face, Fault, Object, active};

struct Stand(Hub);

impl Stand {
    /// The point the stand means: named `ssid`.
    fn named(&self, ssid: &str) -> Result<u32, Fault> {
        self.0
            .with(|model| {
                model
                    .points
                    .iter()
                    .find(|(_, point)| point.ssid == ssid.as_bytes())
                    .map(|(n, _)| *n)
            })
            .ok_or_else(|| Fault::new("Stand.NoSuchPoint", format!("no point called {ssid}")))
    }

    /// The point the device is on, or the first.
    fn current_point(&self) -> Option<u32> {
        self.0.with(|model| {
            model
                .current
                .and_then(|n| model.active.get(&n)?.point)
                .or_else(|| model.points.keys().next().copied())
        })
    }

    async fn strength_of(&self, n: u32, value: u8) {
        self.0.with(|model| {
            if let Some(point) = model.points.get_mut(&n) {
                point.strength = value;
            }
        });
        self.0.changed(Object::Point(n), Face::Point, &["Strength"]).await;
    }
}

#[interface(name = "stand.Network")]
impl Stand {
    /// The Wi-Fi radio on or off, as the switch in the shell would.
    async fn wifi(&self, on: bool) {
        flow::radio(&self.0, on).await;
    }

    /// A tunnel up or down that the manager sees but did not make, called
    /// "myvpn".
    async fn vpn(&self, up: bool) {
        let tunnel = self.0.with(|model| {
            model
                .active
                .iter()
                .find(|(_, up)| up.saved.is_none() && up.kind == "tun")
                .map(|(n, _)| *n)
        });
        match (up, tunnel) {
            (true, None) => {
                let n = self.0.with(|model| {
                    let n = model.number();
                    let tunnel = Up {
                        saved: None,
                        id: "myvpn".to_owned(),
                        uuid: format!("5a7e0000-0000-4000-8000-{n:012x}"),
                        kind: "tun".to_owned(),
                        vpn: false,
                        state: active::ACTIVATED,
                        point: None,
                    };
                    model.active.insert(n, tunnel);
                    n
                });
                self.0.show_active(n).await;
            }
            (false, Some(n)) => self.0.take_down(n, names::active_reason::DEVICE_DISCONNECTED).await,
            _ => {}
        }
    }

    /// Activations held short of up, or let go; the Wi-Fi up already goes
    /// back on its way.
    async fn connecting(&self, on: bool) {
        let current = self.0.with(|model| {
            model.hold = on;
            let n = model.current?;
            (on && model.active.get(&n)?.state == active::ACTIVATED).then_some(n)
        });
        if let Some(n) = current {
            self.0.with(|model| {
                if let Some(up) = model.active.get_mut(&n) {
                    up.state = active::ACTIVATING;
                }
            });
            self.0
                .emit(
                    Object::Active(n),
                    Face::Active,
                    "StateChanged",
                    &(active::ACTIVATING, 0u32),
                )
                .await;
            self.0.changed(Object::Active(n), Face::Active, &["State"]).await;
            self.0.manager_changed().await;
            let hub = self.0.clone();
            std::thread::spawn(move || zbus::block_on(flow::finish(&hub, n)));
        }
    }

    /// The strength of the point the device is on, in percent.
    async fn strength(&self, value: u8) {
        if let Some(n) = self.current_point() {
            self.strength_of(n, value).await;
        }
    }

    /// `count` signals at once, as a scan sends about the points it sees.
    async fn burst(&self, count: u32) {
        let Some(n) = self.current_point() else {
            return;
        };
        for k in 0..count {
            self.strength_of(n, 60 + (k % 20) as u8).await;
        }
    }

    /// A new point in reach, protected as `security` says: open, wep, wpa,
    /// wpa2, wpa3 or enterprise.
    async fn add_point(&self, ssid: &str, strength: u8, security: &str) -> OwnedObjectPath {
        let (n, seen) = self.0.with(|model| {
            let n = model.number();
            model.points.insert(n, Point::new(n, ssid, strength, security));
            (n, model.wireless)
        });
        if seen {
            self.0.show_point(n).await;
        }
        OwnedObjectPath::try_from(Object::Point(n).path()).expect("a path")
    }

    /// Every point called `ssid` out of reach.
    async fn remove_point(&self, ssid: &str) -> Result<(), Fault> {
        let n = self.named(ssid)?;
        let seen = self.0.with(|model| {
            model.points.remove(&n);
            model.wireless
        });
        if seen {
            self.0.hide_point(n).await;
        }
        Ok(())
    }

    async fn point_strength(&self, ssid: &str, strength: u8) -> Result<(), Fault> {
        let n = self.named(ssid)?;
        self.strength_of(n, strength).await;
        Ok(())
    }

    /// The passphrase the network `ssid` takes; any other fails.
    fn password(&self, ssid: &str, psk: &str) {
        self.0
            .with(|model| model.passwords.insert(ssid.as_bytes().to_vec(), psk.to_owned()));
    }

    /// The next activation fails with the device's reason `reason`.
    fn fail_next(&self, reason: u32) {
        self.0.with(|model| model.fail_next = Some(reason));
    }

    /// The radio's hardware switch: off, Wi-Fi goes off with it.
    async fn hardware(&self, on: bool) {
        self.0.with(|model| model.hardware = on);
        if !on {
            flow::radio(&self.0, false).await;
        }
        self.0
            .changed(Object::Manager, Face::Manager, &["WirelessHardwareEnabled"])
            .await;
    }

    /// What was asked of the manager so far, a line each.
    fn calls(&self) -> Vec<String> {
        self.0.with(|model| model.calls.clone())
    }
}

fn main() -> zbus::Result<()> {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() == Some("agent") {
        return agent::run(args.collect());
    }
    zbus::block_on(async {
        let bus = Connection::system().await?;
        let hub: Hub = Arc::new(Nm {
            model: Mutex::new(model::Model::stand()),
            bus: bus.clone(),
        });
        let server = bus.object_server();
        server.at(Object::Manager.path(), faces::Manager(hub.clone())).await?;
        server
            .at(Object::Settings.path(), faces::SettingsFace(hub.clone()))
            .await?;
        server.at(Object::Agents.path(), faces::Agents(hub.clone())).await?;
        server.at(Object::Device.path(), faces::Device(hub.clone())).await?;
        server.at(Object::Device.path(), faces::Wireless(hub.clone())).await?;
        server.at(Object::Ip4(1).path(), faces::Ip4).await?;
        let (points, saved, up) = hub.with(|model| {
            (
                model.points.keys().copied().collect::<Vec<_>>(),
                model.saved.keys().copied().collect::<Vec<_>>(),
                model.active.keys().copied().collect::<Vec<_>>(),
            )
        });
        for n in points {
            server.at(Object::Point(n).path(), faces::Point(n, hub.clone())).await?;
        }
        for n in saved {
            server.at(Object::Saved(n).path(), faces::Saved(n, hub.clone())).await?;
        }
        for n in up {
            server
                .at(Object::Active(n).path(), faces::Active(n, hub.clone()))
                .await?;
        }
        server.at("/stand", Stand(hub)).await?;
        bus.request_name("org.freedesktop.NetworkManager").await?;
        std::future::pending::<()>().await;
        Ok(())
    })
}
