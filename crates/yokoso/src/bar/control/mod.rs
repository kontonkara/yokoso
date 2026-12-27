//! The control center: a panel from the bar with the quick sliders, a grid
//! of tiles, and a details page behind a tile's arrow. The pages are a
//! registry: each is a module of its own beside this one, with a place here
//! kept for it, so that writing one changes nothing outside its own file.
//!
//! A page's module has, by these names: `State` (what it keeps, in
//! `bar.control`), `Msg` (what its controls send, wrapped by its `say`),
//! `Heard` (what its service sends from its thread, as
//! `Message::Control(Heard::…)`), `page()` (the page, or None while there is
//! none), `start()` (its listeners), `heard()` and `update()`. After either
//! of the last two the open control center is built anew, and grows or
//! shrinks to the page.

pub mod bluetooth;
pub mod displays;
pub mod night;
pub mod power;
pub mod probe;
pub mod sound;
pub mod wifi;

use std::time::Duration;

use serde_json::{Value, json};
use yokoso_ui::{
    Rect,
    app::{OutputId, Ui},
    calloop::timer::{TimeoutAction, Timer},
    el::{Align, Edges, El, Ink, Size, TileEl, Type},
};

use super::{Bar, Message, Msg as Sent, Place, popup};
use crate::{config::Module, nm, pw, rfkill};

/// A details page: what a tile's arrow opens, over the tiles.
pub struct Page {
    /// The word it is asked for by: `yokoso control open wifi`.
    pub id: &'static str,
    /// Its title, beside the way back.
    pub title: &'static str,
    /// What it shows under its title, from the shell as it is now.
    pub view: fn(&Bar) -> El<Sent>,
    /// What its tile says and does, where it knows better than the shell.
    pub tile: Option<fn(&Bar) -> Tile>,
    /// What the dump says of it, for tests.
    pub dump: fn(&Bar) -> Value,
}

/// What a tile says and does.
pub struct Tile {
    pub on: bool,
    /// Asked to change, not yet confirmed.
    pub pending: bool,
    /// The line under its name: "On", a network's name.
    pub line: String,
    /// What a press on it sends; None where there is nothing to switch.
    pub press: Option<Sent>,
}

/// What the control center's controls send, its pages' among them.
#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    /// Opened at a page, or at its tiles, out of a part of the bar; put
    /// away if that is what it shows.
    Open(Option<&'static str>, &'static str),
    /// Into a page, by its tile's arrow; back to the tiles.
    Page(&'static str),
    Back,
    /// The volume, in percent; muted or heard again.
    Volume(f32),
    Mute,
    /// The backlight, a share of its most.
    Brightness(f32),
    /// Airplane mode, keeping the session awake, and game mode: switched.
    Airplane,
    Awake,
    Game,
    /// User-defined `[[control.custom]]` tile pressed, by its id.
    Custom(String),
    Wifi(wifi::Msg),
    Bluetooth(bluetooth::Msg),
    Sound(sound::Msg),
    Power(power::Msg),
    Night(night::Msg),
    Displays(displays::Msg),
    Probe(probe::Msg),
}

/// Parsed state of a user-defined `[[control.custom]]` tile.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CustomState {
    pub on: bool,
    pub line: String,
}

/// What the pages' services send, each from a thread of its own.
// A page not written yet hears nothing.
#[allow(dead_code)]
pub enum Heard {
    /// What logind gave to keep the session awake by, or nothing.
    Awake(Option<zbus::OwnedFd>),
    /// Refreshed state of a user-defined `[[control.custom]]` tile.
    Custom(String, CustomState),
    Wifi(wifi::Heard),
    Bluetooth(bluetooth::Heard),
    Sound(sound::Heard),
    Power(power::Heard),
    Night(night::Heard),
    Displays(displays::Heard),
    Probe(probe::Heard),
}

/// What the control center keeps: each page's own state, and its tiles'.
// A page not written yet keeps nothing it reads.
#[allow(dead_code)]
#[derive(Default)]
pub struct Control {
    pub wifi: wifi::State,
    pub bluetooth: bluetooth::State,
    pub sound: sound::State,
    pub power: power::State,
    pub night: night::State,
    pub displays: displays::State,
    pub probe: probe::State,
    /// Airplane mode as it was asked for, until the radios say so.
    airplane_asked: Option<bool>,
    /// What keeps the session awake while held: logind's inhibitor. And
    /// whether it was asked for, and not yet given.
    awake: Option<zbus::OwnedFd>,
    awake_asked: bool,
    /// Latest polled state and pending click flags for `[[control.custom]]`.
    custom: std::collections::HashMap<String, CustomState>,
    custom_pending: std::collections::HashSet<String>,
}

impl Control {
    /// Whether the session is kept awake by its tile.
    pub fn awake(&self) -> bool {
        self.awake.is_some()
    }
}

/// The words the pages are asked for by, written yet or not.
const IDS: [&str; 6] = ["wifi", "bluetooth", "sound", "power", "night", "displays"];
/// A slider's row and a page's head: how tall each is.
const ROW: f32 = 34.0;
const HEAD: f32 = 36.0;
/// A page's way back is drawn this large, its arrow easy to hit.
const BACK: f32 = 24.0;
/// How long a tile waits on the system before it says what is again.
const PATIENCE: Duration = Duration::from_secs(3);

/// The pages there are, in the order of their tiles.
pub fn pages() -> Vec<Page> {
    [
        wifi::page(),
        bluetooth::page(),
        sound::page(),
        power::page(),
        night::page(),
        displays::page(),
        probe::page(),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// The page asked for by `id`, if it is written.
pub fn page(id: &str) -> Option<Page> {
    pages().into_iter().find(|page| page.id == id)
}

/// Starts what the pages listen to.
pub fn start(ui: &mut Ui<Bar>, bar: &mut Bar) {
    wifi::start(ui, bar);
    bluetooth::start(ui, bar);
    sound::start(ui, bar);
    power::start(ui, bar);
    night::start(ui, bar);
    displays::start(ui, bar);
    probe::start(ui, bar);
}

/// Takes in what a page's service said.
pub fn heard(bar: &mut Bar, ui: &mut Ui<Bar>, heard: Heard) {
    match heard {
        Heard::Awake(held) => {
            bar.control.awake_asked = false;
            bar.control.awake = if bar.idle.awake { held } else { None };
        }
        Heard::Custom(id, state) => {
            bar.control.custom_pending.remove(&id);
            bar.control.custom.insert(id, state);
        }
        Heard::Wifi(heard) => wifi::heard(bar, ui, heard),
        Heard::Bluetooth(heard) => bluetooth::heard(bar, ui, heard),
        Heard::Sound(heard) => sound::heard(bar, ui, heard),
        Heard::Power(heard) => power::heard(bar, ui, heard),
        Heard::Night(heard) => night::heard(bar, ui, heard),
        Heard::Displays(heard) => displays::heard(bar, ui, heard),
        Heard::Probe(heard) => probe::heard(bar, ui, heard),
    }
    refresh(bar, ui);
}

/// Does what a control asks, on the screen `output`.
pub fn act(bar: &mut Bar, ui: &mut Ui<Bar>, output: Option<OutputId>, msg: &Msg) {
    match msg {
        Msg::Open(page, part) => {
            if let Some(output) = output {
                open(bar, ui, output, *page, part, true);
            }
            return;
        }
        Msg::Page(id) => return go(bar, ui, Some(*id)),
        Msg::Back => return go(bar, ui, None),
        // What these change shows once the system says it has.
        Msg::Volume(percent) => return pw::set_volume(*percent, bar.config.bar.sound.max),
        Msg::Mute => return pw::toggle_mute(),
        Msg::Brightness(level) => return crate::backlight::set(*level),
        Msg::Airplane => {
            let wanted = !bar.airplane;
            bar.control.airplane_asked = Some(wanted);
            rfkill::set_airplane(wanted);
            // Not heard of in a while, it was refused: the tile says what is.
            let _ = ui.handle().insert_source(Timer::from_duration(PATIENCE), |_, _, app| {
                if app.shell.control.airplane_asked.take().is_some() {
                    refresh(&mut app.shell, &mut app.ui);
                }
                TimeoutAction::Drop
            });
        }
        Msg::Awake => {
            set_awake(bar, ui, !bar.idle.awake);
            return;
        }
        Msg::Game => {
            bar.set_game_manual(ui, !bar.game_manual);
            return;
        }
        Msg::Custom(id) => {
            click_custom(bar, ui, id);
            return;
        }
        Msg::Wifi(msg) => wifi::update(bar, ui, msg),
        Msg::Bluetooth(msg) => bluetooth::update(bar, ui, msg),
        Msg::Sound(msg) => sound::update(bar, ui, msg),
        Msg::Power(msg) => power::update(bar, ui, msg),
        Msg::Night(msg) => night::update(bar, ui, msg),
        Msg::Displays(msg) => displays::update(bar, ui, msg),
        Msg::Probe(msg) => probe::update(bar, ui, msg),
    }
    refresh(bar, ui);
}

/// Turns Keep Awake on or off: updates `bar.idle.awake` and the compositor's
/// idle timers immediately, and holds or drops a logind `idle` inhibitor.
pub fn set_awake(bar: &mut Bar, ui: &mut Ui<Bar>, awake: bool) {
    bar.idle.awake = awake;
    bar.idle_count(ui);
    if awake {
        if bar.control.awake.is_none() && !bar.control.awake_asked {
            bar.control.awake_asked = true;
            let sender = ui.sender();
            let spawned = std::thread::Builder::new().name("awake".into()).spawn(move || {
                let held = zbus::block_on(inhibit());
                if let Err(error) = &held {
                    tracing::warn!(%error, "logind did not keep the session awake");
                }
                let _ = sender.send(Message::Control(Heard::Awake(held.ok())));
            });
            if spawned.is_err() {
                bar.control.awake_asked = false;
            }
        }
    } else {
        bar.control.awake = None;
    }
    refresh(bar, ui);
}

/// Asks logind to hold the session's idleness back: for as long as what it
/// gives is kept.
async fn inhibit() -> zbus::Result<zbus::OwnedFd> {
    let bus = zbus::Connection::system().await?;
    let reply = bus
        .call_method(
            Some("org.freedesktop.login1"),
            "/org/freedesktop/login1",
            Some("org.freedesktop.login1.Manager"),
            "Inhibit",
            &("idle", "yokoso", "Kept awake by its tile", "block"),
        )
        .await?;
    reply.body().deserialize()
}

/// The bar's button for the control center.
pub fn part(pad: Edges, open: bool) -> El<Sent> {
    El::press(
        0.0,
        vec![El::icon("tune")],
        Some(Sent::Control(Msg::Open(None, "control"))),
    )
    .selected(open)
    .key("control")
    .padding(pad)
    .height(Size::Fill(1.0))
    .tooltip("Control center")
}

/// What a click on a part of the bar opens here, where its config gives it
/// no command of its own.
pub fn opened_by(module: Module) -> Option<Sent> {
    let (page, part) = match module {
        Module::Network => ("wifi", "network"),
        Module::Sound => ("sound", "sound"),
        Module::Battery => ("power", "battery"),
        Module::Privacy => ("sound", "privacy"),
        _ => return None,
    };
    Some(Sent::Control(Msg::Open(Some(page), part)))
}

/// `yokoso control toggle|open|close [page]`.
pub fn ask(bar: &mut Bar, ui: &mut Ui<Bar>, words: &[String]) -> Result<Value, String> {
    let page = match words.get(1) {
        Some(word) => Some(
            IDS.into_iter()
                .chain(pages().iter().map(|page| page.id))
                .find(|id| *id == word.as_str())
                .ok_or_else(|| format!("no page {word}: one of {}", IDS.join(", ")))?,
        ),
        None => None,
    };
    let toggle = match words.first().map(String::as_str) {
        Some("toggle") | None => true,
        Some("open") => false,
        Some("close") => {
            if showing(bar).is_some() {
                bar.close(ui);
            }
            return Ok(json!(null));
        }
        Some(other) => return Err(format!("toggle, open or close, not {other}")),
    };
    if toggle && page.is_none() && showing(bar).is_some() {
        bar.close(ui);
        return Ok(json!(null));
    }
    let shown = showing(bar).map(|(output, _)| output);
    let first = bar.screens.borrow().keys().next().copied();
    let output = shown
        .or_else(|| bar.focused_output())
        .or(first)
        .ok_or("no screen to show it on")?;
    let part = match page {
        Some("wifi") => "network",
        Some("power") => "battery",
        Some("sound") => "sound",
        _ => "control",
    };
    open(bar, ui, output, page, part, toggle);
    Ok(json!(null))
}

/// Whether the control center is currently open on the displays sub-page.
pub fn showing_displays(bar: &Bar) -> bool {
    matches!(showing(bar), Some((_, Some("displays"))))
}

/// The screen it is open on, and the page it shows there.
fn showing(bar: &Bar) -> Option<(OutputId, Option<&'static str>)> {
    let open = bar.popup.as_ref().filter(|open| open.panel.open)?;
    match &open.shows {
        popup::Shows::Control { page, .. } => Some((open.output, *page)),
        _ => None,
    }
}

/// Opens it on `output` at `page`, or at its tiles, out of the bar's part
/// `part`; open there already, it goes over to the page. With `toggle`,
/// showing just that puts it away.
fn open(bar: &mut Bar, ui: &mut Ui<Bar>, output: OutputId, page: Option<&'static str>, part: &str, toggle: bool) {
    // A page not written yet: the tiles.
    let page = page.filter(|id| self::page(id).is_some());
    let mut part = part.to_owned();
    if let Some(open) = bar
        .popup
        .as_ref()
        .filter(|open| open.panel.open && open.output == output)
        && let popup::Shows::Control {
            page: shown,
            part: from,
            ..
        } = &open.shows
    {
        if *shown == page {
            if toggle {
                bar.close(ui);
            }
            return;
        }
        // It stays where it grew from.
        part = from.clone();
    }
    // Out of the part asked, else another of those that open it, else the
    // bar's end.
    if bar.part_on_screen(output, &part).is_none() {
        let other = ["control", "sound", "network", "battery"]
            .into_iter()
            .find(|key| bar.part_on_screen(output, key).is_some());
        match (other, bar.bar_on_screen(output)) {
            (Some(other), _) => part = other.to_owned(),
            (None, Some(strip)) => {
                bar.menu_here = Some(Rect::new(strip.right() - 24.0, strip.y, 1.0, strip.h));
                part = popup::HERE.to_owned();
            }
            (None, None) => return,
        }
    }
    // Over to a page, it comes from the right; back to the tiles, from the
    // left.
    let side = match (showing(bar), page) {
        (Some((on, _)), Some(_)) if on == output => 1.0,
        (Some((on, Some(_))), None) if on == output => -1.0,
        _ => 0.0,
    };
    bar.show(ui, output, popup::Shows::Control { page, part });
    if let Some(open) = &mut bar.popup {
        open.panel.slide_from(side);
    }
    if page.is_none() {
        poll_custom(bar, ui);
    }
    if page == Some("displays") {
        displays::refresh(bar, ui);
    }
}

fn parse_custom_state(ok: bool, stdout: &str) -> CustomState {
    let trimmed = stdout.trim();
    if trimmed.starts_with('{')
        && let Ok(val) = serde_json::from_str::<Value>(trimmed)
        && let Some(obj) = val.as_object()
    {
        let on = obj.get("on").and_then(Value::as_bool).unwrap_or(ok);
        let line = obj
            .get("line")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or_else(|| if on { "On" } else { "Off" }.to_owned(), str::to_owned);
        return CustomState { on, line };
    }
    let line = trimmed
        .lines()
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or_else(|| if ok { "On" } else { "Off" }.to_owned(), str::to_owned);
    CustomState { on: ok, line }
}

fn run_custom_state(cmd: &str) -> CustomState {
    let out = std::process::Command::new("sh")
        .args(["-c", cmd])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output();
    match out {
        Ok(out) => parse_custom_state(out.status.success(), &String::from_utf8_lossy(&out.stdout)),
        Err(_) => CustomState {
            on: false,
            line: "Off".into(),
        },
    }
}

fn poll_custom(bar: &Bar, ui: &Ui<Bar>) {
    for tile in &bar.config.control.custom {
        if tile.id.is_empty() || tile.state.trim().is_empty() {
            continue;
        }
        let id = tile.id.clone();
        let cmd = tile.state.clone();
        let sender = ui.sender();
        std::thread::spawn(move || {
            let state = run_custom_state(&cmd);
            let _ = sender.send(Message::Control(Heard::Custom(id, state)));
        });
    }
}

fn click_custom(bar: &mut Bar, ui: &mut Ui<Bar>, id: &str) {
    let Some(tile) = bar.config.control.custom.iter().find(|t| t.id == id).cloned() else {
        return;
    };
    if tile.on_click.trim().is_empty() {
        return;
    }
    bar.control.custom_pending.insert(tile.id.clone());
    refresh(bar, ui);
    let sender = ui.sender();
    std::thread::spawn(move || {
        let _ = std::process::Command::new("sh")
            .args(["-c", &tile.on_click])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        let state = if tile.state.trim().is_empty() {
            CustomState::default()
        } else {
            run_custom_state(&tile.state)
        };
        let _ = sender.send(Message::Control(Heard::Custom(tile.id, state)));
    });
}

/// To `page`, or back to the tiles, where it is open.
fn go(bar: &mut Bar, ui: &mut Ui<Bar>, page: Option<&'static str>) {
    if let Some((output, _)) = showing(bar) {
        open(bar, ui, output, page, "control", false);
    }
}

/// The open control center built anew from the shell as it is now, grown or
/// shrunk to what it holds.
pub fn refresh(bar: &mut Bar, ui: &mut Ui<Bar>) {
    if bar.control.airplane_asked == Some(bar.airplane) {
        bar.control.airplane_asked = None;
    }
    let Some(open) = bar.popup.as_mut().filter(|open| open.panel.open) else {
        return;
    };
    if !matches!(open.shows, popup::Shows::Control { .. }) {
        return;
    }
    let output = open.output;
    open.stale = true;
    ui.dirty(Place::Popup(output));
}

/// What the control center shows of the shell's own state, beside its
/// pages': it is built anew as that changes, and only then.
#[derive(PartialEq)]
pub struct Seen {
    sound: pw::Sound,
    mix: crate::pw::mixer::Mix,
    brightness: Option<f32>,
    airplane: bool,
    game: bool,
    net: nm::Net,
    power: crate::upower::Power,
}

/// What it shows of the shell now; None while it is not open.
pub fn seen(bar: &Bar) -> Option<Seen> {
    showing(bar)?;
    Some(Seen {
        sound: bar.sound.clone(),
        mix: bar.control.sound.mix.clone(),
        brightness: bar.brightness,
        airplane: bar.airplane,
        game: bar.game_active(),
        net: bar.net.clone(),
        power: bar.power,
    })
}

/// Width of the control center popup in logical pixels.
pub fn width(bar: &Bar) -> f32 {
    bar.config.control.width.clamp(280.0, 720.0)
}

/// A tile as it shows: its place in the config, its look, and its page.
struct Shown {
    id: String,
    icon: &'static str,
    title: String,
    tile: Tile,
    /// The page its arrow opens, once that is written.
    page: Option<&'static str>,
}

/// The tiles the config asks for, in its order, followed by any custom tiles
/// not explicitly listed in `control.tiles`.
fn tiles(bar: &Bar) -> Vec<Shown> {
    let mut out: Vec<Shown> = bar.config.control.tiles.iter().filter_map(|id| tile(bar, id)).collect();
    for custom in &bar.config.control.custom {
        if !custom.id.is_empty()
            && !bar.config.control.tiles.iter().any(|id| id == &custom.id)
            && let Some(shown) = custom_tile(bar, custom)
        {
            out.push(shown);
        }
    }
    out
}

fn custom_tile(bar: &Bar, custom: &crate::config::CustomTile) -> Option<Shown> {
    if custom.id.is_empty() {
        return None;
    }
    let state = bar.control.custom.get(&custom.id);
    let on = state.is_some_and(|s| s.on);
    let line = state.map(|s| s.line.clone()).unwrap_or_default();
    let title = if custom.title.is_empty() {
        custom.id.clone()
    } else {
        custom.title.clone()
    };
    Some(Shown {
        id: custom.id.clone(),
        icon: crate::modes::icon(&custom.icon).unwrap_or("tune"),
        title,
        tile: Tile {
            on,
            pending: bar.control.custom_pending.contains(&custom.id),
            line,
            press: (!custom.on_click.trim().is_empty()).then(|| Sent::Control(Msg::Custom(custom.id.clone()))),
        },
        page: None,
    })
}

fn tile(bar: &Bar, id: &str) -> Option<Shown> {
    let on_off = |on: bool| if on { "On" } else { "Off" }.to_owned();
    // A page's own word on its tile; without it, what the shell knows.
    let paged = |id: &'static str, icon: &'static str, title: &'static str, known: Option<Tile>| {
        let page = self::page(id);
        let mut tile = page
            .as_ref()
            .and_then(|page| page.tile)
            .map(|tile| tile(bar))
            .or(known)
            .unwrap_or(Tile {
                on: false,
                pending: false,
                line: "Not available".into(),
                press: None,
            });
        // With nothing to switch, a press goes into the page.
        if tile.press.is_none() && page.is_some() {
            tile.press = Some(Sent::Control(Msg::Page(id)));
        }
        Shown {
            id: id.into(),
            icon,
            title: title.into(),
            tile,
            page: page.map(|page| page.id),
        }
    };
    Some(match id {
        "wifi" => {
            let known = match &bar.net {
                nm::Net::Up(network) => Some(Tile {
                    on: network.wireless,
                    pending: false,
                    line: match &network.link {
                        nm::Link::Wifi { ssid, .. } => ssid.clone(),
                        _ if network.wireless => "Not connected".into(),
                        _ => "Off".into(),
                    },
                    press: None,
                }),
                nm::Net::Unknown => None,
            };
            let off = matches!(&known, Some(tile) if !tile.on);
            paged(
                "wifi",
                if off { "wifi-off" } else { "wifi" },
                crate::lang::t(crate::lang::Phrase::Wifi),
                known,
            )
        }
        "bluetooth" => paged(
            "bluetooth",
            "bluetooth",
            crate::lang::t(crate::lang::Phrase::Bluetooth),
            None,
        ),
        "night" => paged("night", "moon", "Night light", None),
        "power" => paged("power", "bolt", "Power", None),
        "displays" => paged("displays", "screen", "Displays", None),
        "probe" if page("probe").is_some() => paged("probe", "tune", "Probe", None),
        "airplane" => Shown {
            id: "airplane".into(),
            icon: "airplane",
            title: crate::lang::t(crate::lang::Phrase::Airplane).into(),
            tile: Tile {
                on: bar.airplane,
                pending: bar.control.airplane_asked.is_some_and(|wanted| wanted != bar.airplane),
                line: on_off(bar.airplane),
                press: Some(Sent::Control(Msg::Airplane)),
            },
            page: None,
        },
        "awake" => Shown {
            id: "awake".into(),
            icon: "eye",
            title: crate::lang::t(crate::lang::Phrase::KeepAwake).into(),
            tile: Tile {
                on: bar.idle.awake,
                pending: false,
                line: on_off(bar.idle.awake),
                press: Some(Sent::Control(Msg::Awake)),
            },
            page: None,
        },
        "game" => {
            let active = bar.game_active();
            let line = if bar.game_manual {
                "On".into()
            } else if bar.game_auto {
                "Fullscreen".into()
            } else {
                "Off".into()
            };
            Shown {
                id: "game".into(),
                icon: "gamepad",
                title: crate::lang::t(crate::lang::Phrase::GameMode).into(),
                tile: Tile {
                    on: active,
                    pending: false,
                    line,
                    press: Some(Sent::Control(Msg::Game)),
                },
                page: None,
            }
        }
        other => {
            return bar
                .config
                .control
                .custom
                .iter()
                .find(|c| c.id == other)
                .and_then(|c| custom_tile(bar, c));
        }
    })
}

/// A round button of one icon, a slider's row tall.
fn round(icon: &'static str, key: &'static str, sends: Option<Sent>) -> El<Sent> {
    El::press(0.0, vec![El::icon(icon)], sends)
        .key(key)
        .width(Size::Fixed(ROW))
        .height(Size::Fixed(ROW))
}

/// A slider's row: what it is of, the slider, and room at its end for a
/// way into more.
fn level(start: El<Sent>, slider: El<Sent>, end: El<Sent>, gap: f32) -> El<Sent> {
    El::row(gap, vec![start, slider.width(Size::Fill(1.0)), end])
        .align(Align::Center)
        .width(Size::Fill(1.0))
        .height(Size::Fixed(ROW))
}

/// The head, the sliders, and the tiles.
fn home(bar: &Bar) -> Vec<El<Sent>> {
    let gap = bar.theme.sizes.gap;
    let room = || El::spacer().width(Size::Fixed(ROW)).height(Size::Fixed(ROW));
    let mut head = Vec::new();
    match &bar.power {
        crate::upower::Power::Battery(battery) => {
            let ink = super::battery::ink(battery, &bar.theme);
            let level = (battery.percentage as f32 / 100.0).clamp(0.0, 1.0);
            let mut parts = Vec::new();
            if matches!(battery.charge, crate::upower::Charge::Charging) {
                parts.push(El::icon("bolt").ink(ink));
            }
            parts.push(El::battery(level, ink));
            parts.push(
                El::text(super::battery::about(battery), Type::Label)
                    .ink(Ink::OnSurfaceVariant)
                    .ellipsis(),
            );
            head.push(
                El::press(6.0, parts, page("power").map(|_| Sent::Control(Msg::Page("power"))))
                    .padding(Edges::all(6.0))
                    .key("control:battery"),
            );
            head.push(El::spacer());
        }
        _ => {
            head.push(
                El::text("Control center", Type::Title)
                    .weight(600.0)
                    .width(Size::Fill(1.0))
                    .key("control:title"),
            );
        }
    }
    if bar.brightness.is_none() && page("displays").is_some() {
        head.push(
            El::press(
                0.0,
                vec![El::icon("screen").ink(Ink::OnSurfaceVariant)],
                Some(Sent::Control(Msg::Page("displays"))),
            )
            .padding(Edges::all(6.0))
            .tooltip("Displays")
            .key("control:displays"),
        );
    }
    head.push(
        El::press(
            0.0,
            vec![El::icon("tune").ink(Ink::OnSurfaceVariant)],
            Some(Sent::Settings("control")),
        )
        .padding(Edges::all(6.0))
        .tooltip("Control center settings")
        .key("control:settings"),
    );
    let mut rows = vec![
        El::row(gap, head)
            .align(Align::Center)
            .width(Size::Fill(1.0))
            .height(Size::Fixed(HEAD)),
    ];
    let more = match page("sound") {
        Some(_) => round(
            "chevron-right",
            "control:sound",
            Some(Sent::Control(Msg::Page("sound"))),
        )
        .tooltip("Sound"),
        None => room(),
    };
    rows.push(match &bar.sound {
        pw::Sound::Out(output) => level(
            round(
                super::sound::icon(output),
                "control:mute",
                Some(Sent::Control(Msg::Mute)),
            ),
            El::slider(
                (output.volume * 100.0).round(),
                0.0,
                bar.config.bar.sound.max.max(100.0),
                1.0,
                Some(|percent| Sent::Control(Msg::Volume(percent))),
            )
            .key("control:volume"),
            more,
            gap,
        ),
        _ => level(
            round("volume-x", "control:mute", None),
            El::slider(0.0, 0.0, 100.0, 1.0, None::<fn(f32) -> Sent>).key("control:volume"),
            more,
            gap,
        ),
    });
    if let Some(brightness) = bar.brightness {
        let displays_more = match page("displays") {
            Some(_) => round(
                "chevron-right",
                "control:displays",
                Some(Sent::Control(Msg::Page("displays"))),
            )
            .tooltip("Displays"),
            None => room(),
        };
        rows.push(level(
            round("sun", "control:sun", None),
            El::slider(
                (brightness * 100.0).round(),
                1.0,
                100.0,
                1.0,
                Some(|percent: f32| Sent::Control(Msg::Brightness(percent / 100.0))),
            )
            .key("control:brightness"),
            displays_more,
            gap,
        ));
    }
    let compact = bar.config.control.size == crate::config::TileSize::Small;
    let mut tiles = tiles(bar).into_iter().map(|shown| {
        if compact {
            let ink = if shown.tile.on {
                Ink::Own(bar.theme.colors.on_secondary_container)
            } else {
                Ink::OnSurface
            };
            let tip = match (shown.tile.line.is_empty(), shown.page.is_some()) {
                (false, true) => format!("{} \u{b7} right-click for details", shown.tile.line),
                (false, false) => shown.tile.line,
                (true, true) => "Right-click for details".into(),
                (true, false) => String::new(),
            };
            let mut el = El::press(
                0.0,
                vec![
                    El::column(
                        4.0,
                        vec![
                            El::icon(shown.icon).ink(ink),
                            El::text(shown.title, Type::Label).weight(500.0).ink(ink).ellipsis(),
                        ],
                    )
                    .align(Align::Center)
                    .width(Size::Fill(1.0)),
                ],
                shown.tile.press,
            )
            .selected(shown.tile.on)
            .padding(Edges::xy(6.0, 10.0))
            .width(Size::Fill(1.0))
            .key(("control:tile", shown.id));
            if let Some(id) = shown.page {
                el = el.on_secondary(Sent::Control(Msg::Page(id)));
            }
            if !tip.is_empty() {
                el = el.tooltip(tip);
            }
            el
        } else {
            El::tile(TileEl {
                icon: shown.icon,
                title: shown.title,
                subtitle: shown.tile.line,
                on: shown.tile.on,
                pending: shown.tile.pending,
                on_press: shown.tile.press,
                on_more: shown.page.map(|id| Sent::Control(Msg::Page(id))),
            })
            .key(("control:tile", shown.id))
            .width(Size::Fill(1.0))
        }
    });
    // Two to a row (or three when compact); leftover tiles keep their columns.
    let cols = if compact { 3 } else { 2 };
    while let Some(first) = tiles.next() {
        let mut row = Vec::with_capacity(cols);
        row.push(first);
        for _ in 1..cols {
            row.push(tiles.next().unwrap_or_else(|| El::spacer().width(Size::Fill(1.0))));
        }
        rows.push(El::row(gap, row).width(Size::Fill(1.0)));
    }
    rows
}

/// What it holds: the page asked for under its title and the way back, or
/// the sliders and the tiles.
pub fn view(bar: &Bar, page: Option<&'static str>) -> El<Sent> {
    let sizes = &bar.theme.sizes;
    let content = match page.and_then(self::page) {
        Some(page) => vec![
            El::row(
                sizes.gap,
                vec![
                    El::press(
                        0.0,
                        vec![
                            El::icon("chevron-left")
                                .width(Size::Fixed(BACK))
                                .height(Size::Fixed(BACK)),
                        ],
                        Some(Sent::Control(Msg::Back)),
                    )
                    .key("control:back")
                    .width(Size::Fixed(HEAD))
                    .height(Size::Fixed(HEAD)),
                    El::text(page.title, Type::Title).weight(600.0).key("control:title"),
                ],
            )
            .align(Align::Center)
            .width(Size::Fill(1.0))
            .height(Size::Fixed(HEAD)),
            (page.view)(bar),
        ],
        None => home(bar),
    };
    El::column(sizes.gap, content).padding(Edges::all(sizes.pad)).fill()
}

/// Where the element keyed `key` is on the screen, in the open control
/// center: for a page's dump.
pub fn rect_of(bar: &Bar, key: impl std::hash::Hash) -> Option<[f32; 4]> {
    let open = bar.popup.as_ref().filter(|open| open.panel.open)?;
    if !matches!(open.shows, popup::Shows::Control { .. }) {
        return None;
    }
    open.panel.tree.rect_of(key).map(|r| [r.x, r.y, r.w, r.h])
}

/// What the dump says of it: whether it is open, at which page, and where
/// its controls are on the screen.
pub fn dump(bar: &Bar) -> Value {
    let open = bar
        .popup
        .as_ref()
        .filter(|open| open.panel.open)
        .and_then(|open| match &open.shows {
            popup::Shows::Control { page, .. } => Some((open, *page)),
            _ => None,
        });
    let spot = |rect: Option<Rect>| rect.map(|r| json!([r.x, r.y, r.w, r.h]));
    let keyed = |key: &'static str| spot(open.and_then(|(open, _)| open.panel.tree.rect_of(key)));
    json!({
        "open": open.is_some(),
        "page": open.and_then(|(_, page)| page),
        "rect": spot(open.map(|(open, _)| open.panel.content_rect())),
        "volume": keyed("control:volume"),
        "mute": keyed("control:mute"),
        "brightness": keyed("control:brightness"),
        "level": bar.brightness,
        "back": keyed("control:back"),
        "battery": keyed("control:battery"),
        "displays": keyed("control:displays"),
        "settings": keyed("control:settings"),
        "awake": bar.control.awake(),
        "tiles": tiles(bar).iter().map(|shown| json!({
            "id": shown.id,
            "on": shown.tile.on,
            "pending": shown.tile.pending,
            "line": shown.tile.line,
            "page": shown.page,
            "rect": spot(open.and_then(|(open, _)| open.panel.tree.rect_of(("control:tile", shown.id.as_str())))),
        })).collect::<Vec<_>>(),
        "pages": pages().iter().map(|page| (page.id.to_owned(), (page.dump)(bar))).collect::<serde_json::Map<_, _>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_custom_tile_states() {
        assert_eq!(
            parse_custom_state(true, ""),
            CustomState {
                on: true,
                line: "On".into(),
            }
        );
        assert_eq!(
            parse_custom_state(false, "Disconnected\nmore"),
            CustomState {
                on: false,
                line: "Disconnected".into(),
            }
        );
        assert_eq!(
            parse_custom_state(false, r#"{"on": true, "line": "Active"}"#),
            CustomState {
                on: true,
                line: "Active".into(),
            }
        );
    }

    #[test]
    fn a_page_not_written_is_not_among_the_pages() {
        // The probe is there only where it is asked for.
        if std::env::var_os("YOKOSO_CONTROL_PROBE").is_none() {
            assert!(page("probe").is_none());
        }
        for found in pages() {
            assert!(page(found.id).is_some());
        }
    }
}
