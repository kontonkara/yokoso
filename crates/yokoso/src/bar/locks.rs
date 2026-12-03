//! Caps Lock / Num Lock bar indicator (hidden when both locks are off).

use std::fs;

use yokoso_ui::el::{Edges, El, Ink, Size, Type};

use super::Msg;

/// Current keyboard lock LED states read from `/sys/class/leds`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Locks {
    pub caps: bool,
    pub num: bool,
}

/// Reads active Caps Lock and Num Lock states from `/sys/class/leds/*`.
pub fn read() -> Locks {
    let mut state = Locks::default();
    let Ok(entries) = fs::read_dir("/sys/class/leds") else {
        return state;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let is_caps = name.ends_with("::capslock");
        let is_num = name.ends_with("::numlock");
        if !is_caps && !is_num {
            continue;
        }
        let on = fs::read_to_string(entry.path().join("brightness"))
            .ok()
            .and_then(|s| s.trim().parse::<u32>().ok())
            .is_some_and(|v| v > 0);
        if is_caps {
            state.caps |= on;
        }
        if is_num {
            state.num |= on;
        }
    }
    state
}

/// Bar part: hidden when both Caps Lock and Num Lock are off.
pub fn view(locks: Locks, pad: Edges) -> Option<El<Msg>> {
    if !locks.caps && !locks.num {
        return None;
    }
    let mut badges = Vec::new();
    let mut tip = Vec::new();
    if locks.caps {
        badges.push(El::text("CAPS", Type::Label).weight(700.0).ink(Ink::Primary));
        tip.push("Caps Lock on");
    }
    if locks.num {
        badges.push(El::text("NUM", Type::Label).weight(700.0).ink(Ink::OnSurfaceVariant));
        tip.push("Num Lock on");
    }
    Some(
        El::press(6.0, badges, None)
            .key("locks")
            .padding(pad)
            .height(Size::Fill(1.0))
            .tooltip(tip.join(" \u{b7} ")),
    )
}
