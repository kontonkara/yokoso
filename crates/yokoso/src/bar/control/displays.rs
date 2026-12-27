//! The control center's displays page: live niri output management for
//! resolution, refresh rate, scale, rotation, position, variable refresh rate
//! (VRR), and powering displays on or off (while guarding against disabling
//! the last active display).

use serde_json::{Value, json};
use yokoso_ui::{
    app::Ui,
    el::{Align, ButtonStyle, CardStyle, Edges, El, Ink, Size, Type},
};

use super::{
    super::{Bar, Message, Msg as Sent},
    Page, Tile,
};
use crate::niri::{self, OutputChange, OutputInfo, OutputMode, Side};

const PAD: f32 = 12.0;
const GAP: f32 = 8.0;
const SCALES: [f64; 5] = [1.0, 1.25, 1.5, 1.75, 2.0];
const TRANSFORMS: [(&str, &str); 4] = [
    ("normal", "0\u{00b0}"),
    ("90", "90\u{00b0}"),
    ("180", "180\u{00b0}"),
    ("270", "270\u{00b0}"),
];

/// What the page keeps, as `bar.control.displays`.
#[derive(Default)]
pub struct State {
    /// Connected outputs from niri; `None` when niri IPC is unavailable.
    pub outputs: Option<Vec<OutputInfo>>,
    /// Expanded output connector name.
    pub open: Option<String>,
    /// Output currently applying a change.
    pub busy: Option<String>,
    /// Last error returned by niri.
    pub error: Option<String>,
}

/// What its controls send.
#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Refresh,
    Select(String),
    Power(String, bool),
    Mode(String, String),
    Scale(String, f64),
    Transform(String, &'static str),
    Vrr(String, bool),
    /// Move `name` so its logical origin is `(x, y)`.
    Place(String, i32, i32),
}

/// What its background queries send back.
pub enum Heard {
    Outputs(Option<Vec<OutputInfo>>),
    Applied(Result<Vec<OutputInfo>, String>),
}

/// `msg` as an element sends it.
pub fn say(msg: Msg) -> Sent {
    Sent::Control(super::Msg::Displays(msg))
}

/// The page.
pub fn page() -> Option<Page> {
    Some(Page {
        id: "displays",
        title: crate::lang::t(crate::lang::Phrase::Displays),
        view,
        tile: Some(tile),
        dump,
    })
}

/// Queries connected displays once at startup when running under niri.
pub fn start(ui: &mut Ui<Bar>, _bar: &mut Bar) {
    refresh_with(ui.sender());
}

/// Triggers an asynchronous refresh of niri outputs.
pub fn refresh(_bar: &mut Bar, ui: &Ui<Bar>) {
    refresh_with(ui.sender());
}

fn refresh_with(sender: yokoso_ui::calloop::channel::Sender<Message>) {
    niri::fetch_outputs(move |list| {
        let _ = sender.send(Message::Control(super::Heard::Displays(Heard::Outputs(list))));
    });
}

/// Takes in updated output snapshots or apply results.
pub fn heard(bar: &mut Bar, _ui: &mut Ui<Bar>, heard: Heard) {
    let state = &mut bar.control.displays;
    match heard {
        Heard::Outputs(list) => {
            state.outputs = list;
            sync_open(state);
        }
        Heard::Applied(Ok(list)) => {
            state.busy = None;
            state.error = None;
            state.outputs = Some(list);
            sync_open(state);
        }
        Heard::Applied(Err(err)) => {
            state.busy = None;
            state.error = Some(err);
        }
    }
}

fn sync_open(state: &mut State) {
    let Some(outputs) = &state.outputs else {
        state.open = None;
        return;
    };
    let valid = state
        .open
        .as_deref()
        .is_some_and(|name| outputs.iter().any(|o| o.name == name));
    if !valid {
        state.open = outputs
            .iter()
            .find(|o| o.enabled())
            .or_else(|| outputs.first())
            .map(|o| o.name.clone());
    }
}

/// Whether `name` can be safely powered off (never disables the last active display).
pub fn can_disable(outputs: &[OutputInfo], name: &str) -> bool {
    let enabled = outputs.iter().filter(|o| o.enabled()).count();
    enabled > 1 && outputs.iter().any(|o| o.name == name && o.enabled())
}

/// Handles user interaction on the displays page.
pub fn update(bar: &mut Bar, ui: &mut Ui<Bar>, msg: &Msg) {
    match msg {
        Msg::Refresh => {
            bar.control.displays.error = None;
            refresh(bar, ui);
        }
        Msg::Select(name) => {
            let state = &mut bar.control.displays;
            if state.open.as_deref() == Some(name.as_str()) {
                state.open = None;
            } else {
                state.open = Some(name.clone());
            }
        }
        Msg::Power(name, on) => {
            if !*on
                && let Some(outputs) = &bar.control.displays.outputs
                && !can_disable(outputs, name)
            {
                return;
            }
            apply_change(bar, ui, name.clone(), OutputChange::Power(*on));
        }
        Msg::Mode(name, spec) => apply_change(bar, ui, name.clone(), OutputChange::Mode(spec.clone())),
        Msg::Scale(name, scale) => apply_change(bar, ui, name.clone(), OutputChange::Scale(*scale)),
        Msg::Transform(name, transform) => apply_change(bar, ui, name.clone(), OutputChange::Transform(transform)),
        Msg::Vrr(name, on) => apply_change(bar, ui, name.clone(), OutputChange::Vrr(*on)),
        Msg::Place(name, x, y) => apply_change(bar, ui, name.clone(), OutputChange::Position(*x, *y)),
    }
}

fn apply_change(bar: &mut Bar, ui: &Ui<Bar>, name: String, change: OutputChange) {
    bar.control.displays.busy = Some(name.clone());
    bar.control.displays.error = None;
    let sender = ui.sender();
    niri::configure_output(name, change, move |result| {
        let _ = sender.send(Message::Control(super::Heard::Displays(Heard::Applied(result))));
    });
}

fn tile(bar: &Bar) -> Tile {
    let Some(outputs) = &bar.control.displays.outputs else {
        return Tile {
            on: false,
            pending: false,
            line: "Not available".into(),
            press: None,
        };
    };
    let active: Vec<&OutputInfo> = outputs.iter().filter(|o| o.enabled()).collect();
    let line = match active.as_slice() {
        [] => "No active display".into(),
        [one] => summary(one),
        many => format!("{} active", many.len()),
    };
    Tile {
        on: !active.is_empty(),
        pending: bar.control.displays.busy.is_some(),
        line,
        press: None,
    }
}

/// Concise subtitle for one display (e.g. `"2560×1440 · 240 Hz · 1.5×"`).
pub fn summary(output: &OutputInfo) -> String {
    if !output.enabled() {
        return "Off".into();
    }
    let mut parts = Vec::new();
    if let Some(mode) = output.active_mode() {
        parts.push(mode.res_label());
        parts.push(mode.hz_label());
    }
    parts.push(format_scale(output.scale()));
    parts.join(" \u{b7} ")
}

fn format_scale(scale: f64) -> String {
    let s = format!("{scale:.2}");
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    format!("{trimmed}\u{00d7}")
}

/// Top distinct resolutions for `output` (up to 6, always including the active one),
/// each paired with its preferred / highest-refresh mode.
pub fn unique_resolutions(output: &OutputInfo) -> Vec<(u16, u16, &OutputMode)> {
    let mut best: Vec<(u16, u16, &OutputMode)> = Vec::new();
    for mode in &output.modes {
        if let Some(slot) = best.iter_mut().find(|(w, h, _)| *w == mode.width && *h == mode.height) {
            let better = (mode.is_preferred && !slot.2.is_preferred)
                || (mode.is_preferred == slot.2.is_preferred && mode.refresh_rate > slot.2.refresh_rate);
            if better {
                slot.2 = mode;
            }
        } else {
            best.push((mode.width, mode.height, mode));
        }
    }
    best.sort_by(|a, b| {
        let area_a = u32::from(a.0) * u32::from(a.1);
        let area_b = u32::from(b.0) * u32::from(b.1);
        area_b.cmp(&area_a).then_with(|| b.0.cmp(&a.0))
    });
    let active = output.active_mode().map(|m| (m.width, m.height));
    if best.len() > 6 {
        let active_entry = active.and_then(|(aw, ah)| {
            best.iter()
                .position(|(w, h, _)| *w == aw && *h == ah)
                .filter(|&pos| pos >= 6)
                .map(|pos| best[pos])
        });
        best.truncate(6);
        if let Some(entry) = active_entry {
            best[5] = entry;
        }
    }
    best
}

/// Distinct refresh rates available for `(width, height)`, highest first.
pub fn rates_for_resolution(output: &OutputInfo, width: u16, height: u16) -> Vec<&OutputMode> {
    let mut modes: Vec<&OutputMode> = output
        .modes
        .iter()
        .filter(|m| m.width == width && m.height == height)
        .collect();
    modes.sort_by_key(|m| std::cmp::Reverse(m.refresh_rate));
    let mut out: Vec<&OutputMode> = Vec::new();
    for mode in modes {
        let duplicate = out
            .last()
            .is_some_and(|prev| prev.refresh_rate.abs_diff(mode.refresh_rate) < 50);
        if !duplicate {
            out.push(mode);
        }
    }
    out
}

fn scales_for(current: f64) -> Vec<f64> {
    let mut scales = SCALES.to_vec();
    if current > 0.0 && !scales.iter().any(|s| (*s - current).abs() < 0.01) {
        scales.push(current);
        scales.sort_by(|a, b| a.total_cmp(b));
    }
    scales
}

fn chip(
    label: String,
    selected: bool,
    busy: bool,
    faint: Ink,
    msg: Option<Msg>,
    key: impl std::hash::Hash,
) -> El<Sent> {
    El::press(
        0.0,
        vec![
            El::spacer(),
            El::text(label, Type::Label)
                .ink(if selected { Ink::Primary } else { faint })
                .tabular()
                .ellipsis(),
            El::spacer(),
        ],
        (!busy).then_some(msg).flatten().map(say),
    )
    .pill()
    .selected(selected)
    .padding(Edges::xy(8.0, 5.0))
    .width(Size::Fill(1.0))
    .key(key)
}

fn chip_grid(chips: Vec<El<Sent>>, cols: usize) -> El<Sent> {
    let mut rows = Vec::new();
    let mut iter = chips.into_iter();
    while let Some(first) = iter.next() {
        let mut row = Vec::with_capacity(cols);
        row.push(first);
        for _ in 1..cols {
            row.push(iter.next().unwrap_or_else(|| El::spacer().width(Size::Fill(1.0))));
        }
        rows.push(El::row(4.0, row).width(Size::Fill(1.0)));
    }
    El::column(4.0, rows).width(Size::Fill(1.0))
}

fn output_card(output: &OutputInfo, all: &[OutputInfo], state: &State, faint: Ink) -> El<Sent> {
    let enabled = output.enabled();
    let busy = state.busy.as_deref() == Some(output.name.as_str());
    let expanded = state.open.as_deref() == Some(output.name.as_str());
    let desc = output.description();
    let title = if desc.is_empty() {
        output.name.clone()
    } else {
        format!("{} \u{b7} {desc}", output.name)
    };
    let can_toggle = !busy && (!enabled || can_disable(all, &output.name));
    let mut toggle = El::toggle(
        enabled,
        busy,
        can_toggle.then(|| say(Msg::Power(output.name.clone(), !enabled))),
    )
    .key(("displays:power", output.name.as_str()));
    if enabled && !can_disable(all, &output.name) {
        toggle = toggle.tooltip("Cannot turn off the only active display");
    }

    let header = El::row(
        8.0,
        vec![
            El::press(
                8.0,
                vec![
                    El::icon("screen").ink(if enabled { Ink::Primary } else { faint }),
                    El::column(
                        2.0,
                        vec![
                            El::text(title, Type::Body).weight(500.0).ellipsis(),
                            El::text(summary(output), Type::Small).ink(faint).ellipsis(),
                        ],
                    )
                    .width(Size::Fill(1.0)),
                ],
                Some(say(Msg::Select(output.name.clone()))),
            )
            .selected(expanded)
            .align(Align::Center)
            .padding(Edges::xy(6.0, 4.0))
            .width(Size::Fill(1.0))
            .key(("displays:row", output.name.as_str())),
            toggle,
        ],
    )
    .align(Align::Center)
    .width(Size::Fill(1.0));

    let mut sections = vec![header];
    if expanded && enabled {
        let mut details = Vec::new();
        let active = output.active_mode();
        let resolutions = unique_resolutions(output);
        if !resolutions.is_empty() {
            details.push(El::text("Resolution", Type::Label).ink(faint));
            let res_chips: Vec<El<Sent>> = resolutions
                .iter()
                .map(|&(w, h, best)| {
                    let selected = active.is_some_and(|m| m.width == w && m.height == h);
                    let spec = best.cli_arg();
                    chip(
                        best.res_label(),
                        selected,
                        busy,
                        faint,
                        (!selected).then(|| Msg::Mode(output.name.clone(), spec)),
                        ("displays:res", output.name.as_str(), w, h),
                    )
                })
                .collect();
            details.push(chip_grid(res_chips, 3));
        }

        if let Some(cur) = active {
            let rates = rates_for_resolution(output, cur.width, cur.height);
            if !rates.is_empty() {
                details.push(El::text("Refresh rate", Type::Label).ink(faint));
                let rate_chips: Vec<El<Sent>> = rates
                    .iter()
                    .map(|mode| {
                        let selected = cur.refresh_rate.abs_diff(mode.refresh_rate) < 50;
                        let spec = mode.cli_arg();
                        chip(
                            mode.hz_label(),
                            selected,
                            busy,
                            faint,
                            (!selected).then(|| Msg::Mode(output.name.clone(), spec)),
                            ("displays:hz", output.name.as_str(), mode.refresh_rate),
                        )
                    })
                    .collect();
                let cols = rate_chips.len().clamp(2, 4);
                details.push(chip_grid(rate_chips, cols));
            }
        }

        details.push(El::text("Scale", Type::Label).ink(faint));
        let cur_scale = output.scale();
        let scale_chips: Vec<El<Sent>> = scales_for(cur_scale)
            .into_iter()
            .map(|scale| {
                let selected = (cur_scale - scale).abs() < 0.01;
                chip(
                    format_scale(scale),
                    selected,
                    busy,
                    faint,
                    (!selected).then(|| Msg::Scale(output.name.clone(), scale)),
                    ("displays:scale", output.name.as_str(), (scale * 100.0).round() as i32),
                )
            })
            .collect();
        let cols = scale_chips.len().min(5);
        details.push(chip_grid(scale_chips, cols));

        details.push(El::text("Rotation", Type::Label).ink(faint));
        let cur_transform = output.transform_cli();
        let rot_chips: Vec<El<Sent>> = TRANSFORMS
            .into_iter()
            .map(|(cli, label)| {
                let selected = cur_transform == cli;
                chip(
                    label.to_owned(),
                    selected,
                    busy,
                    faint,
                    (!selected).then(|| Msg::Transform(output.name.clone(), cli)),
                    ("displays:rot", output.name.as_str(), cli),
                )
            })
            .collect();
        details.push(chip_grid(rot_chips, 4));

        if let Some(here) = &output.logical {
            let others: Vec<&OutputInfo> = all
                .iter()
                .filter(|other| other.name != output.name && other.logical.is_some())
                .collect();
            if !others.is_empty() {
                details.push(El::text(format!("Position \u{b7} {}, {}", here.x, here.y), Type::Label).ink(faint));
                let mut chips = Vec::new();
                for other in others {
                    let Some(there) = &other.logical else { continue };
                    for (side, word) in [
                        (Side::Left, "Left of"),
                        (Side::Right, "Right of"),
                        (Side::Above, "Above"),
                        (Side::Below, "Below"),
                    ] {
                        let (x, y) = here.place_against(there, side);
                        let selected = here.x == x && here.y == y;
                        chips.push(chip(
                            format!("{word} {}", other.name),
                            selected,
                            busy,
                            faint,
                            (!selected).then(|| Msg::Place(output.name.clone(), x, y)),
                            ("displays:place", output.name.as_str(), other.name.as_str(), word),
                        ));
                    }
                }
                details.push(chip_grid(chips, 2));
            }
        }

        if output.vrr_supported {
            details.push(
                El::row(
                    8.0,
                    vec![
                        El::text("Variable refresh rate (VRR)", Type::Body).width(Size::Fill(1.0)),
                        El::toggle(
                            output.vrr_enabled,
                            busy,
                            (!busy).then(|| say(Msg::Vrr(output.name.clone(), !output.vrr_enabled))),
                        )
                        .key(("displays:vrr", output.name.as_str())),
                    ],
                )
                .align(Align::Center)
                .width(Size::Fill(1.0)),
            );
        }

        sections.push(
            El::card(CardStyle::Outlined, None, 6.0, details)
                .padding(Edges::all(8.0))
                .width(Size::Fill(1.0)),
        );
    }

    El::column(6.0, sections).width(Size::Fill(1.0))
}

fn view(bar: &Bar) -> El<Sent> {
    let state = &bar.control.displays;
    let faint = Ink::Own(bar.theme.colors.on_surface.alpha(0.62));
    let mut parts = Vec::new();
    match &state.outputs {
        None => {
            parts.push(
                El::text("Displays are only available under niri", Type::Small)
                    .ink(faint)
                    .key("displays:none"),
            );
        }
        Some(outputs) if outputs.is_empty() => {
            parts.push(
                El::text("No displays reported", Type::Small)
                    .ink(faint)
                    .key("displays:empty"),
            );
        }
        Some(outputs) => {
            parts.push(
                El::row(
                    8.0,
                    vec![
                        El::text(
                            if outputs.len() == 1 {
                                "1 display".into()
                            } else {
                                format!("{} displays", outputs.len())
                            },
                            Type::Label,
                        )
                        .ink(faint)
                        .width(Size::Fill(1.0)),
                        El::button("Refresh", ButtonStyle::Text, Some(say(Msg::Refresh))).key("displays:refresh"),
                    ],
                )
                .align(Align::Center)
                .width(Size::Fill(1.0)),
            );
            for output in outputs {
                parts.push(output_card(output, outputs, state, faint));
            }
        }
    }
    if let Some(error) = &state.error {
        parts.push(
            El::text(error.clone(), Type::Small)
                .ink(Ink::Error)
                .ellipsis()
                .key("displays:error"),
        );
    }
    El::column(GAP, parts).padding(Edges::all(PAD)).width(Size::Fill(1.0))
}

fn dump(bar: &Bar) -> Value {
    let state = &bar.control.displays;
    let tile = tile(bar);
    json!({
        "tile": { "line": tile.line, "on": tile.on, "pending": tile.pending },
        "open": state.open,
        "busy": state.busy,
        "error": state.error,
        "outputs": state.outputs.as_ref().map(|outputs| {
            outputs
                .iter()
                .map(|o| {
                    json!({
                        "name": o.name,
                        "enabled": o.enabled(),
                        "can_disable": can_disable(outputs, &o.name),
                        "summary": summary(o),
                        "scale": o.scale(),
                        "transform": o.transform_cli(),
                        "vrr_supported": o.vrr_supported,
                        "vrr_enabled": o.vrr_enabled,
                        "x": o.logical.as_ref().map(|l| l.x),
                        "y": o.logical.as_ref().map(|l| l.y),
                        "modes": o.modes.len(),
                    })
                })
                .collect::<Vec<_>>()
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::niri::{OutputLogical, Side};

    fn sample_output(name: &str, enabled: bool) -> OutputInfo {
        OutputInfo {
            name: name.into(),
            make: "BOE".into(),
            model: "0x0ABC".into(),
            serial: None,
            modes: vec![
                OutputMode {
                    width: 2560,
                    height: 1440,
                    refresh_rate: 240000,
                    is_preferred: true,
                },
                OutputMode {
                    width: 2560,
                    height: 1440,
                    refresh_rate: 60000,
                    is_preferred: false,
                },
                OutputMode {
                    width: 1920,
                    height: 1080,
                    refresh_rate: 120000,
                    is_preferred: false,
                },
            ],
            current_mode: enabled.then_some(0),
            vrr_supported: true,
            vrr_enabled: false,
            logical: enabled.then(|| OutputLogical {
                x: 0,
                y: 0,
                width: 1707,
                height: 960,
                scale: 1.5,
                transform: "Normal".into(),
            }),
        }
    }

    #[test]
    fn refuses_to_disable_the_last_active_display() {
        let single = vec![sample_output("eDP-1", true)];
        assert!(!can_disable(&single, "eDP-1"));

        let one_off = vec![sample_output("eDP-1", true), sample_output("HDMI-A-1", false)];
        assert!(!can_disable(&one_off, "eDP-1"));
        assert!(!can_disable(&one_off, "HDMI-A-1"));

        let two_on = vec![sample_output("eDP-1", true), sample_output("HDMI-A-1", true)];
        assert!(can_disable(&two_on, "eDP-1"));
        assert!(can_disable(&two_on, "HDMI-A-1"));
    }

    #[test]
    fn groups_resolutions_and_refresh_rates_cleanly() {
        let out = sample_output("eDP-1", true);
        let res = unique_resolutions(&out);
        assert_eq!(res.len(), 2);
        assert_eq!((res[0].0, res[0].1, res[0].2.refresh_rate), (2560, 1440, 240000));
        assert_eq!((res[1].0, res[1].1, res[1].2.refresh_rate), (1920, 1080, 120000));

        let rates = rates_for_resolution(&out, 2560, 1440);
        assert_eq!(rates.len(), 2);
        assert_eq!(rates[0].refresh_rate, 240000);
        assert_eq!(rates[1].refresh_rate, 60000);
        assert_eq!(summary(&out), "2560\u{00d7}1440 \u{b7} 240 Hz \u{b7} 1.5\u{00d7}");
    }

    #[test]
    fn renders_page_and_dumps_state() {
        let mut bar = Bar::new(true, crate::config::Config::default());
        bar.control.displays.outputs = Some(vec![sample_output("eDP-1", true)]);
        bar.control.displays.open = Some("eDP-1".into());
        let page = super::super::page("displays").expect("displays page registered");
        assert_eq!(page.title, "Displays");
        let dumped = (page.dump)(&bar);
        assert_eq!(dumped["outputs"][0]["name"], "eDP-1");
        assert_eq!(dumped["outputs"][0]["can_disable"], false);
        assert_eq!(dumped["outputs"][0]["x"], 0);
        let _ = (page.view)(&bar);
    }

    #[test]
    fn two_screens_offer_a_place_beside_each_other() {
        let laptop = sample_output("eDP-1", true);
        let mut external = sample_output("HDMI-A-1", true);
        external.logical = Some(OutputLogical {
            x: 1707,
            y: 0,
            width: 1920,
            height: 1080,
            scale: 1.0,
            transform: "Normal".into(),
        });
        let here = external.logical.as_ref().unwrap();
        let there = laptop.logical.as_ref().unwrap();
        assert_eq!(here.place_against(there, Side::Right), (1707, 0));
        assert_eq!(here.place_against(there, Side::Below), (0, 960));
        let mut bar = Bar::new(true, crate::config::Config::default());
        bar.control.displays.outputs = Some(vec![laptop, external]);
        bar.control.displays.open = Some("HDMI-A-1".into());
        let page = super::super::page("displays").expect("displays page registered");
        let _ = (page.view)(&bar);
        let dumped = (page.dump)(&bar);
        assert_eq!(dumped["outputs"][1]["x"], 1707);
        assert_eq!(dumped["outputs"][1]["y"], 0);
    }
}
