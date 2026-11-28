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

// Until the panel itself is here to use them.
#![allow(dead_code)]

pub mod bluetooth;
pub mod night;
pub mod power;
pub mod sound;
pub mod wifi;

use serde_json::Value;
use yokoso_ui::{app::Ui, el::El};

use super::{Bar, Msg as Sent};

/// A details page: what a tile's arrow opens, over the tiles.
pub struct Page {
    /// The word it is asked for by: `yokoso control open wifi`.
    pub id: &'static str,
    /// Its title, beside the way back.
    pub title: &'static str,
    /// What it shows under its title, from the shell as it is now.
    pub view: fn(&Bar) -> El<Sent>,
    /// How tall that is, in a panel `width` wide.
    pub height: fn(&Bar, f32) -> f32,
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
    Wifi(wifi::Msg),
    Bluetooth(bluetooth::Msg),
    Sound(sound::Msg),
    Power(power::Msg),
    Night(night::Msg),
}

/// What the pages' services send, each from a thread of its own.
pub enum Heard {
    Wifi(wifi::Heard),
    Bluetooth(bluetooth::Heard),
    Sound(sound::Heard),
    Power(power::Heard),
    Night(night::Heard),
}

/// What the control center keeps: each page's own state.
#[derive(Default)]
pub struct Control {
    pub wifi: wifi::State,
    pub bluetooth: bluetooth::State,
    pub sound: sound::State,
    pub power: power::State,
    pub night: night::State,
}

/// The pages there are, in the order of their tiles.
pub fn pages() -> Vec<Page> {
    [
        wifi::page(),
        bluetooth::page(),
        sound::page(),
        power::page(),
        night::page(),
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
}

/// Takes in what a page's service said.
pub fn heard(bar: &mut Bar, ui: &mut Ui<Bar>, heard: Heard) {
    match heard {
        Heard::Wifi(heard) => wifi::heard(bar, ui, heard),
        Heard::Bluetooth(heard) => bluetooth::heard(bar, ui, heard),
        Heard::Sound(heard) => sound::heard(bar, ui, heard),
        Heard::Power(heard) => power::heard(bar, ui, heard),
        Heard::Night(heard) => night::heard(bar, ui, heard),
    }
}

/// Does what a control asks.
pub fn act(bar: &mut Bar, ui: &mut Ui<Bar>, msg: &Msg) {
    match msg {
        Msg::Wifi(msg) => wifi::update(bar, ui, msg),
        Msg::Bluetooth(msg) => bluetooth::update(bar, ui, msg),
        Msg::Sound(msg) => sound::update(bar, ui, msg),
        Msg::Power(msg) => power::update(bar, ui, msg),
        Msg::Night(msg) => night::update(bar, ui, msg),
    }
}
