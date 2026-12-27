//! What opens from the bar: a panel that grows out of its part, on a layer
//! over the whole screen. Over the bar the layer passes the pointer on to
//! the bar beneath, so its parts still answer and another part's panel
//! opens in place of this one; a click anywhere else, or Escape, closes it.

use yokoso_ui::{
    Rect,
    app::OutputId,
    el::{Align, Edges, El, Ink, Size, Type},
    input::Input,
    theme::Theme,
};

use super::Msg;
use crate::{panel::Panel, sni::Entry};

/// Where the bar's own menu grows from: where it was pressed.
pub const HERE: &str = "here";

/// What a panel shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Shows {
    /// The clock's calendar, at a year/month and selected day.
    Calendar {
        shown: (i32, u32),
        selected: chrono::NaiveDate,
    },
    /// The media player card.
    Media,
    /// A tray item's menu: the rows under `parent`, and the rows that led
    /// there, for the way back.
    Menu {
        address: String,
        parent: i32,
        entries: Vec<Entry>,
        trail: Vec<i32>,
    },
    /// The notification history.
    History,
    /// Failed systemd units with restart, clear, and journal log controls.
    Units,
    /// System CPU, memory, temperature, and uptime details.
    System,
    /// Current weather conditions and 4-day forecast.
    Weather,
    /// The control center: a page of it or its tiles, and the part of the bar
    /// it grew from.
    Control { page: Option<&'static str>, part: String },
}

impl Shows {
    /// The key of the part of the bar it grows from.
    pub fn part(&self) -> String {
        match self {
            Self::Calendar { .. } => "clock".into(),
            Self::Media => "media".into(),
            Self::Menu { address, .. } if address.is_empty() => HERE.into(),
            Self::Menu { address, .. } => format!("tray:{address}"),
            Self::History => "notifications".into(),
            Self::Units => "units".into(),
            Self::System => "system".into(),
            Self::Weather => "weather".into(),
            Self::Control { part, .. } => part.clone(),
        }
    }

    /// Whether `other` is the same panel, whatever it shows inside.
    pub fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Calendar { .. }, Self::Calendar { .. })
            | (Self::Media, Self::Media)
            | (Self::History, Self::History)
            | (Self::Units, Self::Units)
            | (Self::System, Self::System)
            | (Self::Weather, Self::Weather)
            | (Self::Control { .. }, Self::Control { .. }) => true,
            (Self::Menu { address: a, .. }, Self::Menu { address: b, .. }) => a == b,
            _ => false,
        }
    }

    /// What Escape sends where there is a level to go back: None closes.
    pub fn back(&self) -> Option<Msg> {
        match self {
            Self::Menu { trail, .. } if !trail.is_empty() => Some(Msg::MenuBack),
            Self::Control { page: Some(_), .. } => Some(Msg::Control(super::control::Msg::Back)),
            _ => None,
        }
    }
}

pub struct Popup {
    pub output: OutputId,
    pub shows: Shows,
    pub panel: Panel<Msg>,
    /// The part it grows from, and where it is, on the screen.
    pub button: Rect,
    /// Tight surface bounding box on screen (card + shadow margin) so the
    /// compositor only blurs the popup area instead of the full screen.
    pub bounds: Rect,
    /// Its content is to be built anew before the next layout.
    pub stale: bool,
    /// Where the pointer was last on its layer, and whether over the bar.
    pub pointer: Option<(f32, f32)>,
    pub on_bar: bool,
}

/// Room around a panel card for its SDF shadow (`blur = 16`, grows by `2 * blur`).
pub const SHADOW_PAD: f32 = 32.0;

/// Tight integer-aligned surface box on screen covering `content` plus shadow
/// padding, clamped to `screen`.
/// The card itself, on whole pixels, with no room for the shadow.
pub fn card_box(content: Rect) -> Rect {
    let x = content.x.floor();
    let y = content.y.floor();
    let right = (content.x + content.w).ceil().max(x + 1.0);
    let bottom = (content.y + content.h).ceil().max(y + 1.0);
    Rect::new(x, y, right - x, bottom - y)
}

pub fn tight_box(content: Rect, screen: (f32, f32)) -> Rect {
    let x = (content.x - SHADOW_PAD).max(0.0).floor();
    let y = (content.y - SHADOW_PAD).max(0.0).floor();
    let right = (content.x + content.w + SHADOW_PAD).min(screen.0).ceil();
    let bottom = (content.y + content.h + SHADOW_PAD).min(screen.1).ceil();
    Rect::new(x, y, (right - x).max(1.0), (bottom - y).max(1.0))
}

/// Non-overlapping rectangles covering `band` minus `hole`, used for fullscreen
/// click-catcher input regions so clicks on the card go straight to the card.
pub fn outside_rects(band: Rect, hole: Rect) -> Vec<Rect> {
    if band.is_empty() {
        return Vec::new();
    }
    let cut = band.intersect(&hole);
    if cut.is_empty() {
        return vec![band];
    }
    let mut out = Vec::with_capacity(4);
    let top_h = cut.y - band.y;
    if top_h > 0.0 {
        out.push(Rect::new(band.x, band.y, band.w, top_h));
    }
    let bot_h = band.bottom() - cut.bottom();
    if bot_h > 0.0 {
        out.push(Rect::new(band.x, cut.bottom(), band.w, bot_h));
    }
    let left_w = cut.x - band.x;
    if left_w > 0.0 && cut.h > 0.0 {
        out.push(Rect::new(band.x, cut.y, left_w, cut.h));
    }
    let right_w = band.right() - cut.right();
    if right_w > 0.0 && cut.h > 0.0 {
        out.push(Rect::new(cut.right(), cut.y, right_w, cut.h));
    }
    out
}

pub const MENU_WIDTH: f32 = 260.0;
const MENU_PAD: f32 = 8.0;
const ROW: f32 = 34.0;
const SEPARATOR: f32 = 9.0;

/// A tray item's menu: its rows, a check or a dot for those that toggle, an
/// arrow for those that open more; the way back first, below the top.
pub fn menu_view(entries: &[Entry], back: bool, theme: &Theme) -> El<Msg> {
    let faint = Ink::Own(theme.colors.on_surface.alpha(0.38));
    let marks = entries.iter().any(|entry| entry.toggle.is_some());
    let row = |parts: Vec<El<Msg>>, on_press: Option<Msg>, key: i32| {
        El::press(10.0, parts, on_press)
            .key(("row", key))
            .padding(Edges {
                left: 10.0,
                right: 10.0,
                ..Edges::default()
            })
            .width(Size::Fill(1.0))
            .height(Size::Fixed(ROW))
    };
    let mut rows = Vec::new();
    if back {
        rows.push(row(
            vec![
                El::icon("chevron-left"),
                El::text("Back", Type::Body).width(Size::Fill(1.0)),
            ],
            Some(Msg::MenuBack),
            -1,
        ));
    }
    for entry in entries {
        if entry.separator {
            rows.push(
                El::row(
                    0.0,
                    vec![
                        El::block(Ink::Own(theme.colors.outline_variant), 0.5)
                            .width(Size::Fill(1.0))
                            .height(Size::Fixed(1.0)),
                    ],
                )
                .align(Align::Center)
                .padding(Edges {
                    left: 10.0,
                    right: 10.0,
                    ..Edges::default()
                })
                .width(Size::Fill(1.0))
                .height(Size::Fixed(SEPARATOR)),
            );
            continue;
        }
        let ink = if entry.enabled { Ink::OnSurface } else { faint };
        let mut parts = Vec::new();
        if marks {
            parts.push(match entry.toggle {
                Some((_, true)) => El::icon("check").ink(Ink::Primary),
                _ => El::spacer()
                    .width(Size::Fixed(theme.sizes.icon))
                    .height(Size::Fixed(theme.sizes.icon)),
            });
        }
        parts.push(
            El::text(&entry.label, Type::Body)
                .ink(ink)
                .ellipsis()
                .width(Size::Fill(1.0)),
        );
        if entry.submenu {
            parts.push(El::icon("chevron-right").ink(ink));
        }
        let used = if entry.submenu {
            Msg::MenuOpen(entry.id)
        } else {
            Msg::MenuPick(entry.id)
        };
        let on_press = entry.enabled.then_some(used);
        rows.push(row(parts, on_press, entry.id));
    }
    El::column(0.0, rows).stagger().padding(Edges::all(MENU_PAD)).fill()
}

/// `input` as the bar beneath sees it, `dx`, `dy` taken off its place.
pub fn shifted(input: &Input, dx: f32, dy: f32) -> Input {
    match input {
        Input::PointerEnter { x, y } => Input::PointerEnter { x: x - dx, y: y - dy },
        Input::PointerMove { x, y } => Input::PointerMove { x: x - dx, y: y - dy },
        Input::Press { button, x, y } => Input::Press {
            button: *button,
            x: x - dx,
            y: y - dy,
        },
        Input::Release { button, x, y } => Input::Release {
            button: *button,
            x: x - dx,
            y: y - dy,
        },
        other => other.clone(),
    }
}

/// Where `input` is, for those that have a place.
pub fn at(input: &Input) -> Option<(f32, f32)> {
    match input {
        Input::PointerEnter { x, y }
        | Input::PointerMove { x, y }
        | Input::Press { x, y, .. }
        | Input::Release { x, y, .. } => Some((*x, *y)),
        _ => None,
    }
}

/// What a panel at `to` grows out of, and goes back into: a line along the
/// edge of its part at `button` facing the panel, or along the bar's edge as
/// wide/tall as the panel. It grows away from the bar, never through the part.
pub fn origin(panels: crate::config::Panels, button: Rect, to: Rect, edge: crate::config::Edge) -> Rect {
    use crate::config::{Edge, Panels};
    match (panels, edge) {
        (Panels::Grow, Edge::Top) => Rect::new(button.x, button.bottom() - 1.0, button.w, 1.0),
        (Panels::Grow, Edge::Bottom) => Rect::new(button.x, button.y, button.w, 1.0),
        (Panels::Grow, Edge::Left) => Rect::new(button.right() - 1.0, button.y, 1.0, button.h),
        (Panels::Grow, Edge::Right) => Rect::new(button.x, button.y, 1.0, button.h),
        (Panels::Drop, Edge::Top) => Rect::new(to.x, to.y, to.w, 1.0),
        (Panels::Drop, Edge::Bottom) => Rect::new(to.x, to.bottom() - 1.0, to.w, 1.0),
        (Panels::Drop, Edge::Left) => Rect::new(to.x, to.y, 1.0, to.h),
        (Panels::Drop, Edge::Right) => Rect::new(to.right() - 1.0, to.y, 1.0, to.h),
    }
}

/// Where a panel `size` big goes for a part at `button`: beside the bar along
/// `edge`, centered on its part, kept `margin` in from the screen's edges.
pub fn place(
    button: Rect,
    size: (f32, f32),
    screen: (f32, f32),
    bar: Rect,
    edge: crate::config::Edge,
    margin: f32,
) -> Rect {
    use crate::config::Edge;
    let (w, h) = size;
    match edge {
        Edge::Top => {
            let x = (button.x + button.w / 2.0 - w / 2.0).clamp(margin, (screen.0 - margin - w).max(margin));
            Rect::new(x, bar.bottom() + 6.0, w, h)
        }
        Edge::Bottom => {
            let x = (button.x + button.w / 2.0 - w / 2.0).clamp(margin, (screen.0 - margin - w).max(margin));
            Rect::new(x, bar.y - 6.0 - h, w, h)
        }
        Edge::Left => {
            let y = (button.y + button.h / 2.0 - h / 2.0).clamp(margin, (screen.1 - margin - h).max(margin));
            Rect::new(bar.right() + 6.0, y, w, h)
        }
        Edge::Right => {
            let y = (button.y + button.h / 2.0 - h / 2.0).clamp(margin, (screen.1 - margin - h).max(margin));
            Rect::new((bar.x - 6.0 - w).max(margin), y, w, h)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panel_comes_from_the_edge_of_its_part_or_of_the_bar() {
        use crate::config::{Edge, Panels};
        let button = Rect::new(680.0, 12.0, 40.0, 32.0);
        let to = Rect::new(540.0, 54.0, 320.0, 300.0);
        assert_eq!(
            origin(Panels::Grow, button, to, Edge::Top),
            Rect::new(680.0, 43.0, 40.0, 1.0)
        );
        assert_eq!(
            origin(Panels::Grow, button, to, Edge::Bottom),
            Rect::new(680.0, 12.0, 40.0, 1.0)
        );
        assert_eq!(
            origin(Panels::Drop, button, to, Edge::Top),
            Rect::new(540.0, 54.0, 320.0, 1.0)
        );
        assert_eq!(
            origin(Panels::Drop, button, to, Edge::Bottom),
            Rect::new(540.0, 353.0, 320.0, 1.0)
        );
        let left_btn = Rect::new(12.0, 400.0, 32.0, 40.0);
        let left_to = Rect::new(54.0, 270.0, 320.0, 300.0);
        assert_eq!(
            origin(Panels::Grow, left_btn, left_to, Edge::Left),
            Rect::new(43.0, 400.0, 1.0, 40.0)
        );
        assert_eq!(
            origin(Panels::Drop, left_btn, left_to, Edge::Right),
            Rect::new(373.0, 270.0, 1.0, 300.0)
        );
    }

    #[test]
    fn a_panel_goes_under_its_part_and_stays_on_the_screen() {
        use crate::config::Edge;
        let bar = Rect::new(8.0, 8.0, 1384.0, 40.0);
        let middle = place(
            Rect::new(680.0, 12.0, 40.0, 32.0),
            (320.0, 300.0),
            (1400.0, 900.0),
            bar,
            Edge::Top,
            8.0,
        );
        assert_eq!(middle, Rect::new(540.0, 54.0, 320.0, 300.0));
        let edge = place(
            Rect::new(1350.0, 12.0, 30.0, 32.0),
            (260.0, 200.0),
            (1400.0, 900.0),
            bar,
            Edge::Top,
            8.0,
        );
        assert_eq!(edge.x, 1400.0 - 8.0 - 260.0);
        let bottom = Rect::new(8.0, 852.0, 1384.0, 40.0);
        let above = place(
            Rect::new(680.0, 856.0, 40.0, 32.0),
            (320.0, 300.0),
            (1400.0, 900.0),
            bottom,
            Edge::Bottom,
            8.0,
        );
        assert_eq!(above.y, 852.0 - 6.0 - 300.0);
        let left_bar = Rect::new(8.0, 8.0, 44.0, 884.0);
        let from_left = place(
            Rect::new(12.0, 430.0, 36.0, 40.0),
            (320.0, 300.0),
            (1400.0, 900.0),
            left_bar,
            Edge::Left,
            8.0,
        );
        assert_eq!(from_left, Rect::new(58.0, 300.0, 320.0, 300.0));
        let right_bar = Rect::new(1348.0, 8.0, 44.0, 884.0);
        let from_right = place(
            Rect::new(1352.0, 840.0, 36.0, 40.0),
            (320.0, 300.0),
            (1400.0, 900.0),
            right_bar,
            Edge::Right,
            8.0,
        );
        assert_eq!(from_right.x, 1348.0 - 6.0 - 320.0);
        assert_eq!(from_right.y, 900.0 - 8.0 - 300.0);
    }

    #[test]
    fn tight_box_pads_and_clamps_to_screen() {
        let b = tight_box(Rect::new(10.0, 40.0, 300.0, 200.0), (2560.0, 1440.0));
        assert_eq!(b, Rect::new(0.0, 8.0, 342.0, 264.0));
    }

    #[test]
    fn outside_rects_punches_hole_without_overlap() {
        let band = Rect::new(0.0, 40.0, 1000.0, 960.0);
        let hole = Rect::new(200.0, 100.0, 300.0, 400.0);
        let rects = outside_rects(band, hole);
        assert_eq!(rects.len(), 4);
        let total: f32 = rects.iter().map(|r| r.w * r.h).sum();
        assert_eq!(total, band.w * band.h - hole.w * hole.h);
        for r in &rects {
            assert!(r.intersect(&hole).is_empty());
        }
    }
}
