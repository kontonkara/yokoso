//! The control center's sound page: where sound goes and where it comes
//! from, each chosen from the devices there are, with its volume and mute;
//! then every application that plays or records, with a volume and a mute
//! of its own.
//!
//! A view of the mixer and nothing kept: what is shown is what PipeWire
//! said last, and a change shows when PipeWire says it happened.

use std::collections::HashMap;

use serde_json::{Value, json};
use yokoso_ui::{
    el::{Align, El, Ink, Size, Type},
    picture::Picture,
};

use crate::{
    icon_theme::Lookup,
    pw::mixer::{self, Device, Mix, Stream, What},
};

/// An application's icon, logical pixels.
const ICON: u32 = 24;

/// What the page asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    /// The device sound goes to, or comes from, from now on.
    Default(u64),
    /// A device or a stream at a volume, percent.
    Volume(u64, f32),
    /// A device or a stream muted, or heard again.
    Mute(u64, bool),
}

/// What to ask of WirePlumber for a message.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Default(u64),
    /// `percent` is within `limit` already.
    Volume {
        id: u64,
        percent: f32,
        limit: f32,
    },
    Mute(u64, bool),
}

impl Action {
    /// Asks it.
    pub fn run(&self) {
        match *self {
            Action::Default(id) => mixer::set_default(id),
            Action::Volume { id, percent, limit } => mixer::set_volume(id, percent, limit),
            Action::Mute(id, muted) => mixer::set_mute(id, muted),
        }
    }

    fn json(&self) -> Value {
        match *self {
            Action::Default(id) => json!({ "default": id }),
            Action::Volume { id, percent, limit } => json!({ "id": id, "volume": percent, "limit": limit }),
            Action::Mute(id, muted) => json!({ "id": id, "muted": muted }),
        }
    }
}

/// What `msg` comes to with the mixer as it is and `max` the loudest an
/// output may go, percent: nothing for an id that is gone, a volume held
/// within what its kind allows, only a device made the default.
pub fn update(mix: &Mix, max: f32, msg: &Msg) -> Option<Action> {
    match *msg {
        Msg::Default(id) => matches!(mix.what(id)?, What::Output | What::Input).then_some(Action::Default(id)),
        Msg::Volume(id, percent) => {
            let limit = mixer::limit(mix.what(id)?, max);
            let percent = if percent.is_finite() { percent } else { 0.0 };
            Some(Action::Volume {
                id,
                percent: percent.clamp(0.0, limit).round(),
                limit,
            })
        }
        Msg::Mute(id, muted) => mix.what(id).map(|_| Action::Mute(id, muted)),
    }
}

/// The page's state as JSON: the mixer, and the loudest an output may go.
pub fn state(mix: &Mix, max: f32) -> Value {
    let mut state = mix.json();
    state["max"] = json!(mixer::limit(What::Output, max));
    state
}

/// `yokoso msg control sound …`: `state`; `default ID`; `volume ID
/// PERCENT`; `mute ID [on|off|toggle]`. An action answers with what was
/// asked of WirePlumber.
pub fn ask(mix: &Mix, max: f32, words: &[String]) -> Result<Value, String> {
    let word = |at: usize| words.get(at).map(String::as_str);
    let id = || {
        word(1)
            .and_then(|word| word.parse::<u64>().ok())
            .ok_or("an id, as the state lists them")
    };
    let msg = match word(0) {
        None | Some("state") => return Ok(state(mix, max)),
        Some("default") => Msg::Default(id()?),
        Some("volume") => {
            let percent = word(2)
                .and_then(|word| word.trim_end_matches('%').parse::<f32>().ok())
                .ok_or("a volume, percent")?;
            Msg::Volume(id()?, percent)
        }
        Some("mute") => {
            let id = id()?;
            let muted = match word(2) {
                Some("on") => true,
                Some("off") => false,
                Some("toggle") | None => !mix.muted(id),
                Some(other) => return Err(format!("on, off or toggle, not {other}")),
            };
            Msg::Mute(id, muted)
        }
        Some(other) => return Err(format!("state, default, volume or mute, not {other}")),
    };
    let action = update(mix, max, &msg).ok_or("nothing there with that id")?;
    action.run();
    Ok(action.json())
}

/// The applications' icons, each looked up in the icon theme once.
#[derive(Default)]
pub struct Icons {
    theme: Option<Lookup>,
    known: HashMap<String, Option<Picture>>,
}

impl Icons {
    fn get(&mut self, name: &str) -> Option<Picture> {
        if let Some(known) = self.known.get(name) {
            return known.clone();
        }
        let path = if name.starts_with('/') {
            Some(std::path::PathBuf::from(name))
        } else {
            self.theme.get_or_insert_with(Lookup::desktop).find(name, ICON, None)
        };
        let picture = path.and_then(|path| Picture::load(&path, ICON * 2));
        self.known.insert(name.to_owned(), picture.clone());
        picture
    }
}

/// A mute button and a slider for `id`, up to `limit` percent.
fn level<M: 'static>(
    id: u64,
    volume: f32,
    muted: bool,
    glyphs: (&'static str, &'static str),
    limit: f32,
    to: &(impl Fn(Msg) -> M + Clone + 'static),
) -> El<M> {
    let mute = El::press(
        0.0,
        vec![El::icon(if muted { glyphs.1 } else { glyphs.0 }).ink(if muted {
            Ink::OnSurfaceVariant
        } else {
            Ink::OnSurface
        })],
        Some(to(Msg::Mute(id, !muted))),
    )
    .key(("mute", id))
    .tooltip(if muted { "Unmute" } else { "Mute" });
    let change = to.clone();
    // Set louder than the limit by something else, it shows at the limit.
    let slider = El::slider(
        (volume * 100.0).round().min(limit),
        0.0,
        limit,
        1.0,
        Some(move |percent| change(Msg::Volume(id, percent))),
    )
    .show_value()
    .key(("volume", id))
    .width(Size::Fill(1.0));
    El::row(8.0, vec![mute, slider])
        .align(Align::Center)
        .width(Size::Fill(1.0))
}

/// The devices of one kind under `title`: each a row to choose it by, the
/// default one checked; then the default's volume and mute. With none,
/// `none` says so.
fn devices<M: 'static>(
    title: &str,
    none: &str,
    devices: &[Device],
    glyphs: (&'static str, &'static str),
    limit: f32,
    to: &(impl Fn(Msg) -> M + Clone + 'static),
) -> El<M> {
    let mut rows = vec![El::text(title, Type::Label).ink(Ink::OnSurfaceVariant)];
    // The one sound goes to: the default, else the first there is.
    let Some(current) = devices.iter().find(|device| device.default).or(devices.first()) else {
        rows.push(El::text(none, Type::Body).ink(Ink::OnSurfaceVariant));
        return El::column(6.0, rows).width(Size::Fill(1.0));
    };
    for device in devices {
        let mark = if device.default {
            El::icon("check").ink(Ink::Primary)
        } else {
            El::icon(glyphs.0)
        };
        let name = El::text(&device.description, Type::Body)
            .ellipsis()
            .width(Size::Fill(1.0));
        rows.push(
            El::press(
                10.0,
                vec![mark, name],
                (!device.default).then(|| to(Msg::Default(device.id))),
            )
            .selected(device.default)
            .key(("device", device.id))
            .width(Size::Fill(1.0)),
        );
    }
    rows.push(level(current.id, current.volume, current.muted, glyphs, limit, to));
    El::column(6.0, rows).width(Size::Fill(1.0))
}

/// An application's stream: its icon, its name over what it plays, and its
/// volume and mute under them.
fn stream<M: 'static>(
    stream: &Stream,
    icons: &mut Icons,
    max: f32,
    to: &(impl Fn(Msg) -> M + Clone + 'static),
) -> El<M> {
    let (glyphs, limit) = if stream.recording {
        (("mic", "mic-off"), mixer::limit(What::Input, max))
    } else {
        (("volume", "volume-x"), mixer::limit(What::Stream, max))
    };
    let face = match icons.get(&stream.icon) {
        Some(picture) => El::picture(picture),
        None => El::icon(if stream.recording { "mic" } else { "music" }),
    }
    .width(Size::Fixed(ICON as f32))
    .height(Size::Fixed(ICON as f32));
    let mut words = vec![El::text(&stream.app, Type::Body).ellipsis()];
    if !stream.title.is_empty() && stream.title != stream.app {
        words.push(
            El::text(&stream.title, Type::Small)
                .ink(Ink::OnSurfaceVariant)
                .ellipsis(),
        );
    }
    let head = El::row(10.0, vec![face, El::column(2.0, words).width(Size::Fill(1.0))])
        .align(Align::Center)
        .width(Size::Fill(1.0));
    El::column(
        4.0,
        vec![head, level(stream.id, stream.volume, stream.muted, glyphs, limit, to)],
    )
    .width(Size::Fill(1.0))
}

/// The page: the outputs, the inputs, the applications. `max` is the
/// loudest an output may go, percent; `to` makes the page's messages the
/// frame's own.
// Shown by the control center, once its sound page is plugged in.
#[allow(dead_code)]
pub fn view<M: 'static>(mix: &Mix, max: f32, icons: &mut Icons, to: impl Fn(Msg) -> M + Clone + 'static) -> El<M> {
    let mut apps = vec![El::text("Applications", Type::Label).ink(Ink::OnSurfaceVariant)];
    if mix.streams.is_empty() {
        apps.push(El::text("Nothing plays", Type::Body).ink(Ink::OnSurfaceVariant));
    }
    for one in &mix.streams {
        apps.push(stream(one, icons, max, &to));
    }
    El::column(
        16.0,
        vec![
            devices(
                "Output",
                "No output to play to",
                &mix.outputs,
                ("volume", "volume-x"),
                mixer::limit(What::Output, max),
                &to,
            ),
            devices(
                "Input",
                "No microphone",
                &mix.inputs,
                ("mic", "mic-off"),
                mixer::limit(What::Input, max),
                &to,
            ),
            El::column(10.0, apps).width(Size::Fill(1.0)),
        ],
    )
    .width(Size::Fill(1.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use yokoso_ui::el::Kind;

    fn mix() -> Mix {
        let device = |id, description: &str, default| Device {
            id,
            name: description.to_lowercase(),
            description: description.into(),
            volume: 0.5,
            muted: false,
            default,
        };
        Mix {
            outputs: vec![device(70, "Headphones", false), device(65, "Speakers", true)],
            inputs: vec![device(80, "Microphone", true)],
            streams: vec![Stream {
                id: 101,
                app: "Zyxw Player".into(),
                icon: "zyxw-player".into(),
                title: "A song".into(),
                volume: 0.3,
                muted: true,
                recording: false,
            }],
        }
    }

    #[test]
    fn a_message_comes_to_what_wireplumber_is_asked() {
        let mix = mix();
        assert_eq!(update(&mix, 100.0, &Msg::Default(70)), Some(Action::Default(70)));
        // Only a device can be the default, and only what is there is asked
        // anything.
        assert_eq!(update(&mix, 100.0, &Msg::Default(101)), None);
        assert_eq!(update(&mix, 100.0, &Msg::Mute(7, true)), None);
        assert_eq!(
            update(&mix, 100.0, &Msg::Mute(101, false)),
            Some(Action::Mute(101, false))
        );
        let volume = |max, id, percent| match update(&mix, max, &Msg::Volume(id, percent)) {
            Some(Action::Volume { percent, limit, .. }) => (percent, limit),
            other => panic!("{other:?}"),
        };
        assert_eq!(volume(100.0, 65, 45.4), (45.0, 100.0));
        assert_eq!(volume(100.0, 65, 140.0), (100.0, 100.0));
        assert_eq!(volume(150.0, 101, 140.0), (140.0, 150.0));
        assert_eq!(volume(900.0, 65, 400.0), (150.0, 150.0));
        // A microphone never past its full level.
        assert_eq!(volume(150.0, 80, 140.0), (100.0, 100.0));
    }

    #[test]
    fn words_are_checked_before_anything_is_asked() {
        let mix = mix();
        let words = |line: &str| line.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
        let state = ask(&mix, 120.0, &words("state")).unwrap();
        assert_eq!(state["max"], json!(120.0));
        assert_eq!(state["outputs"][1]["default"], json!(true));
        assert!(ask(&mix, 100.0, &words("volume 65")).is_err());
        assert!(ask(&mix, 100.0, &words("volume x 10")).is_err());
        assert!(ask(&mix, 100.0, &words("default 101")).is_err());
        assert!(ask(&mix, 100.0, &words("mute 65 loud")).is_err());
        assert!(ask(&mix, 100.0, &words("louder")).is_err());
    }

    /// Every element of `el`, itself first.
    fn all<M>(el: &El<M>) -> Vec<&El<M>> {
        let mut found = vec![el];
        for child in &el.children {
            found.extend(all(child));
        }
        found
    }

    #[test]
    fn the_page_has_a_slider_for_each_default_and_each_stream() {
        let mut icons = Icons::default();
        // No icon theme read in a test.
        icons.known.insert("zyxw-player".into(), None);
        let page = view(&mix(), 150.0, &mut icons, |msg| msg);
        let sliders: Vec<(f32, f32)> = all(&page)
            .into_iter()
            .filter_map(|el| match &el.kind {
                Kind::Slider(slider) => Some((slider.value, slider.max)),
                _ => None,
            })
            .collect();
        assert_eq!(sliders, vec![(50.0, 150.0), (50.0, 100.0), (30.0, 150.0)]);
        let texts: Vec<&str> = all(&page)
            .into_iter()
            .filter_map(|el| match &el.kind {
                Kind::Text(text) => Some(text.text.as_str()),
                _ => None,
            })
            .collect();
        assert!(texts.contains(&"Headphones") && texts.contains(&"Zyxw Player") && texts.contains(&"A song"));
        // With nothing there, each part says so.
        let empty = view(&Mix::default(), 100.0, &mut icons, |msg| msg);
        let texts: Vec<&str> = all(&empty)
            .into_iter()
            .filter_map(|el| match &el.kind {
                Kind::Text(text) => Some(text.text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            texts,
            vec![
                "Output",
                "No output to play to",
                "Input",
                "No microphone",
                "Applications",
                "Nothing plays"
            ]
        );
    }
}
