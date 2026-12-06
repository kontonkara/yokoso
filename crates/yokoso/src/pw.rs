//! PipeWire: the default output's volume, and what records. Read from
//! `pw-dump --monitor`, part of PipeWire itself, which says each change as it
//! happens; set through `wpctl`, so WirePlumber's routes are kept. Nothing is
//! asked on a timer.
//!
//! `YOKOSO_PW_DUMP` and `YOKOSO_WPCTL` name other programs in their place:
//! the stand's, which never touch a real PipeWire.

use std::{
    collections::HashMap,
    io::BufReader,
    process::{Command, Stdio},
    time::Duration,
};

use serde_json::Value;

pub mod mixer;

/// The default output, as PipeWire has it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Output {
    pub name: String,
    /// What it is called for people.
    pub description: String,
    /// 1 is 100%; louder past it.
    pub volume: f32,
    pub muted: bool,
}

/// What PipeWire says: its output, or that it isn't there.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Sound {
    #[default]
    Unknown,
    /// No output at all: nothing to play to.
    Silent,
    Out(Output),
}

/// Something that records, by who.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Use {
    /// An app recording sound.
    Microphone(String),
    /// A camera that runs, by its name.
    Camera(String),
}

/// One selectable PipeWire audio card profile (e.g. A2DP Sink, HFP/HSP, Off).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardProfile {
    pub index: u32,
    pub name: String,
    pub description: String,
}

impl CardProfile {
    /// Concise button label for compact UI chips (full description stays in tooltip).
    pub fn short_label(&self) -> String {
        if self.name == "off" {
            return "Off".into();
        }
        if let Some(rest) = self.name.strip_prefix("a2dp-sink") {
            let codec = rest.trim_start_matches('-');
            if codec.is_empty() {
                return "A2DP".into();
            }
            let pretty = match codec {
                "sbc" => "SBC",
                "sbc_xq" => "SBC-XQ",
                "aac" => "AAC",
                "ldac" => "LDAC",
                "aptx" => "aptX",
                "aptx_hd" => "aptX HD",
                "aptx_ll" => "aptX LL",
                "opus_g" | "opus_05" => "Opus",
                other => other,
            };
            return format!("A2DP ({pretty})");
        }
        if let Some(rest) = self.name.strip_prefix("headset-head-unit") {
            let codec = rest.trim_start_matches('-');
            if codec.is_empty() {
                return "HFP / Mic".into();
            }
            let pretty = match codec {
                "msbc" => "mSBC",
                "cvsd" => "CVSD",
                "lc3" => "LC3",
                other => other,
            };
            return format!("HFP ({pretty})");
        }
        if self.name.starts_with("bap-") {
            return "LE Audio".into();
        }
        if !self.description.is_empty() {
            self.description.clone()
        } else {
            self.name.clone()
        }
    }
}

/// A PipeWire Bluetooth audio card matched to a BlueZ device by MAC address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BtCard {
    /// PipeWire object ID passed to `wpctl set-profile <id> <index>`.
    pub id: u64,
    /// Uppercase colon-separated Bluetooth MAC address (`AA:BB:CC:DD:EE:FF`).
    pub address: String,
    /// Currently active profile index.
    pub active: Option<u32>,
    /// Available profiles in display order.
    pub profiles: Vec<CardProfile>,
}

/// All PipeWire says that the bar shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Heard {
    pub sound: Sound,
    pub using: Vec<Use>,
    /// The default input, the microphone: whether it is muted.
    pub mic: Sound,
    /// Every device and every application playing or recording.
    pub mix: mixer::Mix,
    /// Bluetooth audio cards with selectable PipeWire profiles (A2DP / HFP-HSP).
    pub bt_cards: Vec<BtCard>,
}

/// Everything `pw-dump` has said so far, by object.
#[derive(Default)]
pub struct Dump {
    objects: HashMap<u64, Value>,
    /// The default metadata: its keys and their values.
    defaults: HashMap<String, Value>,
}

impl Dump {
    /// Takes in one of its batches: objects new or changed, and gone ones
    /// as their id with no info.
    pub fn take(&mut self, batch: Vec<Value>) {
        for object in batch {
            let Some(id) = object.get("id").and_then(Value::as_u64) else {
                continue;
            };
            if object.get("info").is_some_and(Value::is_null) && object.get("metadata").is_none() {
                self.objects.remove(&id);
                continue;
            }
            let default_metadata = object.get("type").and_then(Value::as_str) == Some("PipeWire:Interface:Metadata")
                && object.pointer("/props/metadata.name").and_then(Value::as_str) == Some("default");
            if default_metadata && let Some(entries) = object.get("metadata").and_then(Value::as_array) {
                for entry in entries {
                    let Some(key) = entry.get("key").and_then(Value::as_str) else {
                        continue;
                    };
                    match entry.get("value") {
                        Some(Value::Null) | None => {
                            self.defaults.remove(key);
                        }
                        Some(value) => {
                            self.defaults.insert(key.to_owned(), value.clone());
                        }
                    }
                }
            }
            self.objects.insert(id, object);
        }
    }

    fn nodes(&self) -> impl Iterator<Item = &Value> {
        self.objects
            .values()
            .filter(|object| object.get("type").and_then(Value::as_str) == Some("PipeWire:Interface:Node"))
    }

    /// What records now: an app's stream from a microphone, by the app's
    /// name; a camera that runs. Level meters, which only listen to an
    /// output, are not recording.
    pub fn using(&self) -> Vec<Use> {
        let prop = |node: &Value, key: &str| {
            node.pointer(&format!("/info/props/{}", key.replace('/', "~1")))
                .and_then(Value::as_str)
                .map(str::to_owned)
        };
        let running = |node: &&Value| node.pointer("/info/state").and_then(Value::as_str) == Some("running");
        let mut using = Vec::new();
        for node in self.nodes().filter(running) {
            let class = prop(node, "media.class").unwrap_or_default();
            let monitor = node
                .pointer("/info/props/stream.monitor")
                .is_some_and(|value| value == &Value::Bool(true) || value == "true");
            if class == "Stream/Input/Audio" && !monitor {
                let app = prop(node, "application.name")
                    .or_else(|| prop(node, "application.process.binary"))
                    .or_else(|| prop(node, "node.name"))
                    .unwrap_or_default();
                using.push(Use::Microphone(app));
            } else if class == "Video/Source"
                && matches!(prop(node, "device.api").as_deref(), Some("v4l2" | "libcamera"))
            {
                using.push(Use::Camera(prop(node, "node.description").unwrap_or_default()));
            }
        }
        using.sort();
        using.dedup();
        using
    }

    /// The default output now.
    pub fn sound(&self) -> Sound {
        self.default_of("Audio/Sink", "default.audio.sink")
    }

    /// The default input now: the microphone.
    pub fn mic(&self) -> Sound {
        self.default_of("Audio/Source", "default.audio.source")
    }

    /// Bluetooth audio cards and their available PipeWire profiles.
    pub fn bt_cards(&self) -> Vec<BtCard> {
        let mut cards = Vec::new();
        for object in self.objects.values() {
            if object.get("type").and_then(Value::as_str) != Some("PipeWire:Interface:Device") {
                continue;
            }
            let Some(id) = object.get("id").and_then(Value::as_u64) else {
                continue;
            };
            let Some(props) = object.pointer("/info/props") else {
                continue;
            };
            let Some(address) = bt_card_address(props) else {
                continue;
            };
            let active = object
                .pointer("/info/params/Profile/0/index")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok());
            let mut profiles: Vec<(u8, u64, CardProfile)> = object
                .pointer("/info/params/EnumProfile")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|entry| {
                    if entry.get("available").and_then(Value::as_str) == Some("no") {
                        return None;
                    }
                    let index = u32::try_from(entry.get("index")?.as_u64()?).ok()?;
                    let name = entry.get("name").and_then(Value::as_str)?.to_owned();
                    let description = entry
                        .get("description")
                        .and_then(Value::as_str)
                        .unwrap_or(&name)
                        .to_owned();
                    let priority = entry.get("priority").and_then(Value::as_u64).unwrap_or(0);
                    let group = if name.starts_with("a2dp-sink") {
                        0
                    } else if name.starts_with("bap-") {
                        1
                    } else if name.starts_with("headset-head-unit") {
                        2
                    } else if name == "off" {
                        4
                    } else {
                        3
                    };
                    Some((
                        group,
                        priority,
                        CardProfile {
                            index,
                            name,
                            description,
                        },
                    ))
                })
                .collect();
            profiles.sort_by(|a, b| {
                a.0.cmp(&b.0)
                    .then_with(|| b.1.cmp(&a.1))
                    .then_with(|| a.2.index.cmp(&b.2.index))
            });
            cards.push(BtCard {
                id,
                address,
                active,
                profiles: profiles.into_iter().map(|(_, _, p)| p).collect(),
            });
        }
        cards.sort_by(|a, b| (&a.address, a.id).cmp(&(&b.address, b.id)));
        cards
    }

    /// The default node of `class`, as metadata `key` names it, else the
    /// first there is.
    fn default_of(&self, class: &str, key: &str) -> Sound {
        let sinks: Vec<&Value> = self
            .nodes()
            .filter(|node| node.pointer("/info/props/media.class").and_then(Value::as_str) == Some(class))
            .collect();
        let wanted = self
            .defaults
            .get(key)
            .and_then(|value| value.get("name"))
            .and_then(Value::as_str);
        fn name_of<'a>(node: &&'a Value) -> Option<&'a str> {
            node.pointer("/info/props/node.name").and_then(Value::as_str)
        }
        let Some(sink) = sinks.iter().find(|node| name_of(node) == wanted).or(sinks.first()) else {
            return Sound::Silent;
        };
        let props = sink.pointer("/info/params/Props/0");
        let volumes: Vec<f32> = props
            .and_then(|props| props.get("channelVolumes"))
            .and_then(Value::as_array)
            .map(|all| all.iter().filter_map(Value::as_f64).map(|v| v as f32).collect())
            .unwrap_or_default();
        // As people hear it: the cube root of the linear factor, as wpctl
        // shows it.
        let volume = volumes.iter().copied().fold(0.0f32, f32::max).cbrt();
        let muted = props
            .and_then(|props| props.get("mute"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        Sound::Out(Output {
            name: name_of(sink).unwrap_or_default().to_owned(),
            description: sink
                .pointer("/info/props/node.description")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            volume: (volume * 100.0).round() / 100.0,
            muted,
        })
    }
}

fn program(variable: &str, default: &str) -> String {
    std::env::var(variable)
        .ok()
        .filter(|path| !path.is_empty())
        .unwrap_or_else(|| default.to_owned())
}

/// Watches PipeWire on a thread of its own. When `pw-dump` ends or isn't
/// there, it says it doesn't know, and starts it again a while later.
pub fn listen(send: impl Fn(Heard) -> bool + Send + 'static) {
    let spawned = std::thread::Builder::new().name("pipewire".into()).spawn(move || {
        let mut said = false;
        loop {
            let child = Command::new(program("YOKOSO_PW_DUMP", "pw-dump"))
                .args(["--monitor", "--no-colors"])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn();
            match child {
                Ok(mut child) => {
                    let mut dump = Dump::default();
                    let mut last = None;
                    if let Some(out) = child.stdout.take() {
                        let batches =
                            serde_json::Deserializer::from_reader(BufReader::new(out)).into_iter::<Vec<Value>>();
                        for batch in batches {
                            let Ok(batch) = batch else { break };
                            dump.take(batch);
                            let sound = Heard {
                                sound: dump.sound(),
                                using: dump.using(),
                                mic: dump.mic(),
                                mix: dump.mix(),
                                bt_cards: dump.bt_cards(),
                            };
                            if last.as_ref() != Some(&sound) {
                                if !send(sound.clone()) {
                                    let _ = child.kill();
                                    let _ = child.wait();
                                    return;
                                }
                                last = Some(sound);
                            }
                        }
                    }
                    let _ = child.kill();
                    let _ = child.wait();
                }
                Err(error) if !said => {
                    tracing::warn!(%error, "no pw-dump: no sound");
                    said = true;
                }
                Err(_) => {}
            }
            if !send(Heard::default()) {
                return;
            }
            std::thread::sleep(Duration::from_secs(5));
        }
    });
    if let Err(error) = spawned {
        tracing::warn!(%error, "no thread for PipeWire");
    }
}

/// Runs `wpctl` with `args`, not waiting on it.
fn wpctl(args: Vec<String>) {
    let _ = std::thread::Builder::new().name("wpctl".into()).spawn(move || {
        match Command::new(program("YOKOSO_WPCTL", "wpctl"))
            .args(&args)
            .stdin(Stdio::null())
            .status()
        {
            Ok(status) if !status.success() => tracing::warn!(?args, %status, "wpctl refused"),
            Ok(_) => {}
            Err(error) => tracing::warn!(%error, "no wpctl"),
        }
    });
}

/// The default output `percent` louder, or quieter for less than none, up
/// to `max` percent.
pub fn change_volume(percent: f32, max: f32) {
    let sign = if percent >= 0.0 { "+" } else { "-" };
    wpctl(vec![
        "set-volume".into(),
        "-l".into(),
        format!("{:.2}", max / 100.0),
        "@DEFAULT_AUDIO_SINK@".into(),
        format!("{}%{sign}", percent.abs().round()),
    ]);
}

/// The default output at `percent` of full, up to `max` percent.
pub fn set_volume(percent: f32, max: f32) {
    wpctl(vec![
        "set-volume".into(),
        "-l".into(),
        format!("{:.2}", max / 100.0),
        "@DEFAULT_AUDIO_SINK@".into(),
        format!("{:.0}%", percent.clamp(0.0, max.max(0.0)).round()),
    ]);
}

/// The default output muted, or heard again.
pub fn toggle_mute() {
    wpctl(vec!["set-mute".into(), "@DEFAULT_AUDIO_SINK@".into(), "toggle".into()]);
}

/// The microphone muted, or heard again.
pub fn toggle_mic() {
    wpctl(vec![
        "set-mute".into(),
        "@DEFAULT_AUDIO_SOURCE@".into(),
        "toggle".into(),
    ]);
}

/// Extracts a normalized uppercase MAC address (`AA:BB:CC:DD:EE:FF`) from a
/// PipeWire Bluetooth device's properties, or `None` for non-Bluetooth cards.
pub fn bt_card_address(props: &Value) -> Option<String> {
    let api = props.get("device.api").and_then(Value::as_str);
    let bus = props.get("device.bus").and_then(Value::as_str);
    let name = props.get("device.name").and_then(Value::as_str);
    let is_bt = api == Some("bluez5") || bus == Some("bluetooth") || name.is_some_and(|n| n.starts_with("bluez_card."));
    if !is_bt {
        return None;
    }
    if let Some(addr) = props.get("api.bluez5.address").and_then(Value::as_str)
        && let Some(mac) = normalize_mac(addr)
    {
        return Some(mac);
    }
    let suffix = name?.strip_prefix("bluez_card.")?;
    let head = suffix.split('.').next().unwrap_or(suffix);
    normalize_mac(&head.replace('_', ":"))
}

fn normalize_mac(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let parts: Vec<&str> = trimmed.split(':').collect();
    if parts.len() != 6
        || !parts
            .iter()
            .all(|p| p.len() == 2 && p.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return None;
    }
    Some(trimmed.to_ascii_uppercase())
}

/// Switches a PipeWire device (such as a Bluetooth audio card) to `profile_index`.
pub fn set_profile(device_id: u64, profile_index: u32) {
    wpctl(vec![
        "set-profile".into(),
        device_id.to_string(),
        profile_index.to_string(),
    ]);
}

/// The microphone `percent` louder, or quieter for less than none, up to
/// its full level.
pub fn change_mic(percent: f32) {
    let sign = if percent >= 0.0 { "+" } else { "-" };
    wpctl(vec![
        "set-volume".into(),
        "-l".into(),
        "1.0".into(),
        "@DEFAULT_AUDIO_SOURCE@".into(),
        format!("{}%{sign}", percent.abs().round()),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sink(id: u64, name: &str, linear: f64, mute: bool) -> Value {
        json!({
            "id": id,
            "type": "PipeWire:Interface:Node",
            "info": {
                "props": { "media.class": "Audio/Sink", "node.name": name, "node.description": format!("{name} out") },
                "params": { "Props": [ { "channelVolumes": [linear, linear], "mute": mute }, {} ] }
            }
        })
    }

    fn default_sink(name: &str) -> Value {
        json!({
            "id": 40,
            "type": "PipeWire:Interface:Metadata",
            "props": { "metadata.name": "default" },
            "metadata": [ { "subject": 0, "key": "default.audio.sink", "type": "Spa:String:JSON", "value": { "name": name } } ]
        })
    }

    #[test]
    fn what_records_is_an_app_on_a_microphone_or_a_running_camera() {
        let node = |id: u64, props: Value, state: &str| json!({ "id": id, "type": "PipeWire:Interface:Node", "info": { "state": state, "props": props } });
        let mut dump = Dump::default();
        dump.take(vec![
            node(
                1,
                json!({ "media.class": "Stream/Input/Audio", "application.name": "Telegram" }),
                "running",
            ),
            // A level meter only listens to an output.
            node(
                2,
                json!({ "media.class": "Stream/Input/Audio", "application.name": "Mixer", "stream.monitor": true }),
                "running",
            ),
            // One that waits isn't recording.
            node(
                3,
                json!({ "media.class": "Stream/Input/Audio", "application.name": "Idle" }),
                "idle",
            ),
            node(
                4,
                json!({ "media.class": "Video/Source", "device.api": "v4l2", "node.description": "Webcam" }),
                "running",
            ),
            node(
                5,
                json!({ "media.class": "Video/Source", "device.api": "v4l2", "node.description": "Other" }),
                "suspended",
            ),
        ]);
        assert_eq!(
            dump.using(),
            vec![Use::Microphone("Telegram".into()), Use::Camera("Webcam".into())]
        );
        dump.take(vec![json!({ "id": 1, "info": null })]);
        assert_eq!(dump.using(), vec![Use::Camera("Webcam".into())]);
    }

    #[test]
    fn the_default_output_is_heard_as_wpctl_says_it() {
        let mut dump = Dump::default();
        assert_eq!(dump.sound(), Sound::Silent);
        dump.take(vec![
            sink(65, "speakers", 0.125, false),
            sink(70, "phones", 1.0, false),
            default_sink("speakers"),
        ]);
        let Sound::Out(out) = dump.sound() else { panic!() };
        assert_eq!((out.name.as_str(), out.volume, out.muted), ("speakers", 0.5, false));
        assert_eq!(out.description, "speakers out");
        // Muted and louder, then the default moves to the headphones.
        dump.take(vec![sink(65, "speakers", 1.728, true)]);
        assert!(matches!(
            dump.sound(),
            Sound::Out(Output {
                volume: 1.2,
                muted: true,
                ..
            })
        ));
        dump.take(vec![default_sink("phones")]);
        assert!(matches!(dump.sound(), Sound::Out(Output { volume: 1.0, .. })));
        // The headphones gone: whatever is left.
        dump.take(vec![json!({ "id": 70, "info": null })]);
        let Sound::Out(out) = dump.sound() else { panic!() };
        assert_eq!(out.name, "speakers");
    }

    #[test]
    fn the_microphone_is_the_default_input_apart_from_the_outputs() {
        let mut dump = Dump::default();
        let mut mic = sink(80, "mic", 1.0, true);
        mic["info"]["props"]["media.class"] = json!("Audio/Source");
        dump.take(vec![sink(65, "speakers", 1.0, false), mic]);
        let Sound::Out(input) = dump.mic() else { panic!() };
        assert_eq!((input.name.as_str(), input.muted), ("mic", true));
        let Sound::Out(output) = dump.sound() else { panic!() };
        assert_eq!(output.name, "speakers");
    }

    #[test]
    fn parses_bluetooth_card_profiles_and_matches_mac_addresses() {
        let mut dump = Dump::default();
        dump.take(vec![
            json!({
                "id": 57,
                "type": "PipeWire:Interface:Device",
                "info": {
                    "props": {
                        "device.name": "alsa_card.pci-0000_06_00.6",
                        "device.bus": "pci",
                        "device.api": "alsa"
                    },
                    "params": { "Profile": [{ "index": 1 }], "EnumProfile": [{ "index": 0, "name": "off", "description": "Off", "available": "yes" }] }
                }
            }),
            json!({
                "id": 91,
                "type": "PipeWire:Interface:Device",
                "info": {
                    "props": {
                        "device.name": "bluez_card.aa_bb_cc_dd_ee_ff",
                        "device.bus": "bluetooth",
                        "device.api": "bluez5"
                    },
                    "params": {
                        "Profile": [{ "index": 2, "name": "a2dp-sink-ldac", "description": "High Fidelity Playback (A2DP Sink, codec LDAC)" }],
                        "EnumProfile": [
                            { "index": 0, "name": "off", "description": "Off", "priority": 0, "available": "yes" },
                            { "index": 1, "name": "a2dp-sink-sbc", "description": "A2DP SBC", "priority": 18, "available": "yes" },
                            { "index": 2, "name": "a2dp-sink-ldac", "description": "A2DP LDAC", "priority": 24, "available": "yes" },
                            { "index": 3, "name": "headset-head-unit-msbc", "description": "Handsfree (HFP, codec mSBC)", "priority": 2, "available": "yes" },
                            { "index": 4, "name": "headset-head-unit-cvsd", "description": "Handsfree (CVSD)", "priority": 1, "available": "no" }
                        ]
                    }
                }
            }),
        ]);
        let cards = dump.bt_cards();
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].id, 91);
        assert_eq!(cards[0].address, "AA:BB:CC:DD:EE:FF");
        assert_eq!(cards[0].active, Some(2));
        // Unavailable profile (index 4) filtered out; A2DP sorted by priority before HFP, then Off.
        let labels: Vec<String> = cards[0].profiles.iter().map(CardProfile::short_label).collect();
        assert_eq!(labels, vec!["A2DP (LDAC)", "A2DP (SBC)", "HFP (mSBC)", "Off"]);
    }
}
