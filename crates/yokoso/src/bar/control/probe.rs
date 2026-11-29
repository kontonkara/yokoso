//! A page to try the control center's pages with, and to read as the
//! pattern for one: there only where YOKOSO_CONTROL_PROBE is set, as the
//! stand sets it. It counts the presses of its button, a line for each, so
//! it grows as it is used.

use serde_json::json;
use yokoso_ui::{
    app::Ui,
    el::{ButtonStyle, El, Size, Type},
};

use super::{
    super::{Bar, Msg as Sent},
    Page, Tile,
};

/// What the page keeps, as `bar.control.probe`.
#[derive(Default)]
pub struct State {
    pressed: usize,
}

/// What its controls send.
#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Press,
}

/// What its service would send from its thread: it has none.
pub enum Heard {}

/// `msg` as an element sends it.
pub fn say(msg: Msg) -> Sent {
    Sent::Control(super::Msg::Probe(msg))
}

/// How tall a line of it is.
const LINE: f32 = 24.0;

/// The page, where it is asked for.
pub fn page() -> Option<Page> {
    std::env::var_os("YOKOSO_CONTROL_PROBE").map(|_| Page {
        id: "probe",
        title: "Probe",
        view,
        height,
        tile: Some(|bar| Tile {
            on: bar.control.probe.pressed > 0,
            pending: false,
            line: format!("Pressed {}", bar.control.probe.pressed),
            press: None,
        }),
        dump: |bar| {
            json!({
                "pressed": bar.control.probe.pressed,
                "press": super::rect_of(bar, "probe:press"),
            })
        },
    })
}

fn view(bar: &Bar) -> El<Sent> {
    let mut rows = vec![El::button("Press", ButtonStyle::Tonal, Some(say(Msg::Press))).key("probe:press")];
    rows.extend((1..=bar.control.probe.pressed).map(|n| {
        El::text(format!("Pressed {n}"), Type::Body)
            .key(("probe:line", n))
            .height(Size::Fixed(LINE))
    }));
    El::column(bar.theme.sizes.gap, rows).width(Size::Fill(1.0))
}

fn height(bar: &Bar, _width: f32) -> f32 {
    let sizes = &bar.theme.sizes;
    sizes.control + bar.control.probe.pressed as f32 * (LINE + sizes.gap)
}

/// Starts what it listens to: nothing.
pub fn start(_ui: &mut Ui<Bar>, _bar: &mut Bar) {}

/// Takes in what its service said.
pub fn heard(_bar: &mut Bar, _ui: &mut Ui<Bar>, heard: Heard) {
    match heard {}
}

/// Does what its controls ask.
pub fn update(bar: &mut Bar, _ui: &mut Ui<Bar>, msg: &Msg) {
    match msg {
        Msg::Press => bar.control.probe.pressed += 1,
    }
}
