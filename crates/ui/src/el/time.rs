//! The time picker's own part: a clock button by a field, and the grid that
//! opens over everything from it, the hours and below them the minutes in
//! steps of five. An hour picked keeps it open for the minute; a minute
//! picked closes it.

use super::{TimeEl, tree::State};
use crate::{
    app::Frame,
    geometry::Rect,
    text::{Paragraph, Style, Text},
    theme::{Theme, state},
};

/// Hours, and minutes in steps of five: the cells, in that order.
pub const HOURS: usize = 24;
pub const MINUTES: usize = 12;
pub const CELLS: usize = HOURS + MINUTES;
pub const COLUMNS: usize = 6;
const CELL: (f32, f32) = (44.0, 34.0);
/// Room inside the grid's edge, and a group's title above its cells.
const EDGE: f32 = 8.0;
const TITLE: f32 = 26.0;

/// Its cell's words: "07" for the hour, "35" for the minute.
pub fn word(cell: usize) -> String {
    if cell < HOURS {
        format!("{cell:02}")
    } else {
        format!("{:02}", (cell - HOURS) * 5)
    }
}

/// The hour or minute `cell` is: (true, 7) for 07, (false, 35) for :35.
pub fn value(cell: usize) -> (bool, u32) {
    if cell < HOURS {
        (true, cell as u32)
    } else {
        (false, ((cell - HOURS) * 5) as u32)
    }
}

/// The cells marked chosen: its hour's, and its minute's where it is on
/// the grid.
pub fn chosen<M>(time: &TimeEl<M>) -> [Option<usize>; 2] {
    [
        time.hour.filter(|hour| *hour < 24).map(|hour| hour as usize),
        time.minute
            .filter(|minute| minute % 5 == 0 && *minute < 60)
            .map(|minute| HOURS + minute as usize / 5),
    ]
}

fn style(theme: &Theme) -> Style {
    Style {
        size: theme.sizes.body,
        weight: 400.0,
        family: None,
        tabular: true,
    }
}

fn title(theme: &Theme) -> Style {
    Style {
        size: theme.sizes.small,
        weight: 600.0,
        family: None,
        tabular: false,
    }
}

/// The two titles, then each cell's words.
pub fn paragraphs(text: &mut Text, theme: &Theme, scale: f32) -> Vec<Paragraph> {
    let mut all = vec![
        text.layout("Hour", &title(theme), scale, None, false),
        text.layout("Minute", &title(theme), scale, None, false),
    ];
    all.extend((0..CELLS).map(|cell| text.layout(&word(cell), &style(theme), scale, None, false)));
    all
}

/// Its button: square, as tall as a control.
pub fn measure(theme: &Theme) -> (f32, f32) {
    (theme.sizes.control, theme.sizes.control)
}

fn rows(cells: usize) -> f32 {
    cells.div_ceil(COLUMNS) as f32
}

/// Where its grid opens: under its button, its right edge at the button's,
/// or over it where there is no room below, inside `bounds`.
pub fn popup(rect: Rect, bounds: Rect) -> Rect {
    let width = 2.0 * EDGE + COLUMNS as f32 * CELL.0;
    let height = 2.0 * EDGE + 2.0 * TITLE + (rows(HOURS) + rows(MINUTES)) * CELL.1 + EDGE;
    let x = (rect.right() - width).clamp(bounds.x, (bounds.right() - width).max(bounds.x));
    let below = rect.bottom() + 4.0 + height <= bounds.bottom();
    let y = if below {
        rect.bottom() + 4.0
    } else {
        (rect.y - 4.0 - height).max(bounds.y)
    };
    Rect::new(x, y, width, height)
}

/// Where a group's title is, and its first cell's top.
fn group_top(popup: Rect, hours: bool) -> f32 {
    if hours {
        popup.y + EDGE
    } else {
        popup.y + EDGE + TITLE + rows(HOURS) * CELL.1 + EDGE
    }
}

/// The rect of `cell` in an open `popup`.
pub fn cell_rect(popup: Rect, cell: usize) -> Rect {
    let (hours, at) = if cell < HOURS {
        (true, cell)
    } else {
        (false, cell - HOURS)
    };
    let top = group_top(popup, hours) + TITLE;
    Rect::new(
        popup.x + EDGE + (at % COLUMNS) as f32 * CELL.0,
        top + (at / COLUMNS) as f32 * CELL.1,
        CELL.0,
        CELL.1,
    )
}

/// The cell at `x`, `y` in an open `popup`.
pub fn cell_at(popup: Rect, x: f32, y: f32) -> Option<usize> {
    (0..CELLS).find(|cell| cell_rect(popup, *cell).contains(x, y))
}

/// The cell the arrows go to from `cell`: by a column across, a row up or
/// down, from the hours' last row into the minutes and back.
pub fn step(cell: usize, dx: isize, dy: isize) -> usize {
    let (group, at) = if cell < HOURS { (0, cell) } else { (1, cell - HOURS) };
    let (row, column) = (at / COLUMNS, at % COLUMNS);
    let column = (column as isize + dx).clamp(0, COLUMNS as isize - 1) as usize;
    let last = [HOURS / COLUMNS - 1, MINUTES / COLUMNS - 1];
    let (group, row) = match (group, row as isize + dy) {
        (0, r) if r > last[0] as isize => (1, 0),
        (1, r) if r < 0 => (0, last[0]),
        (g, r) => (g, r.clamp(0, last[g] as isize) as usize),
    };
    let base = if group == 0 { 0 } else { HOURS };
    base + row * COLUMNS + column
}

/// Its button: a clock, lit under the pointer and while its grid is open.
pub fn paint(time: &TimeEl<impl Sized>, rect: Rect, state: &State, focused: bool, frame: &mut Frame, theme: &Theme) {
    let colors = &theme.colors;
    let enabled = time.on_pick.is_some();
    let radius = rect.h / 2.0;
    let open = state.value.value.clamp(0.0, 1.0);
    frame.fill(rect, radius, colors.secondary_container.alpha(open));
    if enabled {
        let layer = state.hover.value * state::HOVER + state.press.value.clamp(0.0, 1.0) * state::PRESS;
        frame.fill(rect, radius, colors.on_surface.alpha(layer));
    }
    let ink = if enabled {
        colors.on_surface_variant.mix(colors.on_secondary_container, open)
    } else {
        colors.on_surface.alpha(state::DISABLED_CONTENT)
    };
    let size = theme.sizes.icon;
    let icon = Rect::new(
        rect.x + (rect.w - size) / 2.0,
        rect.y + (rect.h - size) / 2.0,
        size,
        size,
    );
    frame.icon("clock", icon, ink);
    if focused {
        super::kinds::ring(frame, rect, radius, state, theme);
    }
}

/// Its grid, over everything, as far open as its spring has come: the
/// chosen hour and minute marked, the highlighted cell lit.
pub fn paint_popup<M>(
    time: &TimeEl<M>,
    rect: Rect,
    bounds: Rect,
    state: &State,
    paragraphs: &[Paragraph],
    frame: &mut Frame,
    theme: &Theme,
) {
    let open = state.value.value.clamp(0.0, 1.0);
    if open <= 0.0 || paragraphs.len() < 2 + CELLS {
        return;
    }
    let colors = &theme.colors;
    let whole = popup(rect, bounds);
    // It unrolls from its top.
    let shown = Rect::new(whole.x, whole.y, whole.w, whole.h * (0.6 + 0.4 * open));
    let radius = theme.sizes.radius;
    frame.shadow(shown, radius, 12.0, colors.shadow.alpha(0.4 * open));
    frame.fill(shown, radius, colors.surface_container_high.alpha(open));
    let outer = frame.clip_within(shown);
    for (group, hours) in [true, false].into_iter().enumerate() {
        let title = &paragraphs[group];
        let y = group_top(whole, hours) + (TITLE - title.height()) / 2.0;
        frame.text(title, whole.x + EDGE + 6.0, y, colors.on_surface_variant.alpha(open));
    }
    let chosen = chosen(time);
    let round = theme.sizes.radius_inner * 2.0;
    for (cell, paragraph) in paragraphs[2..].iter().enumerate() {
        let at = cell_rect(whole, cell);
        let place = Rect::new(at.x + 2.0, at.y + 2.0, at.w - 4.0, at.h - 4.0);
        let picked = chosen.contains(&Some(cell));
        if picked {
            frame.fill(place, round, colors.primary.alpha(open));
        }
        if state.hover_row == Some(cell) {
            frame.fill(place, round, colors.on_surface.alpha(state::HOVER * 1.5 * open));
        }
        let ink = if picked { colors.on_primary } else { colors.on_surface };
        frame.text(
            paragraph,
            place.x + (place.w - paragraph.width()) / 2.0,
            place.y + (place.h - paragraph.height()) / 2.0,
            ink.alpha(open),
        );
    }
    frame.clip(outer);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arrows_go_across_the_grid_and_between_hours_and_minutes() {
        assert_eq!(step(0, 1, 0), 1);
        assert_eq!(step(5, 1, 0), 5);
        assert_eq!(step(0, 0, -1), 0);
        // From the hours' last row down into the minutes, and back up.
        assert_eq!(step(19, 0, 1), HOURS + 1);
        assert_eq!(step(HOURS + 1, 0, -1), 19);
        assert_eq!(step(CELLS - 1, 0, 1), CELLS - 1);
    }

    #[test]
    fn each_cell_has_its_place_and_its_value() {
        let popup = popup(Rect::new(300.0, 0.0, 40.0, 40.0), Rect::new(0.0, 0.0, 800.0, 800.0));
        assert_eq!(popup.right(), 340.0);
        for cell in 0..CELLS {
            let at = cell_rect(popup, cell);
            assert_eq!(cell_at(popup, at.x + at.w / 2.0, at.y + at.h / 2.0), Some(cell));
        }
        assert_eq!((word(7), word(HOURS + 7)), ("07".into(), "35".into()));
        assert_eq!((value(7), value(HOURS + 7)), ((true, 7), (false, 35)));
    }
}
