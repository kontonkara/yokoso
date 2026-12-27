//! The control center's Bluetooth page: a switch; the devices paired here,
//! the connected ones first, each with what it is doing and a way to connect
//! or let it go, and to forget it; while the page shows, the devices heard
//! nearby, to pair. A pairing that asks something asks it here: a code to
//! see is the same on the device, or a PIN to type. Its tile switches the
//! adapter and says what is connected; with no BlueZ it says so.

use serde_json::{Value, json};
use yokoso_ui::{
    app::Ui,
    el::{ButtonStyle, Edges, El, Ink, Size, Type},
};

use super::{
    super::{Bar, Message, Msg as Sent},
    Page, Tile,
};
use crate::{
    bluez::{self, Ask, Asked, Blue, Device, Prompt, Reply, Said},
    pw::{self, BtCard},
};

/// The page's edges, the room between its parts, and how tall the switch's
/// row, a line of words, a device's row and a row of buttons are.
const PAD: f32 = 12.0;
const GAP: f32 = 8.0;
const SWITCH: f32 = 36.0;
const LINE: f32 = 18.0;
const ROW: f32 = 44.0;
const PROFILE_ROW: f32 = 28.0;
const BUTTONS: f32 = 36.0;

/// What the page keeps, as `bar.control.bluetooth`.
#[derive(Default)]
pub struct State {
    /// What BlueZ says.
    pub blue: Blue,
    /// Where what is asked of BlueZ goes; None before `start`.
    pub asks: Option<async_channel::Sender<Ask>>,
    /// The adapter's power asked for, until BlueZ says it has it.
    pub power: Option<bool>,
    /// What is under way, by the device's path: "connect", "pair" ...
    pub busy: Vec<(String, &'static str)>,
    /// The last thing that failed: the device's path and why.
    pub failed: Option<(String, String)>,
    /// What the pairing agent asks now.
    pub prompt: Option<Prompt>,
    /// The PIN or passkey typed for it.
    pub code: String,
    /// The page is on screen: devices nearby are looked for.
    pub shown: bool,
    /// This page asked BlueZ to look for devices: what it stops, when it
    /// stops showing, is only its own looking, never another's.
    pub looking: bool,
    /// PipeWire Bluetooth audio cards matched to connected devices by MAC.
    pub cards: Vec<BtCard>,
    /// Pending audio profile change `(card_id, profile_index)` until confirmed by PipeWire.
    pub profile_asked: Option<(u64, u32)>,
}

/// What its controls send.
#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Power(bool),
    /// These by the device's path.
    Connect(String),
    Disconnect(String),
    Pair(String),
    Forget(String),
    /// Switch PipeWire audio profile `(card_id, profile_index)` for a connected device.
    Profile(u64, u32),
    /// The PIN or passkey as typed.
    Code(String),
    /// Yes or no to what the agent asks; no to a code shown calls the
    /// pairing off.
    Answer(bool),
}

/// What its service sends from its thread.
pub enum Heard {
    Said(Said),
}

/// `msg` as an element sends it.
pub fn say(msg: Msg) -> Sent {
    Sent::Control(super::Msg::Bluetooth(msg))
}

/// The page.
pub fn page() -> Option<Page> {
    Some(Page {
        id: "bluetooth",
        title: crate::lang::t(crate::lang::Phrase::Bluetooth),
        view,
        tile: Some(tile),
        dump,
    })
}

/// Starts what it listens to: BlueZ.
pub fn start(ui: &mut Ui<Bar>, bar: &mut Bar) {
    let sender = ui.sender();
    let asks = bluez::listen(move |said| {
        let heard = Heard::Said(said);
        sender.send(Message::Control(super::Heard::Bluetooth(heard))).is_ok()
    });
    bar.control.bluetooth.asks = Some(asks);
}

/// Sends `ask` to BlueZ's thread.
fn ask(state: &State, ask: Ask) {
    if let Some(asks) = &state.asks {
        let _ = asks.try_send(ask);
    }
}

/// Looks for devices while the page shows and the adapter is on, and no
/// more once it stops showing. Powered off, BlueZ stops looking by itself.
fn discovery(state: &mut State) {
    if !matches!(&state.blue, Blue::Up(radio) if radio.powered) {
        state.looking = false;
        return;
    }
    if state.shown != state.looking {
        state.looking = state.shown;
        ask(state, Ask::Discover(state.shown));
    }
}

/// The page comes on screen, or goes: devices nearby are looked for only
/// while it shows.
pub fn shown(bar: &mut Bar, on: bool) {
    let state = &mut bar.control.bluetooth;
    state.shown = on;
    discovery(state);
}

/// Takes in what its service said.
pub fn heard(bar: &mut Bar, _ui: &mut Ui<Bar>, heard: Heard) {
    let Heard::Said(said) = heard;
    take(&mut bar.control.bluetooth, said);
}

fn take(state: &mut State, said: Said) {
    match said {
        Said::State(blue) => {
            if let Blue::Up(radio) = &blue {
                if state.power == Some(radio.powered) {
                    state.power = None;
                }
            } else {
                state.power = None;
                state.busy.clear();
            }
            state.blue = blue;
            discovery(state);
        }
        Said::Prompt(prompt) => {
            state.code.clear();
            state.prompt = prompt;
        }
        Said::Done { device, what, error } => {
            state.busy.retain(|(path, doing)| !(*path == device && *doing == what));
            match what {
                "power" => state.power = None,
                "pair" | "cancel" => state.prompt = None,
                _ => {}
            }
            if let Some(error) = error {
                // Looking for devices stopped by the adapter itself is
                // nothing to tell.
                if what != "discover" {
                    state.failed = Some((device, error));
                }
            } else if state.failed.as_ref().is_some_and(|(path, _)| *path == device) {
                state.failed = None;
            }
        }
    }
}

/// Updates PipeWire Bluetooth audio cards and clears any confirmed pending switch.
pub fn set_cards(state: &mut State, cards: Vec<BtCard>) {
    if let Some((card_id, profile_idx)) = state.profile_asked {
        let confirmed = cards
            .iter()
            .find(|c| c.id == card_id)
            .is_none_or(|c| c.active == Some(profile_idx));
        if confirmed {
            state.profile_asked = None;
        }
    }
    state.cards = cards;
}

/// Matching PipeWire audio card for a connected Bluetooth device, if any.
fn card_for<'a>(state: &'a State, device: &Device) -> Option<&'a BtCard> {
    if !device.connected {
        return None;
    }
    state
        .cards
        .iter()
        .find(|card| card.address.eq_ignore_ascii_case(&device.address))
}

/// Does what its controls ask.
pub fn update(bar: &mut Bar, _ui: &mut Ui<Bar>, msg: &Msg) {
    if let Msg::Profile(card_id, index) = *msg {
        bar.control.bluetooth.profile_asked = Some((card_id, index));
        pw::set_profile(card_id, index);
        return;
    }
    act(&mut bar.control.bluetooth, msg);
}

fn act(state: &mut State, msg: &Msg) {
    if matches!(msg, Msg::Profile(..)) {
        return;
    }
    // With no adapter there is nothing to ask: it would wait for one, and
    // be done whenever one came.
    if !matches!(state.blue, Blue::Up(_)) && !matches!(msg, Msg::Code(_) | Msg::Answer(_)) {
        return;
    }
    let (path, what, asked) = match msg {
        Msg::Power(on) => {
            state.power = Some(*on);
            (String::new(), "power", Ask::Power(*on))
        }
        Msg::Connect(path) => (path.clone(), "connect", Ask::Connect(path.clone())),
        Msg::Disconnect(path) => (path.clone(), "disconnect", Ask::Disconnect(path.clone())),
        Msg::Pair(path) => (path.clone(), "pair", Ask::Pair(path.clone())),
        Msg::Forget(path) => (path.clone(), "forget", Ask::Forget(path.clone())),
        Msg::Profile(..) => return,
        Msg::Code(code) => {
            state.code = code.clone();
            return;
        }
        Msg::Answer(yes) => {
            let Some(prompt) = state.prompt.take() else {
                return;
            };
            let code = std::mem::take(&mut state.code);
            let asked = match (&prompt.asked, yes) {
                // A code shown is for the device: no is the pairing called
                // off.
                (Asked::Show(_), _) => Ask::CancelPair(prompt.device),
                (Asked::Pin | Asked::Passkey, true) => Ask::Answer(Reply::Code(code)),
                (_, true) => Ask::Answer(Reply::Yes),
                (_, false) => Ask::Answer(Reply::No),
            };
            ask(state, asked);
            return;
        }
    };
    if !path.is_empty() {
        state.busy.retain(|(busy, _)| *busy != path);
        state.busy.push((path.clone(), what));
        if state.failed.as_ref().is_some_and(|(failed, _)| *failed == path) {
            state.failed = None;
        }
    }
    ask(state, asked);
}

/// The devices BlueZ knows, or none.
fn devices(state: &State) -> &[Device] {
    match &state.blue {
        Blue::Up(radio) => &radio.devices,
        _ => &[],
    }
}

/// The device at `path`.
fn device<'a>(state: &'a State, path: &str) -> Option<&'a Device> {
    devices(state).iter().find(|device| device.path == path)
}

/// What is under way for the device at `path`.
fn doing(state: &State, path: &str) -> Option<&'static str> {
    state.busy.iter().find(|(busy, _)| busy == path).map(|(_, what)| *what)
}

/// Whether the adapter is on, or as asked.
fn powered(state: &State) -> bool {
    match &state.blue {
        Blue::Up(radio) => state.power.unwrap_or(radio.powered),
        _ => false,
    }
}

/// The paired devices, connected first; and those heard nearby, with a
/// name, while it looks for them, or being paired.
fn lists(state: &State) -> (Vec<&Device>, Vec<&Device>) {
    let looking = matches!(&state.blue, Blue::Up(radio) if radio.powered && radio.discovering);
    let mut paired = Vec::new();
    let mut nearby = Vec::new();
    for device in devices(state) {
        if device.paired {
            paired.push(device);
        } else if (looking && device.named) || doing(state, &device.path).is_some() {
            nearby.push(device);
        }
    }
    (paired, nearby)
}

/// What a device's row says under its name.
pub fn line(state: &State, device: &Device) -> String {
    if let Some((_, why)) = state.failed.as_ref().filter(|(path, _)| *path == device.path) {
        return why.clone();
    }
    let word = match doing(state, &device.path) {
        Some("connect") => "Connecting…",
        Some("disconnect") => "Disconnecting…",
        Some("pair") => "Pairing…",
        Some("forget") => "Forgetting…",
        _ if device.connected => "Connected",
        _ if device.paired => "Not connected",
        _ => "Not paired",
    };
    match device.battery {
        Some(battery) if device.connected => format!("{word}, battery {battery}%"),
        _ => word.to_owned(),
    }
}

/// What the agent asks, in words: a line, and the code, if there is one,
/// on a line of its own.
pub fn question(state: &State, prompt: &Prompt) -> (String, Option<String>) {
    let name = device(state, &prompt.device).map_or("the device", |device| device.name.as_str());
    match &prompt.asked {
        Asked::Confirm(code) => (format!("Is this the code {name} shows?"), Some(code.clone())),
        Asked::Accept => (format!("Pair with {name}?"), None),
        Asked::Service(_) => (format!("Let {name} use a service here?"), None),
        Asked::Pin => (format!("Type the PIN for {name}"), None),
        Asked::Passkey => (format!("Type the passkey {name} shows"), None),
        Asked::Show(code) => (format!("Type this code on {name}"), Some(code.clone())),
    }
}

/// What the tile says and does: lit while the adapter is on, with the
/// connected device's name; a press switches it.
fn tile(bar: &Bar) -> Tile {
    let state = &bar.control.bluetooth;
    let on = powered(state);
    let connected: Vec<&Device> = devices(state).iter().filter(|device| device.connected).collect();
    let line = match (&state.blue, connected.as_slice()) {
        (Blue::Absent | Blue::NoAdapter, _) => "Not available".to_owned(),
        _ if !on => "Off".to_owned(),
        (_, []) => "On".to_owned(),
        (_, [one]) => one.name.clone(),
        (_, many) => format!("{} devices", many.len()),
    };
    Tile {
        on,
        pending: state.power.is_some(),
        line,
        press: matches!(state.blue, Blue::Up(_)).then(|| say(Msg::Power(!on))),
    }
}

/// A line of small, quiet words.
fn note(text: impl Into<String>, key: impl std::hash::Hash) -> El<Sent> {
    El::text(text, Type::Small)
        .ink(Ink::OnSurfaceVariant)
        .ellipsis()
        .key(key)
        .width(Size::Fill(1.0))
        .height(Size::Fixed(LINE))
}

/// A device's row: its icon, its name and what it is doing, and what can be
/// done with it.
fn row(state: &State, device: &Device) -> El<Sent> {
    let path = device.path.as_str();
    let busy = doing(state, path).is_some();
    let words = El::column(
        2.0,
        vec![
            El::text(device.name.clone(), Type::Body).ellipsis(),
            El::text(line(state, device), Type::Small)
                .ink(Ink::OnSurfaceVariant)
                .ellipsis(),
        ],
    )
    .width(Size::Fill(1.0));
    let (label, msg) = if !device.paired {
        ("Pair", Msg::Pair(path.to_owned()))
    } else if device.connected {
        ("Disconnect", Msg::Disconnect(path.to_owned()))
    } else {
        ("Connect", Msg::Connect(path.to_owned()))
    };
    let mut parts = vec![
        El::icon("bluetooth"),
        words,
        El::button(label, ButtonStyle::Tonal, (!busy).then(|| say(msg)))
            .pending(busy)
            .key(("bluetooth:act", path)),
    ];
    if device.paired {
        let forget = (!busy).then(|| say(Msg::Forget(path.to_owned())));
        parts.push(El::button("Forget", ButtonStyle::Text, forget).key(("bluetooth:forget", path)));
    }
    El::row(8.0, parts)
        .key(("bluetooth:device", path))
        .height(Size::Fixed(ROW))
}

/// Audio profile switcher chips (A2DP / HFP-HSP / Off) shown beneath a
/// connected Bluetooth audio device when PipeWire offers multiple profiles.
fn profile_rows(state: &State, card: &BtCard, faint: Ink) -> Vec<(El<Sent>, f32)> {
    let active = state
        .profile_asked
        .filter(|(id, _)| *id == card.id)
        .map(|(_, idx)| idx)
        .or(card.active);
    let mut rows = Vec::new();
    for chunk in card.profiles.chunks(3) {
        let mut chips: Vec<El<Sent>> = chunk
            .iter()
            .map(|profile| {
                let selected = active == Some(profile.index);
                let pending = state.profile_asked == Some((card.id, profile.index));
                let on_press = (!selected).then(|| say(Msg::Profile(card.id, profile.index)));
                El::press(
                    0.0,
                    vec![
                        El::spacer(),
                        El::text(profile.short_label(), Type::Small)
                            .ink(if selected { Ink::Primary } else { faint })
                            .ellipsis(),
                        El::spacer(),
                    ],
                    on_press,
                )
                .pill()
                .selected(selected)
                .pending(pending)
                .padding(Edges::xy(8.0, 4.0))
                .tooltip(profile.description.clone())
                .width(Size::Fill(1.0))
                .key(("bluetooth:profile", card.id, profile.index))
            })
            .collect();
        while chips.len() < 3 && card.profiles.len() > 3 {
            chips.push(El::spacer().width(Size::Fill(1.0)));
        }
        rows.push((
            El::row(4.0, chips)
                .padding(Edges {
                    left: 28.0,
                    ..Edges::default()
                })
                .width(Size::Fill(1.0))
                .height(Size::Fixed(PROFILE_ROW)),
            PROFILE_ROW,
        ));
    }
    rows
}

/// The pairing's question: its words, the code or a field to type it, and
/// the answers; each part with how tall it is.
fn asking(state: &State, prompt: &Prompt) -> Vec<(El<Sent>, f32)> {
    let (words, code) = question(state, prompt);
    let mut parts = vec![(
        El::text(words, Type::Body)
            .ellipsis()
            .key("bluetooth:question")
            .width(Size::Fill(1.0))
            .height(Size::Fixed(LINE)),
        LINE,
    )];
    if let Some(code) = code {
        let code = El::text(code, Type::Headline)
            .tabular()
            .key("bluetooth:code")
            .height(Size::Fixed(BUTTONS));
        parts.push((code, BUTTONS));
    }
    let typed = matches!(prompt.asked, Asked::Pin | Asked::Passkey);
    if typed {
        let field = El::field(state.code.clone(), "Code", Some(|code: String| say(Msg::Code(code))))
            .on_submit(say(Msg::Answer(true)))
            .key("bluetooth:pin")
            .width(Size::Fill(1.0))
            .height(Size::Fixed(BUTTONS));
        parts.push((field, BUTTONS));
    }
    let mut answers = vec![El::button("Cancel", ButtonStyle::Text, Some(say(Msg::Answer(false))))];
    if !matches!(prompt.asked, Asked::Show(_)) {
        let yes = if typed { "Pair" } else { "Yes" };
        answers.push(El::button(yes, ButtonStyle::Filled, Some(say(Msg::Answer(true)))));
    }
    let answers = El::row(8.0, answers)
        .key("bluetooth:answers")
        .height(Size::Fixed(BUTTONS));
    parts.push((answers, BUTTONS));
    parts
}

/// The page's parts, each with how tall it is.
fn parts(bar: &Bar) -> Vec<(El<Sent>, f32)> {
    let state = &bar.control.bluetooth;
    let on = powered(state);
    let switch = El::row(
        8.0,
        vec![
            El::text("Bluetooth", Type::Body).width(Size::Fill(1.0)),
            El::toggle(
                on,
                state.power.is_some(),
                matches!(state.blue, Blue::Up(_)).then(|| say(Msg::Power(!on))),
            ),
        ],
    )
    .key("bluetooth:switch")
    .height(Size::Fixed(SWITCH));
    let mut parts = vec![(switch, SWITCH)];
    match &state.blue {
        Blue::Absent => parts.push((note("Bluetooth isn't running", "bluetooth:absent"), LINE)),
        Blue::NoAdapter => parts.push((note("No Bluetooth adapter", "bluetooth:absent"), LINE)),
        Blue::Up(_) if !on => {}
        Blue::Up(radio) => {
            if let Some(prompt) = &state.prompt {
                parts.extend(asking(state, prompt));
            }
            let faint = Ink::Own(bar.theme.colors.on_surface.alpha(0.62));
            let (paired, nearby) = lists(state);
            if !paired.is_empty() {
                parts.push((note("Devices", "bluetooth:paired"), LINE));
                for device in paired {
                    parts.push((row(state, device), ROW));
                    if let Some(card) = card_for(state, device)
                        && card.profiles.len() > 1
                    {
                        parts.extend(profile_rows(state, card, faint));
                    }
                }
            }
            if radio.discovering || !nearby.is_empty() {
                parts.push((note("Available", "bluetooth:nearby"), LINE));
                if nearby.is_empty() {
                    parts.push((note("Looking for devices…", "bluetooth:looking"), LINE));
                }
                parts.extend(nearby.into_iter().map(|device| (row(state, device), ROW)));
            }
            // What failed of a device no longer listed is said on its own.
            if let Some((path, why)) = &state.failed
                && device(state, path).is_none()
            {
                parts.push((note(why.clone(), "bluetooth:failed").ink(Ink::Error), LINE));
            }
        }
    }
    parts
}

/// The page under its title.
fn view(bar: &Bar) -> El<Sent> {
    let parts = parts(bar).into_iter().map(|(part, _)| part).collect();
    El::column(GAP, parts).padding(Edges::all(PAD)).width(Size::Fill(1.0))
}

/// All of it, for the dump and `yokoso msg control bluetooth`.
fn dump(bar: &Bar) -> Value {
    let state = &bar.control.bluetooth;
    let tile = tile(bar);
    let (paired, nearby) = lists(state);
    let device = |device: &Device| {
        let card = card_for(state, device).map(|card| {
            json!({
                "id": card.id,
                "active": card.active,
                "profiles": card.profiles.iter().map(|p| json!({
                    "index": p.index,
                    "name": p.name,
                    "label": p.short_label(),
                    "description": p.description,
                })).collect::<Vec<_>>(),
            })
        });
        json!({
            "path": device.path,
            "address": device.address,
            "name": device.name,
            "icon": device.icon,
            "paired": device.paired,
            "trusted": device.trusted,
            "connected": device.connected,
            "rssi": device.rssi,
            "battery": device.battery,
            "busy": doing(state, &device.path),
            "line": line(state, device),
            "audio_card": card,
        })
    };
    let (blue, discovering) = match &state.blue {
        Blue::Absent => ("absent", false),
        Blue::NoAdapter => ("no-adapter", false),
        Blue::Up(radio) => ("up", radio.discovering),
    };
    json!({
        "tile": { "line": tile.line, "on": tile.on, "pending": tile.pending },
        "state": blue,
        "powered": powered(state),
        "discovering": discovering,
        "shown": state.shown,
        "paired": paired.into_iter().map(device).collect::<Vec<_>>(),
        "nearby": nearby.into_iter().map(device).collect::<Vec<_>>(),
        "devices": devices(state).iter().map(device).collect::<Vec<_>>(),
        "prompt": state.prompt.as_ref().map(|prompt| {
            let (words, code) = question(state, prompt);
            json!({ "device": prompt.device, "question": words, "code": code, "typed": state.code })
        }),
        "failed": state.failed.as_ref().map(|(device, why)| json!({ "device": device, "why": why })),
    })
}

/// What `words` after `yokoso msg control bluetooth` ask for, as the
/// page's controls would send it; None for nothing but a look.
pub fn asked(state: &State, words: &[String]) -> Result<Option<Msg>, String> {
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let path = |address: &str| {
        devices(state)
            .iter()
            .find(|device| device.address.eq_ignore_ascii_case(address))
            .map(|device| device.path.clone())
            .ok_or_else(|| format!("no device {address}"))
    };
    let msg = match words[..] {
        [] | ["list"] => return Ok(None),
        ["power", "on"] => Msg::Power(true),
        ["power", "off"] => Msg::Power(false),
        ["connect", address] => Msg::Connect(path(address)?),
        ["disconnect", address] => Msg::Disconnect(path(address)?),
        ["pair", address] => Msg::Pair(path(address)?),
        ["forget", address] => Msg::Forget(path(address)?),
        ["profile", address, index] => {
            let index = index
                .parse::<u32>()
                .map_err(|_| format!("profile index must be a number, not {index}"))?;
            let dev = devices(state)
                .iter()
                .find(|device| device.address.eq_ignore_ascii_case(address))
                .ok_or_else(|| format!("no device {address}"))?;
            let card = card_for(state, dev).ok_or_else(|| format!("no audio profiles for {address}"))?;
            if !card.profiles.iter().any(|p| p.index == index) {
                return Err(format!("no profile {index} for {address}"));
            }
            Msg::Profile(card.id, index)
        }
        ["pin", code] => Msg::Code(code.to_owned()),
        ["confirm", "yes"] => Msg::Answer(true),
        ["confirm", "no"] => Msg::Answer(false),
        _ => {
            return Err("control bluetooth [list | power on|off | discover on|off | \
                        connect|disconnect|pair|forget <address> | profile <address> <index> | pin <code> | confirm yes|no]"
                .into());
        }
    };
    match state.blue {
        _ if matches!(msg, Msg::Code(_) | Msg::Answer(_)) => Ok(Some(msg)),
        Blue::Up(_) => Ok(Some(msg)),
        Blue::Absent => Err("Bluetooth isn't running".into()),
        Blue::NoAdapter => Err("No Bluetooth adapter".into()),
    }
}

/// What `yokoso msg control bluetooth` answers: all the page says, after
/// doing what the words ask. `discover on|off` stands in for the page
/// coming on screen and going.
pub fn answer(bar: &mut Bar, ui: &mut Ui<Bar>, words: &[String]) -> Result<Value, String> {
    match words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["discover", on @ ("on" | "off")] => shown(bar, on == "on"),
        _ => {
            if let Some(msg) = asked(&bar.control.bluetooth, words)? {
                update(bar, ui, &msg);
            }
        }
    }
    Ok(dump(bar))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bluez::Radio;

    fn gadget(at: &str, name: &str, paired: bool, connected: bool) -> Device {
        Device {
            path: format!("/org/bluez/hci0/dev_{at}"),
            address: format!("AA:00:00:00:00:{at}"),
            name: name.to_owned(),
            named: true,
            icon: "audio-headset".into(),
            paired,
            trusted: paired,
            connected,
            rssi: None,
            battery: None,
        }
    }

    /// A page over an adapter with `devices`, and what it asks of BlueZ.
    fn up(powered: bool, discovering: bool, devices: Vec<Device>) -> (State, async_channel::Receiver<Ask>) {
        let (asks, heard) = async_channel::unbounded();
        let state = State {
            blue: Blue::Up(Radio {
                path: "/org/bluez/hci0".into(),
                powered,
                discovering,
                devices,
            }),
            asks: Some(asks),
            ..State::default()
        };
        (state, heard)
    }

    fn words(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn paired_devices_are_listed_and_nearby_ones_only_while_it_looks() {
        let devices = vec![
            gadget("01", "Buds", true, true),
            gadget("02", "Speaker", false, false),
            Device {
                named: false,
                ..gadget("03", "AA:00:00:00:00:03", false, false)
            },
        ];
        let (state, _) = up(true, false, devices.clone());
        let (paired, nearby) = lists(&state);
        assert_eq!(paired.len(), 1);
        assert!(nearby.is_empty());
        let (state, _) = up(true, true, devices);
        let (_, nearby) = lists(&state);
        // One with no name is only an address: not worth a row.
        let names: Vec<&str> = nearby.iter().map(|device| device.name.as_str()).collect();
        assert_eq!(names, ["Speaker"]);
    }

    #[test]
    fn a_row_says_what_is_under_way_what_failed_and_the_battery() {
        let mut buds = gadget("01", "Buds", true, true);
        buds.battery = Some(80);
        let (mut state, heard) = up(true, false, vec![buds.clone()]);
        assert_eq!(line(&state, &buds), "Connected, battery 80%");
        act(&mut state, &Msg::Disconnect(buds.path.clone()));
        assert_eq!(heard.try_recv(), Ok(Ask::Disconnect(buds.path.clone())));
        assert_eq!(line(&state, &buds), "Disconnecting…, battery 80%");
        take(
            &mut state,
            Said::Done {
                device: buds.path.clone(),
                what: "disconnect",
                error: Some("Couldn't reach it".into()),
            },
        );
        assert_eq!(line(&state, &buds), "Couldn't reach it");
        // Asked again, what failed is no more said.
        act(&mut state, &Msg::Connect(buds.path.clone()));
        assert_eq!(line(&state, &buds), "Connecting…, battery 80%");
        take(
            &mut state,
            Said::Done {
                device: buds.path.clone(),
                what: "connect",
                error: None,
            },
        );
        assert_eq!(line(&state, &buds), "Connected, battery 80%");
    }

    #[test]
    fn the_answer_to_a_question_goes_by_its_kind() {
        let (mut state, heard) = up(true, true, vec![gadget("02", "Keyboard", false, false)]);
        let device = "/org/bluez/hci0/dev_02".to_owned();
        let prompt = |asked| {
            Said::Prompt(Some(Prompt {
                device: device.clone(),
                asked,
            }))
        };
        take(&mut state, prompt(Asked::Pin));
        act(&mut state, &Msg::Code("0000".into()));
        act(&mut state, &Msg::Answer(true));
        assert_eq!(heard.try_recv(), Ok(Ask::Answer(Reply::Code("0000".into()))));
        assert_eq!(state.prompt, None);
        take(&mut state, prompt(Asked::Confirm("123456".into())));
        assert_eq!(
            question(&state, state.prompt.as_ref().expect("a question")),
            ("Is this the code Keyboard shows?".to_owned(), Some("123456".to_owned()))
        );
        act(&mut state, &Msg::Answer(false));
        assert_eq!(heard.try_recv(), Ok(Ask::Answer(Reply::No)));
        // A code shown to type on the device is called off, not answered.
        take(&mut state, prompt(Asked::Show("654321".into())));
        act(&mut state, &Msg::Answer(false));
        assert_eq!(heard.try_recv(), Ok(Ask::CancelPair(device.clone())));
        // With no question, an answer is nothing.
        act(&mut state, &Msg::Answer(true));
        assert!(heard.try_recv().is_err());
    }

    #[test]
    fn discovery_runs_only_while_the_page_shows_and_the_adapter_is_on() {
        let (mut state, heard) = up(true, false, Vec::new());
        state.shown = true;
        discovery(&mut state);
        assert_eq!(heard.try_recv(), Ok(Ask::Discover(true)));
        // Asked once, not again while BlueZ is on its way.
        discovery(&mut state);
        assert!(heard.try_recv().is_err());
        state.shown = false;
        discovery(&mut state);
        assert_eq!(heard.try_recv(), Ok(Ask::Discover(false)));
        // Off, nothing is looked for.
        let (mut off, heard) = up(false, false, Vec::new());
        off.shown = true;
        discovery(&mut off);
        assert!(heard.try_recv().is_err());
        // Looking that another started is not this page's to stop.
        let (mut theirs, heard) = up(true, true, Vec::new());
        let blue = theirs.blue.clone();
        take(&mut theirs, Said::State(blue));
        assert!(heard.try_recv().is_err());
    }

    #[test]
    fn with_no_bluez_nothing_is_asked_to_be_done_later() {
        let (mut state, heard) = up(true, false, vec![gadget("01", "Buds", true, false)]);
        take(&mut state, Said::State(Blue::Absent));
        assert!(asked(&state, &words(&["power", "on"])).is_err());
        act(&mut state, &Msg::Power(true));
        act(&mut state, &Msg::Connect("/org/bluez/hci0/dev_01".into()));
        assert!(heard.try_recv().is_err());
        assert_eq!(state.power, None);
        assert!(state.busy.is_empty());
    }

    #[test]
    fn the_power_asked_for_is_shown_until_bluez_says() {
        let (mut state, _) = up(true, false, vec![gadget("01", "Buds", true, true)]);
        assert!(powered(&state));
        state.power = Some(false);
        assert!(!powered(&state));
        take(&mut state, Said::State(Blue::Absent));
        assert_eq!(state.power, None);
        assert!(!powered(&state));
    }

    #[test]
    fn devices_are_asked_for_by_address() {
        let (state, _) = up(true, false, vec![gadget("01", "Buds", true, false)]);
        assert_eq!(asked(&state, &[]), Ok(None));
        assert_eq!(asked(&state, &words(&["list"])), Ok(None));
        assert_eq!(
            asked(&state, &words(&["connect", "aa:00:00:00:00:01"])),
            Ok(Some(Msg::Connect("/org/bluez/hci0/dev_01".into())))
        );
        assert_eq!(asked(&state, &words(&["power", "off"])), Ok(Some(Msg::Power(false))));
        assert_eq!(asked(&state, &words(&["confirm", "yes"])), Ok(Some(Msg::Answer(true))));
        assert!(asked(&state, &words(&["pair", "AA:00:00:00:00:09"])).is_err());
        assert!(asked(&state, &words(&["dance"])).is_err());
    }

    #[test]
    fn audio_profiles_attach_to_connected_device_and_clear_pending() {
        let buds = gadget("01", "Buds", true, true);
        let (mut state, _) = up(true, false, vec![buds.clone()]);
        let card = BtCard {
            id: 91,
            address: "AA:00:00:00:00:01".into(),
            active: Some(2),
            profiles: vec![
                pw::CardProfile {
                    index: 2,
                    name: "a2dp-sink-ldac".into(),
                    description: "A2DP LDAC".into(),
                },
                pw::CardProfile {
                    index: 3,
                    name: "headset-head-unit-msbc".into(),
                    description: "HFP mSBC".into(),
                },
            ],
        };
        set_cards(&mut state, vec![card.clone()]);
        assert_eq!(card_for(&state, &buds), Some(&card));
        assert_eq!(
            asked(&state, &words(&["profile", "aa:00:00:00:00:01", "3"])),
            Ok(Some(Msg::Profile(91, 3)))
        );
        assert!(asked(&state, &words(&["profile", "aa:00:00:00:00:01", "99"])).is_err());
        state.profile_asked = Some((91, 3));
        let mut updated = card;
        updated.active = Some(3);
        set_cards(&mut state, vec![updated]);
        assert_eq!(state.profile_asked, None);
    }
}
