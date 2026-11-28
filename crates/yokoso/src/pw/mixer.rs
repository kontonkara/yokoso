//! The mixer: every output and input there is and which of each is the
//! default, and the applications that play or record, each with a volume
//! and a mute of its own. Read from the same `pw-dump` as the rest; a
//! change is asked of `wpctl` by the object's id.

use serde_json::{Value, json};

use super::{Dump, wpctl};

/// The loudest the limit can be set, percent.
pub const LOUDEST: f32 = 150.0;

/// An output or an input.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    /// Its id in PipeWire, as `wpctl` takes it.
    pub id: u64,
    pub name: String,
    /// What it is called for people.
    pub description: String,
    /// 1 is 100%; louder past it.
    pub volume: f32,
    pub muted: bool,
    /// The one sound goes to, or comes from, unless an application chose
    /// another.
    pub default: bool,
}

/// An application's stream: what it plays, or what it records.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stream {
    pub id: u64,
    /// The application's name.
    pub app: String,
    /// Its icon, by name in the icon theme: what it says, else its binary.
    pub icon: String,
    /// What it plays, where it says: a song, a tab.
    pub title: String,
    pub volume: f32,
    pub muted: bool,
    /// It records, rather than plays.
    pub recording: bool,
}

/// All there is to mix.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mix {
    pub outputs: Vec<Device>,
    pub inputs: Vec<Device>,
    pub streams: Vec<Stream>,
}

fn prop<'a>(node: &'a Value, key: &str) -> Option<&'a str> {
    node.get("info")?.get("props")?.get(key)?.as_str()
}

/// A node's volume as people hear it, and whether it is muted.
fn level(node: &Value) -> (f32, bool) {
    let props = node.pointer("/info/params/Props/0");
    let loudest = props
        .and_then(|props| props.get("channelVolumes"))
        .and_then(Value::as_array)
        .map(|all| all.iter().filter_map(Value::as_f64).fold(0.0f64, f64::max))
        .unwrap_or(0.0);
    let muted = props
        .and_then(|props| props.get("mute"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    (((loudest as f32).cbrt() * 100.0).round() / 100.0, muted)
}

fn id_of(node: &Value) -> u64 {
    node.get("id").and_then(Value::as_u64).unwrap_or_default()
}

impl Dump {
    /// The devices of `class`, the one metadata `key` names marked as the
    /// default, in the order of their names for people.
    fn devices(&self, class: &str, key: &str) -> Vec<Device> {
        let wanted = self
            .defaults
            .get(key)
            .and_then(|value| value.get("name"))
            .and_then(Value::as_str);
        let mut devices: Vec<Device> = self
            .nodes()
            .filter(|node| prop(node, "media.class") == Some(class))
            .map(|node| {
                let name = prop(node, "node.name").unwrap_or_default();
                let (volume, muted) = level(node);
                Device {
                    id: id_of(node),
                    name: name.to_owned(),
                    description: prop(node, "node.description")
                        .or(prop(node, "node.nick"))
                        .unwrap_or(name)
                        .to_owned(),
                    volume,
                    muted,
                    default: wanted == Some(name),
                }
            })
            .collect();
        devices.sort_by(|a, b| (&a.description, a.id).cmp(&(&b.description, b.id)));
        devices
    }

    /// The applications' streams: those that play, then those that record.
    /// A level meter, which only listens to an output, is neither.
    fn streams(&self) -> Vec<Stream> {
        let mut streams: Vec<Stream> = self
            .nodes()
            .filter_map(|node| {
                let recording = match prop(node, "media.class")? {
                    "Stream/Output/Audio" => false,
                    "Stream/Input/Audio" => true,
                    _ => return None,
                };
                let monitor = node
                    .pointer("/info/props/stream.monitor")
                    .is_some_and(|value| value == &Value::Bool(true) || value == "true");
                if recording && monitor {
                    return None;
                }
                let binary = prop(node, "application.process.binary");
                let app = prop(node, "application.name")
                    .or(binary)
                    .or(prop(node, "node.name"))
                    .unwrap_or_default();
                let icon = prop(node, "application.icon-name")
                    .or(prop(node, "application.icon_name"))
                    .map(str::to_owned)
                    .or(binary.map(str::to_lowercase))
                    .unwrap_or_else(|| app.to_lowercase());
                let (volume, muted) = level(node);
                Some(Stream {
                    id: id_of(node),
                    app: app.to_owned(),
                    icon,
                    title: prop(node, "media.name").unwrap_or_default().to_owned(),
                    volume,
                    muted,
                    recording,
                })
            })
            .collect();
        streams.sort_by(|a, b| (a.recording, &a.app, a.id).cmp(&(b.recording, &b.app, b.id)));
        streams
    }

    /// All there is to mix now.
    pub fn mix(&self) -> Mix {
        Mix {
            outputs: self.devices("Audio/Sink", "default.audio.sink"),
            inputs: self.devices("Audio/Source", "default.audio.source"),
            streams: self.streams(),
        }
    }
}

/// What kind of thing an id is, which says how loud it may go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Output,
    Input,
    Stream,
}

impl Mix {
    /// What `id` is, where it is anything here.
    pub fn what(&self, id: u64) -> Option<What> {
        if self.outputs.iter().any(|device| device.id == id) {
            Some(What::Output)
        } else if self.inputs.iter().any(|device| device.id == id) {
            Some(What::Input)
        } else if self.streams.iter().any(|stream| stream.id == id) {
            Some(What::Stream)
        } else {
            None
        }
    }

    /// Whether `id` is muted now.
    pub fn muted(&self, id: u64) -> bool {
        let devices = self.outputs.iter().chain(&self.inputs);
        devices
            .filter(|device| device.id == id)
            .map(|device| device.muted)
            .chain(
                self.streams
                    .iter()
                    .filter(|stream| stream.id == id)
                    .map(|stream| stream.muted),
            )
            .next()
            .unwrap_or(false)
    }

    /// As JSON, for `yokoso msg` and the dump: volumes in percent.
    pub fn json(&self) -> Value {
        let percent = |volume: f32| (f64::from(volume) * 100.0).round();
        let device = |device: &Device| {
            json!({
                "id": device.id,
                "name": device.name,
                "description": device.description,
                "volume": percent(device.volume),
                "muted": device.muted,
                "default": device.default,
            })
        };
        json!({
            "outputs": self.outputs.iter().map(device).collect::<Vec<_>>(),
            "inputs": self.inputs.iter().map(device).collect::<Vec<_>>(),
            "streams": self.streams.iter().map(|stream| json!({
                "id": stream.id,
                "app": stream.app,
                "icon": stream.icon,
                "title": stream.title,
                "volume": percent(stream.volume),
                "muted": stream.muted,
                "recording": stream.recording,
            })).collect::<Vec<_>>(),
        })
    }
}

/// How loud `what` may be set, percent, with `max` the limit set for
/// outputs: an input never past its full level, an output or what plays to
/// one up to the limit, itself between full and the loudest there is.
pub fn limit(what: What, max: f32) -> f32 {
    match what {
        What::Input => 100.0,
        What::Output | What::Stream => max.clamp(100.0, LOUDEST),
    }
}

/// The arguments that set `id` to `percent`, held under `limit` percent.
fn volume_args(id: u64, percent: f32, limit: f32) -> Vec<String> {
    let percent = if percent.is_finite() { percent } else { 0.0 };
    vec![
        "set-volume".into(),
        "-l".into(),
        format!("{:.2}", limit / 100.0),
        id.to_string(),
        format!("{:.2}", percent.clamp(0.0, limit) / 100.0),
    ]
}

/// The device `id` made the default: the output sound goes to, or the
/// input it comes from.
pub fn set_default(id: u64) {
    wpctl(vec!["set-default".into(), id.to_string()]);
}

/// The device or stream `id` set to `percent`, no louder than `limit`.
pub fn set_volume(id: u64, percent: f32, limit: f32) {
    wpctl(volume_args(id, percent, limit));
}

/// The device or stream `id` muted, or heard again.
pub fn set_mute(id: u64, muted: bool) {
    wpctl(vec![
        "set-mute".into(),
        id.to_string(),
        if muted { "1" } else { "0" }.into(),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: u64, class: &str, props: Value, linear: f64, mute: bool) -> Value {
        let mut all = json!({ "media.class": class });
        for (key, value) in props.as_object().into_iter().flatten() {
            all[key] = value.clone();
        }
        json!({
            "id": id,
            "type": "PipeWire:Interface:Node",
            "info": {
                "props": all,
                "params": { "Props": [ { "channelVolumes": [linear, linear], "mute": mute } ] }
            }
        })
    }

    fn default(key: &str, name: &str) -> Value {
        json!({
            "id": 40,
            "type": "PipeWire:Interface:Metadata",
            "props": { "metadata.name": "default" },
            "metadata": [ { "subject": 0, "key": key, "type": "Spa:String:JSON", "value": { "name": name } } ]
        })
    }

    #[test]
    fn devices_are_told_apart_and_the_default_of_each_is_marked() {
        let mut dump = Dump::default();
        assert_eq!(dump.mix(), Mix::default());
        dump.take(vec![
            node(
                65,
                "Audio/Sink",
                json!({ "node.name": "spk", "node.description": "Speakers" }),
                0.125,
                false,
            ),
            node(
                70,
                "Audio/Sink",
                json!({ "node.name": "hp", "node.description": "Headphones" }),
                1.0,
                true,
            ),
            node(
                80,
                "Audio/Source",
                json!({ "node.name": "mic", "node.description": "Microphone" }),
                1.0,
                false,
            ),
            default("default.audio.sink", "spk"),
            default("default.audio.source", "mic"),
        ]);
        let mix = dump.mix();
        let outputs: Vec<_> = mix
            .outputs
            .iter()
            .map(|d| (d.id, d.description.as_str(), d.volume, d.muted, d.default))
            .collect();
        assert_eq!(
            outputs,
            vec![(70, "Headphones", 1.0, true, false), (65, "Speakers", 0.5, false, true)]
        );
        assert_eq!(mix.inputs.len(), 1);
        assert!(mix.inputs[0].default);
        assert_eq!(mix.what(70), Some(What::Output));
        assert_eq!(mix.what(80), Some(What::Input));
        assert_eq!(mix.what(99), None);
        assert!(mix.muted(70) && !mix.muted(65));
        // The default moved, and the headphones unplugged.
        dump.take(vec![default("default.audio.sink", "hp")]);
        assert!(dump.mix().outputs[0].default && !dump.mix().outputs[1].default);
        dump.take(vec![json!({ "id": 70, "info": null })]);
        assert_eq!(dump.mix().outputs.len(), 1);
    }

    #[test]
    fn streams_are_named_by_their_application_and_meters_left_out() {
        let mut dump = Dump::default();
        dump.take(vec![
            node(
                101,
                "Stream/Output/Audio",
                json!({ "application.name": "Zyxw Player", "application.icon-name": "zyxw-player", "media.name": "A song" }),
                0.027,
                false,
            ),
            node(
                102,
                "Stream/Output/Audio",
                json!({ "application.process.binary": "Zyxwplay", "node.name": "zyxwplay.out" }),
                1.0,
                true,
            ),
            node(
                103,
                "Stream/Input/Audio",
                json!({ "application.name": "Zyxw Call" }),
                1.0,
                false,
            ),
            node(
                104,
                "Stream/Input/Audio",
                json!({ "application.name": "Meter", "stream.monitor": "true" }),
                1.0,
                false,
            ),
        ]);
        let streams = dump.mix().streams;
        let seen: Vec<_> = streams
            .iter()
            .map(|s| (s.id, s.app.as_str(), s.icon.as_str(), s.volume, s.muted, s.recording))
            .collect();
        assert_eq!(
            seen,
            vec![
                (101, "Zyxw Player", "zyxw-player", 0.3, false, false),
                (102, "Zyxwplay", "zyxwplay", 1.0, true, false),
                (103, "Zyxw Call", "zyxw call", 1.0, false, true),
            ]
        );
        assert_eq!(streams[0].title, "A song");
        assert_eq!(dump.mix().json()["streams"][0]["volume"], json!(30.0));
    }

    #[test]
    fn a_volume_is_held_under_the_limit() {
        assert_eq!(limit(What::Output, 100.0), 100.0);
        assert_eq!(limit(What::Stream, 130.0), 130.0);
        assert_eq!(limit(What::Output, 400.0), 150.0);
        assert_eq!(limit(What::Output, 20.0), 100.0);
        assert_eq!(limit(What::Input, 150.0), 100.0);
        assert_eq!(volume_args(65, 45.0, 100.0), ["set-volume", "-l", "1.00", "65", "0.45"]);
        assert_eq!(volume_args(65, 180.0, 150.0)[4], "1.50");
        assert_eq!(volume_args(65, 130.0, 100.0)[4], "1.00");
        assert_eq!(volume_args(65, -5.0, 100.0)[4], "0.00");
        assert_eq!(volume_args(65, f32::NAN, 100.0)[4], "0.00");
    }
}
