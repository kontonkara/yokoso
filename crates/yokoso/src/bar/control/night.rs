//! The control center's night light page: toggle night light on/off, adjust
//! color temperature with a slider or quick presets, and view the active
//! schedule.

use serde_json::{Value, json};
use yokoso_ui::{
    app::Ui,
    el::{Align, Edges, El, Ink, Size, Type},
};

use super::{
    super::{Bar, Msg as Sent},
    Page, Tile,
};
use crate::config::NightMode;

const PAD: f32 = 12.0;
const GAP: f32 = 10.0;
const PRESETS: [u32; 4] = [2700, 3500, 4500, 5500];

/// What the page keeps, as `bar.control.night`.
#[derive(Default)]
pub struct State;

/// What its controls send.
#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Toggle,
    Temperature(u32),
}

/// What its service sends from its thread.
pub enum Heard {}

/// `msg` as an element sends it.
pub fn say(msg: Msg) -> Sent {
    Sent::Control(super::Msg::Night(msg))
}

/// The page.
pub fn page() -> Option<Page> {
    Some(Page {
        id: "night",
        title: crate::lang::t(crate::lang::Phrase::NightLight),
        view,
        tile: Some(tile),
        dump,
    })
}

/// Starts what it listens to: night light is managed by `bar.night`.
pub fn start(_ui: &mut Ui<Bar>, _bar: &mut Bar) {}

/// Takes in what its service said.
pub fn heard(_bar: &mut Bar, _ui: &mut Ui<Bar>, heard: Heard) {
    match heard {}
}

/// Does what its controls ask.
pub fn update(bar: &mut Bar, ui: &mut Ui<Bar>, msg: &Msg) {
    match *msg {
        Msg::Toggle => {
            let _ = bar.night_ask(ui, &["toggle".into()]);
            super::refresh(bar, ui);
        }
        Msg::Temperature(kelvin) => {
            let _ = bar.night_ask(ui, &["temperature".into(), kelvin.to_string()]);
            super::refresh(bar, ui);
        }
    }
}

fn tile(bar: &Bar) -> Tile {
    let state = &bar.night.state;
    let active = state.active();
    let line = if active {
        format!("{} K", state.set.temperature)
    } else if state.set.enabled && state.set.mode == NightMode::Schedule {
        format!("{}\u{2013}{}", state.set.from, state.set.until)
    } else if state.set.enabled && state.set.mode == NightMode::Solar {
        match state.solar() {
            crate::night::SolarDay::Normal { sunrise, sunset } => format!(
                "{}\u{2013}{}",
                crate::night::format_minutes(sunset),
                crate::night::format_minutes(sunrise),
            ),
            crate::night::SolarDay::PolarDay => "Polar day".into(),
            crate::night::SolarDay::PolarNight => "Polar night".into(),
        }
    } else {
        "Off".into()
    };
    Tile {
        on: active,
        pending: state.fading(),
        line,
        press: Some(say(Msg::Toggle)),
    }
}

fn view(bar: &Bar) -> El<Sent> {
    let theme = &bar.theme;
    let faint = Ink::Own(theme.colors.on_surface.alpha(0.62));
    let state = &bar.night.state;
    let active = state.active();
    let temp = state.set.temperature;

    let toggle_row = El::row(
        8.0,
        vec![
            El::text("Night light", Type::Body).width(Size::Fill(1.0)),
            El::toggle(active, state.fading(), Some(say(Msg::Toggle))).key("night-toggle"),
        ],
    )
    .align(Align::Center);

    let slider_row = El::column(
        4.0,
        vec![
            El::row(
                0.0,
                vec![
                    El::text("Temperature", Type::Label).ink(faint),
                    El::spacer(),
                    El::text(format!("{temp} K"), Type::Label).ink(faint).tabular(),
                ],
            ),
            El::slider(
                temp as f32,
                1000.0,
                6500.0,
                100.0,
                Some(|v: f32| say(Msg::Temperature(v.round() as u32))),
            )
            .width(Size::Fill(1.0))
            .key("night-temp"),
        ],
    );

    let presets = El::row(
        6.0,
        PRESETS
            .into_iter()
            .map(|k| {
                let chosen = temp == k;
                El::press(
                    0.0,
                    vec![
                        El::text(format!("{k} K"), Type::Label)
                            .ink(if chosen { Ink::Primary } else { faint })
                            .tabular(),
                    ],
                    Some(say(Msg::Temperature(k))),
                )
                .pill()
                .selected(chosen)
                .padding(Edges::xy(10.0, 6.0))
                .width(Size::Fill(1.0))
                .key(("night-preset", k))
            })
            .collect(),
    );

    let schedule = match state.set.mode {
        NightMode::Manual => "Mode: manual".into(),
        NightMode::Schedule => format!("Schedule: {} \u{2013} {}", state.set.from, state.set.until),
        NightMode::Solar => match state.solar() {
            crate::night::SolarDay::Normal { sunrise, sunset } => format!(
                "Solar: sunset {} \u{2013} sunrise {}",
                crate::night::format_minutes(sunset),
                crate::night::format_minutes(sunrise),
            ),
            crate::night::SolarDay::PolarDay => "Solar: polar day".into(),
            crate::night::SolarDay::PolarNight => "Solar: polar night".into(),
        },
    };

    El::column(
        GAP,
        vec![
            toggle_row,
            slider_row,
            presets,
            El::text(schedule, Type::Label).ink(faint),
        ],
    )
    .padding(Edges::all(PAD))
    .width(Size::Fill(1.0))
}

fn dump(bar: &Bar) -> Value {
    let state = &bar.night.state;
    json!({
        "active": state.active(),
        "temperature": state.set.temperature,
        "mode": state.set.mode,
    })
}
