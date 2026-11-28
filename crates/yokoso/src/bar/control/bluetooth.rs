//! The control center's Bluetooth page: not written yet. This is its place in
//! the registry, with everything the registry asks of a page.

use yokoso_ui::app::Ui;

use super::{
    super::{Bar, Msg as Sent},
    Page,
};

/// What the page keeps, as `bar.control.bluetooth`.
#[derive(Default)]
pub struct State;

/// What its controls send.
#[derive(Clone, Debug, PartialEq)]
pub enum Msg {}

/// What its service sends from its thread.
pub enum Heard {}

/// `msg` as an element sends it.
#[allow(dead_code)]
pub fn say(msg: Msg) -> Sent {
    Sent::Control(super::Msg::Bluetooth(msg))
}

/// The page, once there is one.
pub fn page() -> Option<Page> {
    None
}

/// Starts what it listens to.
pub fn start(_ui: &mut Ui<Bar>, _bar: &mut Bar) {}

/// Takes in what its service said.
pub fn heard(_bar: &mut Bar, _ui: &mut Ui<Bar>, heard: Heard) {
    match heard {}
}

/// Does what its controls ask.
pub fn update(_bar: &mut Bar, _ui: &mut Ui<Bar>, msg: &Msg) {
    match *msg {}
}
