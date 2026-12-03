//! Failed systemd units bar indicator and management popup (restart, clear,
//! and inline journal logs).

use std::collections::{HashMap, HashSet};

use yokoso_ui::{
    el::{Align, ButtonStyle, CardStyle, Edges, El, Ink, Size, Type},
    theme::Theme,
};

use super::Msg;
use crate::units::FailedUnit;

pub const WIDTH: f32 = 380.0;

/// Bar button: hidden when no units are failed; shows alert icon + count in
/// the error color. Left-click opens the popup; middle-click copies names.
pub fn part(units: &[FailedUnit], open: bool, theme: &Theme, pad: Edges) -> Option<El<Msg>> {
    if units.is_empty() {
        return None;
    }
    let names: Vec<String> = units.iter().map(FailedUnit::key).collect();
    let label = if units.len() == 1 {
        format!("1 unit failed: {} \u{b7} Click for details", names[0])
    } else {
        format!(
            "{} units failed: {} \u{b7} Click for details",
            units.len(),
            names.join(", ")
        )
    };
    let error = Ink::Own(theme.colors.error);
    Some(
        El::press(
            4.0,
            vec![
                El::icon("alert").ink(error),
                El::text(units.len().to_string(), Type::Body).ink(error),
            ],
            Some(Msg::UnitsPopup),
        )
        .on_middle(Msg::CopyUnits)
        .selected(open)
        .key("units")
        .padding(pad)
        .height(Size::Fill(1.0))
        .tooltip(label),
    )
}

/// Popup content listing failed systemd units with Restart, Clear, and inline
/// journal log controls.
pub fn view(
    units: &[FailedUnit],
    logs_open: &HashSet<String>,
    logs: &HashMap<String, String>,
    errors: &HashMap<String, String>,
    theme: &Theme,
) -> El<Msg> {
    let sizes = &theme.sizes;
    let title = if units.len() == 1 {
        "1 failed unit".into()
    } else {
        format!("{} failed units", units.len())
    };
    let mut header = vec![
        El::icon("alert").ink(Ink::Own(theme.colors.error)),
        El::text(title, Type::Title).weight(600.0).width(Size::Fill(1.0)),
    ];
    if units.len() > 1 {
        header.push(El::button("Clear all", ButtonStyle::Text, Some(Msg::UnitClearAll)).key("units-clear-all"));
    }

    let cards: Vec<El<Msg>> = units
        .iter()
        .enumerate()
        .map(|(at, unit)| {
            let key = unit.key();
            let scope = if unit.user { "User" } else { "System" };
            let sub = if unit.description.is_empty() {
                scope.to_owned()
            } else {
                format!("{scope} \u{b7} {}", unit.description)
            };
            let showing_logs = logs_open.contains(&key);
            let mut rows = vec![
                El::text(unit.name.clone(), Type::Body)
                    .weight(500.0)
                    .ellipsis()
                    .width(Size::Fill(1.0)),
                El::text(sub, Type::Small)
                    .ink(Ink::OnSurfaceVariant)
                    .ellipsis()
                    .width(Size::Fill(1.0)),
            ];
            if let Some(err) = errors.get(&key) {
                rows.push(
                    El::text(err.clone(), Type::Small)
                        .ink(Ink::Own(theme.colors.error))
                        .width(Size::Fill(1.0)),
                );
            }
            rows.push(
                El::row(
                    sizes.gap / 2.0,
                    vec![
                        El::button("Restart", ButtonStyle::Tonal, Some(Msg::UnitRestart(at))).key(("unit-restart", at)),
                        El::button("Clear", ButtonStyle::Text, Some(Msg::UnitClear(at))).key(("unit-clear", at)),
                        El::button(
                            if showing_logs { "Hide logs" } else { "Logs" },
                            ButtonStyle::Text,
                            Some(Msg::UnitLogs(at)),
                        )
                        .key(("unit-logs", at)),
                    ],
                )
                .align(Align::Center),
            );
            if showing_logs {
                let text = logs.get(&key).cloned().unwrap_or_else(|| "Reading journal…".into());
                rows.push(
                    El::card(
                        CardStyle::Outlined,
                        None,
                        0.0,
                        vec![
                            El::text(text, Type::Small)
                                .ink(Ink::OnSurfaceVariant)
                                .width(Size::Fill(1.0)),
                        ],
                    )
                    .padding(Edges::all(sizes.gap))
                    .width(Size::Fill(1.0)),
                );
            }
            El::card(CardStyle::Filled, None, sizes.gap / 2.0, rows)
                .padding(Edges::all(sizes.gap))
                .width(Size::Fill(1.0))
                .key(("unit-card", key))
        })
        .collect();

    let body = El::column(sizes.gap, cards).width(Size::Fill(1.0));
    let list = if units.len() > 3 || !logs_open.is_empty() {
        El::scroll(body).width(Size::Fill(1.0)).height(Size::Fixed(360.0))
    } else {
        body
    };

    El::column(
        sizes.gap,
        vec![
            El::row(sizes.gap / 2.0, header)
                .align(Align::Center)
                .width(Size::Fill(1.0)),
            list,
        ],
    )
    .padding(Edges::all(sizes.pad))
    .width(Size::Fill(1.0))
}
