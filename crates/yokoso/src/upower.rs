//! UPower: the battery as one, its DisplayDevice, from the system bus. Read
//! once, then again on each change it signals; nothing is asked on a timer.

use std::time::Duration;

use futures_util::{FutureExt, StreamExt, stream::select};
use zbus::{Connection, MatchRule, MessageStream, OwnedObjectPath, Proxy};

const UPOWER: &str = "org.freedesktop.UPower";
const DISPLAY: &str = "/org/freedesktop/UPower/devices/DisplayDevice";
const DEVICE: &str = "org.freedesktop.UPower.Device";

/// How the battery is charging, as UPower numbers it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Charge {
    #[default]
    Unknown,
    Charging,
    Discharging,
    Empty,
    Full,
    /// Plugged in, held where it is.
    Holding,
}

impl Charge {
    fn from_upower(state: u32) -> Self {
        match state {
            1 => Self::Charging,
            2 | 6 => Self::Discharging,
            3 => Self::Empty,
            4 => Self::Full,
            5 => Self::Holding,
            _ => Self::Unknown,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Battery {
    pub percentage: f64,
    pub charge: Charge,
    /// Seconds; 0 while UPower doesn't know.
    pub to_empty: i64,
    pub to_full: i64,
    /// Watts, in or out.
    pub rate: f64,
    pub wear: Wear,
}

/// What age has made of a battery, as the battery itself says: the display
/// device, every battery as one, says none of it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wear {
    /// What it holds when full, of what it held new, in percent; 0 while
    /// that isn't known.
    pub capacity: f64,
    /// The times it has been charged all the way; 0 while that isn't known.
    pub cycles: i32,
}

/// What UPower says: a battery, none, or nothing at all.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Power {
    #[default]
    Unknown,
    Battery(Battery),
    NoBattery,
}

/// A share of a hundred, of what a battery holds full and what it held new;
/// 0 where either isn't known.
pub fn capacity(full: f64, design: f64) -> f64 {
    if full > 0.0 && design > 0.0 {
        (full / design * 100.0).min(100.0)
    } else {
        0.0
    }
}

async fn wear_of(device: &Proxy<'_>) -> Wear {
    let mut capacity: f64 = device.get_property("Capacity").await.unwrap_or(0.0);
    if capacity <= 0.0 {
        let full: f64 = device.get_property("EnergyFull").await.unwrap_or(0.0);
        let design: f64 = device.get_property("EnergyFullDesign").await.unwrap_or(0.0);
        capacity = self::capacity(full, design);
    }
    let cycles: i32 = device.get_property("ChargeCycles").await.unwrap_or(0);
    Wear {
        capacity,
        cycles: cycles.max(0),
    }
}

/// The wear of the first battery that feeds the machine; of the display
/// device where the batteries can't be listed.
async fn wear(bus: &Connection, display: &Proxy<'_>) -> Wear {
    let listed: zbus::Result<Vec<OwnedObjectPath>> = async {
        let upower = Proxy::new(bus, UPOWER, "/org/freedesktop/UPower", UPOWER).await?;
        upower.call("EnumerateDevices", &()).await
    }
    .await;
    for path in listed.unwrap_or_default() {
        let Ok(device) = Proxy::new(bus, UPOWER, path, DEVICE).await else {
            continue;
        };
        let kind: u32 = device.get_property("Type").await.unwrap_or(0);
        let supplies: bool = device.get_property("PowerSupply").await.unwrap_or(false);
        if kind == 2 && supplies {
            return wear_of(&device).await;
        }
    }
    wear_of(display).await
}

async fn read(device: &Proxy<'_>, wear: Wear) -> zbus::Result<Power> {
    let present: bool = device.get_property("IsPresent").await?;
    let kind: u32 = device.get_property("Type").await?;
    if !present || kind != 2 {
        return Ok(Power::NoBattery);
    }
    Ok(Power::Battery(Battery {
        percentage: device.get_property("Percentage").await?,
        charge: Charge::from_upower(device.get_property("State").await?),
        to_empty: device.get_property("TimeToEmpty").await?,
        to_full: device.get_property("TimeToFull").await?,
        rate: device.get_property("EnergyRate").await?,
        wear,
    }))
}

async fn watch(send: &impl Fn(Power) -> bool) -> zbus::Result<()> {
    // Signals on a connection of their own, as the network's: a burst of them
    // can't hold back the replies.
    let listening = Connection::system().await?;
    let bus = Connection::system().await?;
    let device = Proxy::new(&bus, UPOWER, DISPLAY, DEVICE).await?;
    let changed = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.DBus.Properties")
        .member("PropertiesChanged")
        .path(DISPLAY)
        .build()?;
    // UPower coming or going: what it said is no longer known.
    let owner = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender("org.freedesktop.DBus")
        .member("NameOwnerChanged")
        .arg(0, UPOWER)
        .build()?;
    let mut changes = select(
        MessageStream::for_match_rule(changed, &listening, None).await?,
        MessageStream::for_match_rule(owner, &listening, None).await?,
    );
    let owner_changed = |wake: &zbus::Result<zbus::Message>| {
        let member = wake
            .as_ref()
            .ok()
            .and_then(|message| message.header().member().cloned());
        member.is_some_and(|member| member == "NameOwnerChanged")
    };
    // Read once: it changes over months.
    let wear = wear(&bus, &device).await;
    if !send(read(&device, wear).await?) {
        return Ok(());
    }
    while let Some(wake) = changes.next().await {
        // A burst is read once.
        let mut moved = owner_changed(&wake);
        while let Some(Some(wake)) = changes.next().now_or_never() {
            moved |= owner_changed(&wake);
        }
        // What the one gone said is kept on the proxy: begin anew.
        if moved {
            break;
        }
        if !send(read(&device, wear).await?) {
            return Ok(());
        }
    }
    Err(zbus::Error::Failure("UPower went away".into()))
}

/// Watches the battery on a thread of its own. Without UPower it says it
/// doesn't know, and tries again a while later.
pub fn listen(send: impl Fn(Power) -> bool + Send + 'static) {
    let spawned = std::thread::Builder::new().name("upower".into()).spawn(move || {
        let mut said = false;
        loop {
            if let Err(error) = zbus::block_on(watch(&send)) {
                if !said {
                    tracing::warn!(%error, "no battery from UPower");
                    said = true;
                }
                if !send(Power::Unknown) {
                    return;
                }
            } else {
                return;
            }
            std::thread::sleep(Duration::from_secs(5));
        }
    });
    if let Err(error) = spawned {
        tracing::warn!(%error, "no thread for UPower");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capacity_is_what_it_holds_of_what_it_held_new() {
        assert_eq!(capacity(45.0, 50.0), 90.0);
        // A battery that holds more than its label says is whole, not more.
        assert_eq!(capacity(52.0, 50.0), 100.0);
        assert_eq!(capacity(0.0, 50.0), 0.0);
        assert_eq!(capacity(45.0, 0.0), 0.0);
    }
}
