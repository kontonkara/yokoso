//! The workspaces as a map of their columns: each workspace a pill, each
//! column in it a bar as wide as the column is, each window in a column a
//! piece of it. The focused window in the accent, one that asks for
//! attention in the error color; the active workspace framed (the bar draws
//! the frame, so it can glide from one to the next).

use std::collections::HashMap;

use serde_json::json;
use yokoso_ui::{
    el::{Align, Edges, El, Ink, Size, Type},
    picture::Picture,
    theme::Theme,
};

use super::Msg;
use crate::{
    config::{WorkspaceLabels, Workspaces},
    niri::{self, State},
};

/// How tall a column is, and how wide it may be.
const TALL: f32 = 16.0;
const NARROW: f32 = 5.0;
const WIDE: f32 = 16.0;
/// A column as wide as the screen is this wide on the map.
const SCALE: f32 = 24.0;
const GAP: f32 = 2.0;

fn roman(mut n: u32) -> String {
    if n == 0 {
        return "0".into();
    }
    const TABLE: [(u32, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut out = String::new();
    for (val, sym) in TABLE {
        while n >= val {
            out.push_str(sym);
            n -= val;
        }
    }
    out
}

/// The key of the workspace `id`'s pill, to find where it was laid out.
pub fn key(id: u64) -> (&'static str, u64) {
    ("workspace", id)
}

/// The map of the workspaces on `output`, `width` logical pixels wide; None
/// while niri says nothing.
pub fn view(
    niri: &State,
    output: &str,
    width: f32,
    cfg: &Workspaces,
    icons: &HashMap<String, Option<Picture>>,
    vertical: bool,
    theme: &Theme,
) -> Option<El<Msg>> {
    if !niri.there {
        return None;
    }
    let colors = &theme.colors;
    let show_apps = cfg.apps;
    let pills: Vec<El<Msg>> = niri
        .workspaces_on(output)
        .into_iter()
        .filter_map(|workspace| {
            let columns = niri.columns(workspace.id);
            if !cfg.empty && columns.is_empty() && !workspace.is_active && !workspace.is_urgent {
                return None;
            }
            let mut pieces: Vec<El<Msg>> = Vec::new();
            let label = match cfg.labels {
                WorkspaceLabels::None => None,
                WorkspaceLabels::Numbers => Some(workspace.idx.to_string()),
                WorkspaceLabels::Roman => Some(roman(workspace.idx)),
                WorkspaceLabels::Names => Some(
                    workspace
                        .name
                        .as_deref()
                        .filter(|s| !s.is_empty())
                        .map_or_else(|| workspace.idx.to_string(), str::to_owned),
                ),
            };
            if let Some(text) = label {
                let ink = if workspace.is_urgent {
                    Ink::Error
                } else if workspace.is_active {
                    Ink::OnSurface
                } else {
                    Ink::OnSurfaceVariant
                };
                pieces.push(
                    El::text(text, Type::Label)
                        .weight(if workspace.is_active { 600.0 } else { 500.0 })
                        .tabular()
                        .ink(ink),
                );
            }
            if columns.is_empty() {
                if cfg.labels == WorkspaceLabels::None {
                    // An empty one: a faint slot where a column would be.
                    let (bw, bh) = if vertical { (14.0, NARROW) } else { (NARROW, TALL) };
                    pieces.push(
                        El::block(Ink::Own(colors.outline.alpha(0.45)), 2.0)
                            .width(Size::Fixed(bw))
                            .height(Size::Fixed(bh))
                            .glide(),
                    );
                }
            } else if vertical {
                pieces.extend(columns.iter().map(|column| {
                    let tiles: Vec<El<Msg>> = column
                        .iter()
                        .map(|window| {
                            let icon = if show_apps {
                                window
                                    .app_id
                                    .as_deref()
                                    .and_then(|id| icons.get(id))
                                    .and_then(Option::as_ref)
                            } else {
                                None
                            };
                            if let Some(pic) = icon {
                                return El::press(
                                    0.0,
                                    vec![
                                        El::picture(pic.clone())
                                            .width(Size::Fixed(14.0))
                                            .height(Size::Fixed(14.0)),
                                    ],
                                    Some(Msg::Window(window.id)),
                                )
                                .selected(window.is_focused)
                                .padding(Edges::all(1.0))
                                .key(("window", window.id));
                            }
                            let ink = if window.is_urgent {
                                Ink::Error
                            } else if window.is_focused {
                                Ink::Primary
                            } else if workspace.is_active {
                                Ink::OnSurfaceVariant
                            } else {
                                Ink::Own(colors.outline)
                            };
                            let tile_w = (16.0 / (column.len() as f32).max(1.0)).clamp(5.0, 16.0).round();
                            El::press(
                                0.0,
                                vec![
                                    El::block(ink, 2.0)
                                        .width(Size::Fixed(tile_w))
                                        .height(Size::Fixed(6.0))
                                        .glide(),
                                ],
                                Some(Msg::Window(window.id)),
                            )
                            .key(("window", window.id))
                        })
                        .collect();
                    El::row(GAP, tiles).align(Align::Center)
                }));
            } else {
                pieces.extend(columns.iter().map(|column| {
                    let wide = column
                        .iter()
                        .map(|window| window.layout.tile_size.0 as f32)
                        .fold(0.0, f32::max);
                    let wide = (wide / width.max(1.0) * SCALE).clamp(NARROW, WIDE).round();
                    let total: f32 = column.iter().map(|w| w.layout.tile_size.1 as f32).sum();
                    let room = TALL - GAP * (column.len() as f32 - 1.0);
                    let tiles = column
                        .iter()
                        .map(|window| {
                            let icon = if show_apps {
                                window
                                    .app_id
                                    .as_deref()
                                    .and_then(|id| icons.get(id))
                                    .and_then(Option::as_ref)
                            } else {
                                None
                            };
                            if let Some(pic) = icon {
                                return El::press(
                                    0.0,
                                    vec![
                                        El::picture(pic.clone())
                                            .width(Size::Fixed(TALL))
                                            .height(Size::Fixed(TALL)),
                                    ],
                                    Some(Msg::Window(window.id)),
                                )
                                .selected(window.is_focused)
                                .padding(Edges::all(2.0))
                                .key(("window", window.id));
                            }
                            let ink = if window.is_urgent {
                                Ink::Error
                            } else if window.is_focused {
                                Ink::Primary
                            } else if workspace.is_active {
                                Ink::OnSurfaceVariant
                            } else {
                                Ink::Own(colors.outline)
                            };
                            let tall = (window.layout.tile_size.1 as f32 / total.max(1.0) * room).max(2.0);
                            El::press(
                                0.0,
                                vec![
                                    El::block(ink, 2.0)
                                        .width(Size::Fixed(wide))
                                        .height(Size::Fixed(tall))
                                        .glide(),
                                ],
                                Some(Msg::Window(window.id)),
                            )
                            .key(("window", window.id))
                        })
                        .collect();
                    El::column(GAP, tiles)
                }));
            }
            let names: Vec<String> = columns
                .iter()
                .flatten()
                .map(|window| match (&window.app_id, &window.title) {
                    (Some(app), Some(title)) if !title.is_empty() => format!("{app}: {title}"),
                    (Some(app), _) => app.clone(),
                    (None, Some(title)) => title.clone(),
                    (None, None) => "a window".into(),
                })
                .collect();
            let about = if names.is_empty() {
                format!("Workspace {}: empty", workspace.idx)
            } else {
                format!("Workspace {}: {}", workspace.idx, names.join(", "))
            };
            if vertical {
                Some(
                    El::press(
                        0.0,
                        vec![
                            El::column(if cfg.labels == WorkspaceLabels::None { GAP } else { 3.0 }, pieces)
                                .align(Align::Center)
                                .width(Size::Fill(1.0)),
                        ],
                        Some(Msg::Workspace(workspace.id)),
                    )
                    .on_scroll(Msg::WorkspaceStep)
                    .key(key(workspace.id))
                    .padding(Edges::xy(2.0, 6.0))
                    .width(Size::Fill(1.0))
                    .tooltip(about),
                )
            } else {
                Some(
                    El::press(
                        if cfg.labels == WorkspaceLabels::None { GAP } else { 4.0 },
                        pieces,
                        Some(Msg::Workspace(workspace.id)),
                    )
                    .on_scroll(Msg::WorkspaceStep)
                    .key(key(workspace.id))
                    .padding(Edges {
                        left: 6.0,
                        right: 6.0,
                        ..Edges::default()
                    })
                    .height(Size::Fill(1.0))
                    .tooltip(about),
                )
            }
        })
        .collect();
    if vertical {
        Some(
            El::column(GAP, pills)
                .align(Align::Center)
                .width(Size::Fill(1.0))
                .key("workspaces"),
        )
    } else {
        Some(El::row(GAP, pills).height(Size::Fill(1.0)).key("workspaces"))
    }
}

/// What a use of the map asks of niri.
pub fn act(msg: &Msg) {
    match *msg {
        Msg::Workspace(id) => niri::act(json!({ "FocusWorkspace": { "reference": { "Id": id } } })),
        Msg::Window(id) => niri::act(json!({ "FocusWindow": { "id": id } })),
        // Up the wheel, up the workspaces.
        Msg::WorkspaceStep(steps) if steps > 0.0 => niri::act(json!({ "FocusWorkspaceUp": {} })),
        Msg::WorkspaceStep(steps) if steps < 0.0 => niri::act(json!({ "FocusWorkspaceDown": {} })),
        _ => {}
    }
}
