//! Active focused window title bar module.

use yokoso_ui::el::{Edges, El, Ink, Size, Type};

use super::Msg;
use crate::niri::State;

/// Maximum characters shown on the bar before eliding with an ellipsis.
const MAX_CHARS: usize = 42;

fn shorten(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let kept: String = text.chars().take(max - 1).collect();
    format!("{}\u{2026}", kept.trim_end())
}

/// Returns the focused window's display title (falling back to `app_id`).
pub fn active_title(niri: &State) -> Option<String> {
    let win = niri.windows.values().find(|w| w.is_focused)?;
    let title = win
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| win.app_id.as_deref().map(str::trim).filter(|s| !s.is_empty()))?;
    Some(title.to_owned())
}

/// Bar part showing the currently focused window title; `None` when nothing is
/// focused.
pub fn view(niri: &State, pad: Edges) -> Option<El<Msg>> {
    let full = active_title(niri)?;
    let shown = shorten(&full, MAX_CHARS);
    Some(
        El::press(0.0, vec![El::text(shown, Type::Body).ink(Ink::OnSurface)], None)
            .key("title")
            .padding(pad)
            .height(Size::Fill(1.0))
            .tooltip(full),
    )
}
