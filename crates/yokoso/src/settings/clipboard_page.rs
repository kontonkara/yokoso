//! The clipboard's page: whether what is copied is remembered, how much of
//! it, and whether it outlasts the shell.

use yokoso_ui::el::{El, Size};

use super::{Key, Msg, Settings};

pub const ENABLED: Key = &["clipboard", "enabled"];
pub const SIZE: Key = &["clipboard", "size"];
pub const MAX_BYTES: Key = &["clipboard", "max_bytes"];
pub const KEEP: Key = &["clipboard", "keep"];

/// The longest text is set in kilobytes.
const KILO: f32 = 1024.0;

impl Settings {
    pub(super) fn clipboard(&self) -> Vec<El<Msg>> {
        let clipboard = &self.store.config.clipboard;
        let toggle = |key: Key, on: bool| El::toggle(on, false, Some(Msg::Set(key, toml::Value::Boolean(!on))));
        let longest = El::slider(
            (clipboard.max_bytes as f32 / KILO).round(),
            16.0,
            4096.0,
            16.0,
            Some(|kilobytes: f32| Msg::Set(MAX_BYTES, toml::Value::Integer((kilobytes.round() * KILO) as i64))),
        )
        .show_value()
        .width(Size::Fixed(220.0));
        vec![self.group(
            "History",
            vec![
                self.setting(
                    ENABLED,
                    "Remember what is copied",
                    "Texts copied are kept, to copy again from the launcher: /clip. Off, what was kept is forgotten.",
                    toggle(ENABLED, clipboard.enabled),
                ),
                self.setting(
                    SIZE,
                    "Texts kept",
                    "The oldest goes as one more comes.",
                    self.count_slider(SIZE, clipboard.size as f32, 10.0, 500.0, 10.0),
                ),
                self.setting(
                    MAX_BYTES,
                    "Longest text",
                    "In kilobytes; a longer one is let go by.",
                    longest,
                ),
                self.setting(
                    KEEP,
                    "Outlasts the shell",
                    "Kept on disk, yours alone to read; else in memory, gone when the shell stops.",
                    toggle(KEEP, clipboard.keep),
                ),
            ],
        )]
    }
}
