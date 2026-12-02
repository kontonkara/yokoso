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
    el::{Align, Edges, El, Ink, Size, Type},
    picture::Picture,
};

use crate::{
    icon_theme::Lookup,
    pw::mixer::{self, Device, Mix, Stream, What},
};

/// An application's icon, logical pixels.
const ICON: u32 = 24;
/// How tall a part's title is, and a row: a device, an application, a
/// slider; and the gap between one and the next.
const TITLE: f32 = 24.0;
const ROW: f32 = 36.0;
const GAP: f32 = 6.0;
/// How far a row's icons and words are in from its edges.
const PAD: f32 = 8.0;
/// The tallest the page gets: past it, it scrolls.
const TALLEST: f32 = 560.0;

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
/// A row of `children`, each in the middle of its height.
fn row<M>(gap: f32, height: f32, children: Vec<El<M>>) -> El<M> {
    El::row(gap, children)
        .align(Align::Center)
        .width(Size::Fill(1.0))
        .height(Size::Fixed(height))
}

/// A part's title.
fn title<M>(text: &str) -> El<M> {
    row(0.0, TITLE, vec![El::text(text, Type::Label).ink(Ink::OnSurfaceVariant)])
}

/// What a part says with nothing in it.
fn none<M>(text: &str) -> El<M> {
    row(0.0, ROW, vec![El::text(text, Type::Body).ink(Ink::OnSurfaceVariant)]).padding(Edges::xy(PAD, 0.0))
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
    .key(("sound:mute", id))
    .width(Size::Fixed(ROW))
    .height(Size::Fixed(ROW))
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
    .key(("sound:volume", id))
    .width(Size::Fill(1.0));
    row(8.0, ROW, vec![mute, slider])
}

/// The devices of one kind under `title`, as rows: each to choose it by,
/// the default one checked; then the default's volume and mute. With none,
/// `nothing` says so.
fn devices<M: 'static>(
    rows: &mut Vec<El<M>>,
    (name, nothing): (&str, &str),
    devices: &[Device],
    glyphs: (&'static str, &'static str),
    limit: f32,
    to: &(impl Fn(Msg) -> M + Clone + 'static),
) {
    rows.push(title(name));
    // The one sound goes to: the default, else the first there is.
    let Some(current) = devices.iter().find(|device| device.default).or(devices.first()) else {
        rows.push(none(nothing));
        return;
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
            .key(("sound:device", device.id))
            .padding(Edges::xy(PAD, 0.0))
            .width(Size::Fill(1.0))
            .height(Size::Fixed(ROW)),
        );
    }
    rows.push(level(current.id, current.volume, current.muted, glyphs, limit, to));
}

/// An application's stream, as two rows: its icon and its name over what
/// it plays, then its volume and mute.
fn stream<M: 'static>(
    rows: &mut Vec<El<M>>,
    stream: &Stream,
    icons: &mut Icons,
    max: f32,
    to: &(impl Fn(Msg) -> M + Clone + 'static),
) {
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
    rows.push(row(10.0, ROW, vec![face, El::column(0.0, words).width(Size::Fill(1.0))]).padding(Edges::xy(PAD, 0.0)));
    rows.push(level(stream.id, stream.volume, stream.muted, glyphs, limit, to));
}

/// How tall all of the page is: its three titles and its rows, a gap
/// between each and the next.
fn all_of(mix: &Mix) -> f32 {
    let devices = |count: usize| if count == 0 { 1 } else { count + 1 };
    let rows = devices(mix.outputs.len()) + devices(mix.inputs.len()) + (2 * mix.streams.len()).max(1);
    3.0 * TITLE + rows as f32 * ROW + (rows + 2) as f32 * GAP
}

/// How tall the page is: all of it, up to the tallest it gets.
pub fn height(mix: &Mix) -> f32 {
    all_of(mix).min(TALLEST)
}

/// The page: the outputs, the inputs, the applications, scrolled where
/// they are more than it has room for. `max` is the loudest an output may
/// go, percent; `to` makes the page's messages the control center's own.
pub fn view<M: 'static>(mix: &Mix, max: f32, icons: &mut Icons, to: impl Fn(Msg) -> M + Clone + 'static) -> El<M> {
    let mut rows = Vec::new();
    devices(
        &mut rows,
        ("Output", "No output to play to"),
        &mix.outputs,
        ("volume", "volume-x"),
        mixer::limit(What::Output, max),
        &to,
    );
    devices(
        &mut rows,
        ("Input", "No microphone"),
        &mix.inputs,
        ("mic", "mic-off"),
        mixer::limit(What::Input, max),
        &to,
    );
    rows.push(title("Applications"));
    if mix.streams.is_empty() {
        rows.push(none("Nothing plays"));
    }
    for one in &mix.streams {
        stream(&mut rows, one, icons, max, &to);
    }
    let all = El::column(GAP, rows).width(Size::Fill(1.0));
    if all_of(mix) > TALLEST {
        El::scroll(all).height(Size::Fixed(TALLEST))
    } else {
        all
    }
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

    #[test]
    fn it_is_as_tall_as_its_rows_come_to() {
        let mut icons = Icons::default();
        icons.known.insert("zyxw-player".into(), None);
        for mix in [mix(), Mix::default()] {
            let page = view(&mix, 100.0, &mut icons, |msg| msg);
            let rows: Vec<f32> = page
                .children
                .iter()
                .map(|row| match row.height {
                    Size::Fixed(tall) => tall,
                    other => panic!("{other:?}"),
                })
                .collect();
            let tall = rows.iter().sum::<f32>() + GAP * (rows.len() - 1) as f32;
            assert_eq!(height(&mix), tall);
        }
    }
}
