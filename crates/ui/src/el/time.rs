//! A field's list of times: it opens under the field, the hours in a column
//! of their own and the minutes in quarters beside them, both in sight at
//! once. An hour picked keeps it open for the minute; a minute picked
//! closes it. Any other time is typed in the field.

use super::{TimeEl, tree::State};
use crate::{
    app::Frame,
    geometry::Rect,
    text::{Paragraph, Style, Text},
    theme::{Theme, state},
};

/// Hours, then minutes in quarters: the cells, in that order.
pub const HOURS: usize = 24;
pub const MINUTES: usize = 4;
pub const CELLS: usize = HOURS + MINUTES;
/// How far apart the minutes offered are.
pub const STEP: u32 = 15;
const ROW: f32 = 32.0;
const COLUMN: f32 = 64.0;
/// Rows in sight: the hours scroll, the minutes all show.
const SHOWN: usize = 7;
/// Room inside the list's edge, and between its columns.
const EDGE: f32 = 6.0;
const GAP: f32 = 4.0;

/// Its cell's words: "07" for the hour, "45" for the minute.
pub fn word(cell: usize) -> String {
    let (_, value) = value(cell);
    format!("{value:02}")
}

/// The hour or minute `cell` is: (true, 7) for 07, (false, 45) for :45.
pub fn value(cell: usize) -> (bool, u32) {
    if cell < HOURS {
        (true, cell as u32)
    } else {
        (false, (cell - HOURS) as u32 * STEP)
    }
}

/// The cells marked chosen: its hour's, and its minute's where it is one
/// offered.
pub fn chosen<M>(time: &TimeEl<M>) -> [Option<usize>; 2] {
    [
        time.hour.filter(|hour| *hour < 24).map(|hour| hour as usize),
        time.minute
            .filter(|minute| minute % STEP == 0 && *minute < 60)
            .map(|minute| HOURS + (minute / STEP) as usize),
    ]
}

fn style(theme: &Theme) -> Style {
    Style {
        size: theme.sizes.body,
        weight: 400.0,
        family: theme.font.clone(),
        tabular: true,
    }
}

/// Each cell's words, in order.
pub fn paragraphs(text: &mut Text, theme: &Theme, scale: f32) -> Vec<Paragraph> {
    (0..CELLS)
        .map(|cell| text.layout(&word(cell), &style(theme), scale, None, false))
        .collect()
}

/// Where the list opens: under its field, from its left edge, or over it
/// where there is no room below, inside `bounds`.
pub fn popup(field: Rect, bounds: Rect) -> Rect {
    let width = 2.0 * EDGE + 2.0 * COLUMN + GAP;
    let height = 2.0 * EDGE + SHOWN as f32 * ROW;
    let x = field.x.clamp(bounds.x, (bounds.right() - width).max(bounds.x));
    let below = field.bottom() + 4.0 + height <= bounds.bottom();
    let y = if below {
        field.bottom() + 4.0
    } else {
        (field.y - 4.0 - height).max(bounds.y)
    };
    Rect::new(x, y, width, height)
}

/// The hours' column: what of it shows.
fn hours_window(popup: Rect) -> Rect {
    Rect::new(popup.x + EDGE, popup.y + EDGE, COLUMN, SHOWN as f32 * ROW)
}

/// How far the hours scroll at most.
pub fn max_scroll() -> f32 {
    (HOURS - SHOWN) as f32 * ROW
}

/// The hours scrolled for `hour` to be in the middle.
pub fn scroll_to(hour: usize) -> f32 {
    (hour as f32 * ROW - (SHOWN as f32 - 1.0) / 2.0 * ROW).clamp(0.0, max_scroll())
}

/// The hours scrolled as little as takes for `cell` to show, from `scroll`.
pub fn scroll_showing(cell: usize, scroll: f32) -> f32 {
    if cell >= HOURS {
        return scroll;
    }
    let top = cell as f32 * ROW;
    let shown = SHOWN as f32 * ROW;
    if top < scroll {
        top
    } else if top + ROW > scroll + shown {
        top + ROW - shown
    } else {
        scroll
    }
}

/// The rect of `cell` in an open `popup`, the hours scrolled `scroll`.
pub fn cell_rect(popup: Rect, cell: usize, scroll: f32) -> Rect {
    if cell < HOURS {
        let window = hours_window(popup);
        Rect::new(window.x, window.y + cell as f32 * ROW - scroll, COLUMN, ROW)
    } else {
        Rect::new(
            popup.x + EDGE + COLUMN + GAP,
            popup.y + EDGE + (cell - HOURS) as f32 * ROW,
            COLUMN,
            ROW,
        )
    }
}

/// The cell at `x`, `y` in an open `popup`: an hour only where it shows.
pub fn cell_at(popup: Rect, scroll: f32, x: f32, y: f32) -> Option<usize> {
    (0..CELLS).find(|cell| {
        let at = cell_rect(popup, *cell, scroll);
        at.contains(x, y) && (*cell >= HOURS || hours_window(popup).contains(x, y))
    })
}

/// Whether `x`, `y` is on the hours' column: what the wheel scrolls.
pub fn on_hours(popup: Rect, x: f32, y: f32) -> bool {
    hours_window(popup).contains(x, y)
}

/// The cell the arrows go to from `cell`: up and down its column, and
/// across to the other at the same row, as near as there is one.
pub fn step(cell: usize, dx: isize, dy: isize, scroll: f32) -> usize {
    if dx < 0 && cell >= HOURS {
        // Back to the hours: the one across from it, among those showing.
        let row = (cell - HOURS) as f32;
        return ((scroll / ROW).round() + row).clamp(0.0, (HOURS - 1) as f32) as usize;
    }
    if dx > 0 && cell < HOURS {
        let row = (cell as f32 * ROW - scroll) / ROW;
        return HOURS + (row.round().clamp(0.0, (MINUTES - 1) as f32) as usize);
    }
    let (base, count, at) = if cell < HOURS {
        (0, HOURS, cell)
    } else {
        (HOURS, MINUTES, cell - HOURS)
    };
    base + (at as isize + dy).clamp(0, count as isize - 1) as usize
}

/// The list over everything, as far open as its spring has come: the
/// chosen hour and minute marked, the lit cell lit.
pub fn paint_popup<M>(
    time: &TimeEl<M>,
    field: Rect,
    bounds: Rect,
    state: &State,
    paragraphs: &[Paragraph],
    frame: &mut Frame,
    theme: &Theme,
) {
    let open = state.value.value.clamp(0.0, 1.0);
    if open <= 0.0 || paragraphs.len() < CELLS {
        return;
    }
    let colors = &theme.colors;
    let whole = popup(field, bounds);
    // It unrolls from its top.
    let shown = Rect::new(whole.x, whole.y, whole.w, whole.h * (0.6 + 0.4 * open));
    let radius = theme.sizes.radius;
    frame.shadow(shown, radius, 12.0, colors.shadow.alpha(0.4 * open));
    frame.fill(shown, radius, colors.surface_container_high.alpha(open));
    let outer = frame.clip_within(shown);
    // Between the columns, a line.
    let line_x = whole.x + EDGE + COLUMN + GAP / 2.0;
    frame.fill(
        Rect::new(line_x - 0.5, whole.y + EDGE, 1.0, whole.h - 2.0 * EDGE),
        0.0,
        colors.outline_variant.alpha(open),
    );
    let scroll = state.scroll.value;
    let chosen = chosen(time);
    let round = theme.sizes.radius_inner * 2.0;
    let hours = frame.clip_within(hours_window(whole));
    for (cell, paragraph) in paragraphs.iter().take(CELLS).enumerate() {
        if cell == HOURS {
            frame.clip(hours);
        }
        let at = cell_rect(whole, cell, scroll);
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
    fn the_arrows_go_down_each_column_and_across_to_the_other() {
        assert_eq!(step(0, 0, 1, 0.0), 1);
        assert_eq!(step(0, 0, -1, 0.0), 0);
        assert_eq!(step(HOURS - 1, 0, 1, max_scroll()), HOURS - 1);
        // Across from the third hour showing to the third minute, and back.
        assert_eq!(step(2, 1, 0, 0.0), HOURS + 2);
        assert_eq!(step(HOURS + 2, -1, 0, 0.0), 2);
        assert_eq!(
            step(HOURS + 2, -1, 0, scroll_to(22)),
            (scroll_to(22) / ROW) as usize + 2
        );
        // Past the last minute, the last.
        assert_eq!(step(CELLS - 1, 0, 1, 0.0), CELLS - 1);
    }

    #[test]
    fn each_cell_has_its_place_and_its_value_and_the_hours_scroll() {
        let popup = popup(Rect::new(300.0, 0.0, 110.0, 40.0), Rect::new(0.0, 0.0, 800.0, 800.0));
        assert_eq!(popup.x, 300.0);
        let scroll = scroll_to(22);
        for cell in 0..CELLS {
            let at = cell_rect(popup, cell, scroll);
            let found = cell_at(popup, scroll, at.x + at.w / 2.0, at.y + at.h / 2.0);
            // Hours scrolled out of sight are not there to pick.
            let showing = cell >= HOURS || hours_window(popup).contains(at.x + 1.0, at.y + at.h / 2.0);
            assert_eq!(found, showing.then_some(cell), "cell {cell}");
        }
        assert_eq!((word(7), word(HOURS + 3)), ("07".into(), "45".into()));
        assert_eq!((value(7), value(HOURS + 3)), ((true, 7), (false, 45)));
        // 22 in sight, in the middle as far as the end lets it.
        let at = cell_rect(popup, 22, scroll);
        assert!(hours_window(popup).contains(at.x + 1.0, at.y + 1.0));
        assert_eq!(scroll_showing(0, scroll), 0.0);
        assert_eq!(scroll_showing(22, scroll), scroll);
    }
}
