//! A stretch of the day on a bar of its 24 hours: from one handle to the
//! other, over midnight where it ends before it starts. The handles go by
//! steps; above each, its time; below the bar, the hours.

use super::{DayEl, tree::State};
use crate::{
    app::Frame,
    geometry::Rect,
    text::{Paragraph, Style, Text},
    theme::{Theme, state},
};

/// Minutes in the day.
pub const DAY: u32 = 24 * 60;
/// The hours written under the bar.
const TICKS: [u32; 5] = [0, 6, 12, 18, 24];
/// Room for the times above the bar, the bar, and the hours under it.
const LABEL: f32 = 20.0;
const BAR: f32 = 28.0;
const TICK: f32 = 18.0;
const HANDLE: (f32, f32) = (6.0, 36.0);
/// Room at either end, for a handle and its time to stay inside.
const END: f32 = 22.0;

/// "07:30" for 450.
pub fn word(minutes: u32) -> String {
    format!("{:02}:{:02}", minutes / 60 % 24, minutes % 60)
}

fn style(theme: &Theme, weight: f32) -> Style {
    Style {
        size: theme.sizes.small,
        weight,
        family: theme.font.clone(),
        tabular: true,
    }
}

/// The two times, then the hours under the bar.
pub fn paragraphs<M>(day: &DayEl<M>, text: &mut Text, theme: &Theme, scale: f32) -> Vec<Paragraph> {
    let mut all = vec![
        text.layout(&word(day.from), &style(theme, 600.0), scale, None, false),
        text.layout(&word(day.until), &style(theme, 600.0), scale, None, false),
    ];
    all.extend(
        TICKS
            .iter()
            .map(|hour| text.layout(&hour.to_string(), &style(theme, 400.0), scale, None, false)),
    );
    all
}

/// As wide as it is let be, at least a day's worth; its three rows tall.
pub fn measure(max: Option<f32>) -> (f32, f32) {
    (480.0f32.min(max.unwrap_or(f32::MAX)), LABEL + BAR + TICK)
}

/// The bar itself in `rect`.
pub fn bar(rect: Rect) -> Rect {
    Rect::new(rect.x + END, rect.y + LABEL, (rect.w - 2.0 * END).max(1.0), BAR)
}

/// Where `minutes` is across the bar.
pub fn x_of(bar: Rect, minutes: u32) -> f32 {
    bar.x + minutes.min(DAY) as f32 / DAY as f32 * bar.w
}

/// The minutes at `x`, on a step of `step`, within the day.
pub fn minutes_at(bar: Rect, x: f32, step: u32) -> u32 {
    let raw = ((x - bar.x) / bar.w).clamp(0.0, 1.0) * DAY as f32;
    let step = step.max(1);
    ((raw / step as f32).round() as u32 * step).min(DAY - step)
}

/// Which handle is nearer `x`: 0 its start, 1 its end.
pub fn nearer<M>(day: &DayEl<M>, bar: Rect, x: f32) -> usize {
    let from = (x - x_of(bar, day.from)).abs();
    let until = (x - x_of(bar, day.until)).abs();
    usize::from(until < from)
}

/// The stretch, as shares of the day: one piece, or two where it goes
/// over midnight.
fn pieces(from: f32, until: f32) -> Vec<(f32, f32)> {
    if from <= until {
        vec![(from, until)]
    } else {
        vec![(from, 1.0), (0.0, until)]
    }
}

pub fn paint<M>(
    day: &DayEl<M>,
    rect: Rect,
    state: &State,
    paragraphs: &[Paragraph],
    focused: bool,
    frame: &mut Frame,
    theme: &Theme,
) {
    let colors = &theme.colors;
    let enabled = day.on_change.is_some();
    let bar = bar(rect);
    let radius = theme.sizes.radius_inner * 2.0;
    frame.fill(bar, radius, colors.secondary_container);
    // Its ends where their springs have come to, gliding as on a slider.
    let shown = state.ends.map(|end| end.value.clamp(0.0, 1.0));
    let across = |share: f32| bar.x + share * bar.w;
    let stretch = if enabled {
        colors.primary.alpha(0.55)
    } else {
        colors.on_surface.alpha(state::DISABLED_CONTAINER)
    };
    for (start, end) in pieces(shown[0], shown[1]) {
        let (left, right) = (across(start), across(end));
        frame.fill(Rect::new(left, bar.y, (right - left).max(0.0), bar.h), radius, stretch);
    }
    // The hours: a mark across the bar, its number under it.
    for (at, hour) in TICKS.iter().enumerate() {
        let x = x_of(bar, hour * 60);
        if *hour != 0 && *hour != 24 {
            frame.fill(
                Rect::new(x - 0.5, bar.y + 4.0, 1.0, bar.h - 8.0),
                0.0,
                colors.outline_variant,
            );
        }
        if let Some(number) = paragraphs.get(2 + at) {
            frame.text(
                number,
                x - number.width() / 2.0,
                bar.bottom() + 2.0,
                colors.on_surface_variant,
            );
        }
    }
    // The handles, each with its time above it; the one the keys move
    // ringed while focused. Close together, the times keep apart.
    let lit = state.hover_row.unwrap_or(0);
    let xs = shown.map(across);
    for (at, &x) in xs.iter().enumerate() {
        let handle = Rect::new(x - HANDLE.0 / 2.0, bar.y + (bar.h - HANDLE.1) / 2.0, HANDLE.0, HANDLE.1);
        let ink = if enabled { colors.primary } else { stretch };
        frame.fill(handle, HANDLE.0 / 2.0, ink);
        if enabled && state.hover.value > 0.0 {
            let halo = Rect::new(x - 10.0, handle.y - 2.0, 20.0, handle.h + 4.0);
            frame.fill(halo, 10.0, ink.alpha(state.hover.value * state::HOVER));
        }
        if focused && at == lit {
            super::kinds::ring(frame, handle, HANDLE.0 / 2.0, state, theme);
        }
        if let Some(time) = paragraphs.get(at) {
            let other = xs[1 - at];
            let apart = time.width() + 6.0;
            let mut left = x - time.width() / 2.0;
            if (x - other).abs() < apart {
                left = if x <= other { x - time.width() } else { x };
            }
            let left = left.clamp(rect.x, rect.right() - time.width());
            frame.text(time, left, rect.y + (LABEL - time.height()) / 2.0, colors.on_surface);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minutes_and_places_on_the_bar_agree() {
        let bar = Rect::new(10.0, 0.0, 480.0, 28.0);
        for minutes in (0..DAY).step_by(15) {
            assert_eq!(minutes_at(bar, x_of(bar, minutes), 15), minutes);
        }
        // Past the end, the last step of the day; before the start, midnight.
        assert_eq!(minutes_at(bar, 1000.0, 15), DAY - 15);
        assert_eq!(minutes_at(bar, -5.0, 15), 0);
        assert_eq!(
            (word(450), word(0), word(1425)),
            ("07:30".into(), "00:00".into(), "23:45".into())
        );
    }

    #[test]
    fn over_midnight_it_is_two_pieces() {
        assert_eq!(pieces(0.75, 0.25), vec![(0.75, 1.0), (0.0, 0.25)]);
        assert_eq!(pieces(0.25, 0.5), vec![(0.25, 0.5)]);
    }
}
