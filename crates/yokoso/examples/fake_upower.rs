//! UPower for the stand, on the bus it is given as the system's: a laptop's
//! battery, its charger, the display device that shows the battery as one,
//! and whatever other devices a test adds. At first the battery is at 70 %
//! and runs down, three and a half hours left.
//!
//! A test starts it in its `.before.sh`, so that the shell finds it there,
//! and waits for the name:
//!
//!   "$(dirname "$binary")/examples/fake_upower" >"$out/fake_upower.log" 2>&1 &
//!   others="${others:-} $!"
//!   busctl --system status org.freedesktop.UPower    (until it answers)
//!
//! then says what the battery is through `org.yokoso.Stand`, beside the
//! daemon's own interface:
//!
//!   upower() { busctl --system call org.freedesktop.UPower /org/freedesktop/UPower org.yokoso.Stand "$@"; }
//!   upower Set 'a{sv}' 2 Percentage d 40 State u 1
//!   upower SetDevice 'sa{sv}' mouse_dev_1 3 Type u 5 Model s 'zyxw mouse' Percentage d 55
//!   upower RemoveDevice s mouse_dev_1
//!   upower Calls
//!   upower Clear
//!
//! `Set` takes the battery's properties by their real names and types, any
//! number at once, and the daemon's own (OnBattery, LidIsClosed,
//! LidIsPresent); the display device follows the battery. What a call
//! doesn't name follows as UPower has it: with State, the charger's Online
//! and the daemon's OnBattery; with the charge, IconName and WarningLevel.
//! All that changed on an object goes out as one PropertiesChanged; what is
//! set to what it was sends nothing.
//!
//! `SetDevice` does the same to one device alone, by the last part of its
//! path, and adds it where there is none (DeviceAdded). `Calls` gives the
//! method calls taken so far, `Clear` forgets them.

mod stand_in;

use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use stand_in::{Calls, Props, changed, own};
use zbus::{Connection, ObjectServer, OwnedObjectPath, OwnedVariant, fdo, interface, object_server::SignalEmitter};

const NAME: &str = "org.freedesktop.UPower";
const ROOT: &str = "/org/freedesktop/UPower";
const DEVICE: &str = "org.freedesktop.UPower.Device";
/// The battery as one, the laptop's own that it follows, and the charger.
const DISPLAY: &str = "DisplayDevice";
const BATTERY: &str = "battery_BAT0";
const CHARGER: &str = "line_power_AC";

struct State {
    /// OnBattery, LidIsClosed, LidIsPresent.
    daemon: Props,
    /// By the last parts of their paths.
    devices: BTreeMap<String, Props>,
}

#[derive(Clone)]
struct Shared {
    state: Arc<Mutex<State>>,
    calls: Calls,
}

fn path(device: &str) -> OwnedObjectPath {
    OwnedObjectPath::try_from(format!("{ROOT}/devices/{device}")).expect("a path")
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// The icon UPower names for a battery so charged.
fn icon(percentage: f64, state: u32) -> String {
    let level = match percentage {
        p if p < 10.0 => "caution",
        p if p < 30.0 => "low",
        p if p < 60.0 => "good",
        _ => "full",
    };
    match state {
        1 | 5 => format!("battery-{level}-charging-symbolic"),
        2 | 6 => format!("battery-{level}-symbolic"),
        3 => "battery-empty-symbolic".to_owned(),
        4 => "battery-full-charged-symbolic".to_owned(),
        _ => "battery-missing-symbolic".to_owned(),
    }
}

/// How UPower warns of a battery so low, which it does only while it runs
/// down: 3 low, 4 critical, 5 about to act; 1 is no warning.
fn warning(percentage: f64, state: u32) -> u32 {
    match (state, percentage) {
        (2 | 6, p) if p <= 2.0 => 5,
        (2 | 6, p) if p <= 5.0 => 4,
        (2 | 6, p) if p <= 20.0 => 3,
        _ => 1,
    }
}

/// Puts `values` into `props`; gives back those that were not there so.
fn put(props: &mut Props, values: &Props) -> Props {
    let mut changed = Props::new();
    for (name, value) in values {
        if props.get(name) != Some(value) {
            props.insert(name, value.clone());
            changed.insert(name, value.clone());
        }
    }
    changed
}

/// `props` with `values` in place of what it had: each must be a property
/// it has, of the same type.
fn with(mut props: Props, values: Props) -> Props {
    for (name, value) in values {
        let kind = value.value_signature().to_string();
        let had = props.insert(name, value);
        assert!(
            had.is_some_and(|had| had.value_signature().to_string() == kind),
            "{name} is no property of type {kind}"
        );
    }
    props
}

impl State {
    /// Puts `values` on a device. On a battery the icon and the warning
    /// follow the charge, unless `values` say them; and the time the device
    /// was last read moves on. Gives back what changed.
    fn set(&mut self, device: &str, values: &Props) -> Props {
        let Some(props) = self.devices.get_mut(device) else {
            return Props::new();
        };
        let mut changed = put(props, values);
        if changed.is_empty() {
            return changed;
        }
        let read = |name: &str| props.get(name);
        if read("Type").and_then(|kind| u32::try_from(kind).ok()) == Some(2) {
            let percentage = read("Percentage").and_then(|p| f64::try_from(p).ok()).unwrap_or(0.0);
            let state = read("State").and_then(|state| u32::try_from(state).ok()).unwrap_or(0);
            let mut follows = Props::new();
            if !values.contains_key("IconName") {
                follows.insert("IconName", own(icon(percentage, state)));
            }
            if !values.contains_key("WarningLevel") {
                follows.insert("WarningLevel", own(warning(percentage, state)));
            }
            changed.extend(put(props, &follows));
        }
        changed.extend(put(props, &Props::from([("UpdateTime", own(now()))])));
        changed
    }
}

struct Root(Shared);

impl Root {
    fn read(&self, property: &str) -> bool {
        let state = self.0.state.lock().unwrap();
        state.daemon.get(property).and_then(|value| bool::try_from(value).ok()) == Some(true)
    }
}

#[interface(name = "org.freedesktop.UPower")]
impl Root {
    /// Every device but the display device, as UPower lists them.
    fn enumerate_devices(&self) -> Vec<OwnedObjectPath> {
        self.0.calls.note("EnumerateDevices");
        let state = self.0.state.lock().unwrap();
        let listed = state.devices.keys().filter(|device| *device != DISPLAY);
        listed.map(|device| path(device)).collect()
    }

    fn get_display_device(&self) -> OwnedObjectPath {
        self.0.calls.note("GetDisplayDevice");
        path(DISPLAY)
    }

    fn get_critical_action(&self) -> &str {
        self.0.calls.note("GetCriticalAction");
        "PowerOff"
    }

    #[zbus(property)]
    fn daemon_version(&self) -> &str {
        "1.91.5"
    }

    #[zbus(property)]
    fn on_battery(&self) -> bool {
        self.read("OnBattery")
    }

    #[zbus(property)]
    fn lid_is_closed(&self) -> bool {
        self.read("LidIsClosed")
    }

    #[zbus(property)]
    fn lid_is_present(&self) -> bool {
        self.read("LidIsPresent")
    }

    #[zbus(signal)]
    async fn device_added(emitter: &SignalEmitter<'_>, device: OwnedObjectPath) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn device_removed(emitter: &SignalEmitter<'_>, device: OwnedObjectPath) -> zbus::Result<()>;
}

/// A device, at /org/freedesktop/UPower/devices/<name>.
struct Device {
    name: String,
    shared: Shared,
}

impl Device {
    fn read<T: TryFrom<OwnedVariant>>(&self, property: &str) -> fdo::Result<T> {
        let state = self.shared.state.lock().unwrap();
        let kept = state.devices.get(&self.name).and_then(|props| props.get(property));
        let value = kept.ok_or_else(|| fdo::Error::UnknownObject(format!("no device {}", self.name)))?;
        T::try_from(value.clone()).map_err(|_| fdo::Error::Failed(format!("{property} is kept as another type")))
    }
}

/// The device's interface from its properties, by their real names and
/// types: each read from what is kept for the device, and all of them at
/// nothing in a blank one.
macro_rules! device {
    ($($get:ident $name:literal $type:tt,)*) => {
        fn blank() -> Props {
            Props::from([$(($name, own(<$type>::default()))),*])
        }

        #[interface(name = "org.freedesktop.UPower.Device")]
        impl Device {
            $(
                #[zbus(property, name = $name)]
                fn $get(&self) -> fdo::Result<$type> {
                    self.read($name)
                }
            )*

            /// To read the hardware again: here there is none.
            fn refresh(&self) {
                self.shared.calls.note(format!("Refresh {}", self.name));
            }
        }
    };
}

device! {
    native_path "NativePath" String,
    vendor "Vendor" String,
    model "Model" String,
    serial "Serial" String,
    update_time "UpdateTime" u64,
    kind "Type" u32,
    power_supply "PowerSupply" bool,
    has_history "HasHistory" bool,
    has_statistics "HasStatistics" bool,
    online "Online" bool,
    energy "Energy" f64,
    energy_empty "EnergyEmpty" f64,
    energy_full "EnergyFull" f64,
    energy_full_design "EnergyFullDesign" f64,
    energy_rate "EnergyRate" f64,
    voltage "Voltage" f64,
    charge_cycles "ChargeCycles" i32,
    time_to_empty "TimeToEmpty" i64,
    time_to_full "TimeToFull" i64,
    percentage "Percentage" f64,
    temperature "Temperature" f64,
    is_present "IsPresent" bool,
    state "State" u32,
    is_rechargeable "IsRechargeable" bool,
    capacity "Capacity" f64,
    technology "Technology" u32,
    warning_level "WarningLevel" u32,
    battery_level "BatteryLevel" u32,
    icon_name "IconName" String,
}

/// A device as a test adds it, before what the test says of it: there, and
/// warning of nothing.
fn added() -> Props {
    let first = [
        ("IsPresent", own(true)),
        ("WarningLevel", own(1u32)),
        ("BatteryLevel", own(1u32)),
        ("UpdateTime", own(now())),
    ];
    with(blank(), Props::from(first))
}

/// The laptop's battery as it is at first.
fn battery() -> Props {
    let first = [
        ("Type", own(2u32)),
        ("PowerSupply", own(true)),
        ("IsRechargeable", own(true)),
        ("State", own(2u32)),
        ("Percentage", own(70.0)),
        ("Energy", own(42.0)),
        ("EnergyFull", own(60.0)),
        ("EnergyFullDesign", own(62.0)),
        ("EnergyRate", own(12.0)),
        ("Voltage", own(15.2)),
        ("TimeToEmpty", own(12600i64)),
        ("Capacity", own(96.8)),
        ("Technology", own(1u32)),
        ("IconName", own(icon(70.0, 2))),
    ];
    with(added(), Props::from(first))
}

/// What a test gave, the daemon's own apart from a device's, under the
/// properties' own names. A name there is none of, or a type that is not
/// the property's, is a slip in the test, and refused.
fn sorted(daemon: &Props, values: HashMap<String, OwnedVariant>) -> fdo::Result<(Props, Props)> {
    let device = blank();
    let (mut of_daemon, mut of_device) = (Props::new(), Props::new());
    for (name, value) in values {
        let (known, into) = match (daemon.get_key_value(name.as_str()), device.get_key_value(name.as_str())) {
            (Some(known), _) => (known, &mut of_daemon),
            (_, Some(known)) => (known, &mut of_device),
            _ => return Err(fdo::Error::InvalidArgs(format!("there is no property {name}"))),
        };
        let (kind, given) = (
            known.1.value_signature().to_string(),
            value.value_signature().to_string(),
        );
        if kind != given {
            return Err(fdo::Error::InvalidArgs(format!(
                "{name} is of type {kind}, not {given}"
            )));
        }
        into.insert(*known.0, value);
    }
    Ok((of_daemon, of_device))
}

/// What changed on an object, on stdout, in the order of the names.
fn say(object: &str, changed: &Props) {
    if changed.is_empty() {
        return;
    }
    let mut said: Vec<String> = changed
        .iter()
        .map(|(name, value)| format!("{name} {}", **value))
        .collect();
    said.sort();
    println!("{object}: {}", said.join(", "));
}

/// What a test sets and reads back.
struct Stand(Shared);

#[interface(name = "org.yokoso.Stand")]
impl Stand {
    /// The battery's properties, and the daemon's own.
    async fn set(
        &self,
        values: HashMap<String, OwnedVariant>,
        #[zbus(connection)] bus: &Connection,
    ) -> fdo::Result<()> {
        let (devices, daemon) = {
            let mut state = self.0.state.lock().unwrap();
            let (mut daemon, battery) = sorted(&state.daemon, values)?;
            let mut devices = Vec::new();
            for device in [BATTERY, DISPLAY] {
                devices.push((device, state.set(device, &battery)));
            }
            // The charger is in unless the battery runs down, and the daemon
            // says which, where the test doesn't.
            if let Some(charge) = battery.get("State").and_then(|state| u32::try_from(state).ok()) {
                let online = !matches!(charge, 2 | 3 | 6);
                devices.push((CHARGER, state.set(CHARGER, &Props::from([("Online", own(online))]))));
                daemon.entry("OnBattery").or_insert_with(|| own(!online));
            }
            (devices, put(&mut state.daemon, &daemon))
        };
        for (device, props) in &devices {
            say(device, props);
            changed(bus, path(device).as_str(), DEVICE, props).await;
        }
        say("the daemon", &daemon);
        changed(bus, ROOT, NAME, &daemon).await;
        Ok(())
    }

    /// One device's properties; a device there is none of yet is added.
    async fn set_device(
        &self,
        device: String,
        values: HashMap<String, OwnedVariant>,
        #[zbus(connection)] bus: &Connection,
        #[zbus(object_server)] server: &ObjectServer,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        if device.is_empty() || !device.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err(fdo::Error::InvalidArgs(format!("{device:?} can't end a path")));
        }
        let (new, props) = {
            let mut state = self.0.state.lock().unwrap();
            let (daemon, values) = sorted(&state.daemon, values)?;
            if !daemon.is_empty() {
                return Err(fdo::Error::InvalidArgs("the daemon's own are set by Set".to_owned()));
            }
            let new = !state.devices.contains_key(&device);
            if new {
                state.devices.insert(device.clone(), added());
            }
            (new, state.set(&device, &values))
        };
        if new {
            let object = Device {
                name: device.clone(),
                shared: self.0.clone(),
            };
            server.at(path(&device), object).await?;
            println!("{device}: added");
            Root::device_added(&emitter, path(&device)).await?;
        } else {
            say(&device, &props);
            changed(bus, path(&device).as_str(), DEVICE, &props).await;
        }
        Ok(())
    }

    /// Takes a device away; the display device stays, as UPower's does.
    async fn remove_device(
        &self,
        device: String,
        #[zbus(object_server)] server: &ObjectServer,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        if device == DISPLAY || self.0.state.lock().unwrap().devices.remove(&device).is_none() {
            return Err(fdo::Error::InvalidArgs(format!("no device {device} to take away")));
        }
        server.remove::<Device, _>(path(&device)).await?;
        println!("{device}: removed");
        Root::device_removed(&emitter, path(&device)).await?;
        Ok(())
    }

    /// The method calls taken so far, the oldest first.
    fn calls(&self) -> Vec<String> {
        self.0.calls.list()
    }

    fn clear(&self) {
        self.0.calls.clear();
    }
}

fn main() -> zbus::Result<()> {
    zbus::block_on(async {
        let laptop = [
            ("NativePath", own("BAT0")),
            ("Vendor", own("Stand")),
            ("Model", own("Stand battery")),
            ("Serial", own("0001")),
            ("ChargeCycles", own(120i32)),
        ];
        let charger = [
            ("Type", own(1u32)),
            ("NativePath", own("AC")),
            ("PowerSupply", own(true)),
            ("IsPresent", own(false)),
            ("IconName", own("ac-adapter-symbolic")),
        ];
        let devices = [
            (DISPLAY.to_owned(), battery()),
            (BATTERY.to_owned(), with(battery(), Props::from(laptop))),
            (CHARGER.to_owned(), with(added(), Props::from(charger))),
        ];
        let daemon = [
            ("OnBattery", own(true)),
            ("LidIsClosed", own(false)),
            ("LidIsPresent", own(true)),
        ];
        let shared = Shared {
            state: Arc::new(Mutex::new(State {
                daemon: Props::from(daemon),
                devices: BTreeMap::from(devices),
            })),
            calls: Calls::default(),
        };
        let bus = stand_in::bus().await?;
        let server = bus.object_server();
        server.at(ROOT, Root(shared.clone())).await?;
        server.at(ROOT, Stand(shared.clone())).await?;
        for name in [DISPLAY, BATTERY, CHARGER] {
            let device = Device {
                name: name.to_owned(),
                shared: shared.clone(),
            };
            server.at(path(name), device).await?;
        }
        stand_in::serve(&bus, &[NAME]).await
    })
}
