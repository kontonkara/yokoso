//! The shell's own icons: simple strokes on a 24 pixel grid, drawn at the
//! size and scale asked, kept in the atlas as masks and painted in any color
//! of the theme.

use std::collections::HashMap;

use crate::{
    atlas::Uv,
    geometry::{Color, Rect},
    paint::Painter,
};

/// Each icon: its name and the inside of its SVG, strokes 2 wide, round.
const SET: &[(&str, &str)] = &[
    ("chevron-right", r#"<path d="M9 6l6 6-6 6"/>"#),
    ("chevron-down", r#"<path d="M6 9l6 6 6-6"/>"#),
    ("chevron-left", r#"<path d="M15 6l-6 6 6 6"/>"#),
    ("chevron-up", r#"<path d="M6 15l6-6 6 6"/>"#),
    ("check", r#"<path d="M5 12.5l4.5 4.5L19 7.5"/>"#),
    ("close", r#"<path d="M6 6l12 12M18 6L6 18"/>"#),
    ("plus", r#"<path d="M12 5v14M5 12h14"/>"#),
    ("minus", r#"<path d="M5 12h14"/>"#),
    (
        "clock",
        r#"<circle cx="12" cy="12" r="8.5"/><path d="M12 7.5V12l3 2"/>"#,
    ),
    (
        "grip",
        r#"<g fill="black" stroke="none"><circle cx="9" cy="6.5" r="1.4"/><circle cx="15" cy="6.5" r="1.4"/><circle cx="9" cy="12" r="1.4"/><circle cx="15" cy="12" r="1.4"/><circle cx="9" cy="17.5" r="1.4"/><circle cx="15" cy="17.5" r="1.4"/></g>"#,
    ),
    (
        "wifi",
        r#"<path d="M2.5 9a14 14 0 0 1 19 0M5.5 12.5a9.5 9.5 0 0 1 13 0M8.5 16a5 5 0 0 1 7 0"/><circle cx="12" cy="19.5" r="1.2" fill="black" stroke="none"/>"#,
    ),
    // Less of the Wi-Fi, by strength: over the whole one, faint.
    (
        "wifi-2",
        r#"<path d="M5.5 12.5a9.5 9.5 0 0 1 13 0M8.5 16a5 5 0 0 1 7 0"/><circle cx="12" cy="19.5" r="1.2" fill="black" stroke="none"/>"#,
    ),
    (
        "wifi-1",
        r#"<path d="M8.5 16a5 5 0 0 1 7 0"/><circle cx="12" cy="19.5" r="1.2" fill="black" stroke="none"/>"#,
    ),
    (
        "wifi-0",
        r#"<circle cx="12" cy="19.5" r="1.2" fill="black" stroke="none"/>"#,
    ),
    (
        "wifi-off",
        r#"<path d="M2.5 9a14 14 0 0 1 4.5-2.9M11 5.1a14 14 0 0 1 10.5 3.9M5.5 12.5a9.5 9.5 0 0 1 4-2.3M8.5 16a5 5 0 0 1 7 0M3 3l18 18"/>"#,
    ),
    (
        "ethernet",
        r#"<path d="M5 8.5h14v9.5H5zM9 8.5V5.5h6v3M9 14v2M12 14v2M15 14v2"/>"#,
    ),
    (
        "airplane",
        r#"<path d="M12 2.5c-.9 0-1.5.9-1.5 2v5.2L3 14v2l7.5-2.4v4.8L8.5 20v1.5L12 20.5l3.5 1V20l-2-1.6v-4.8L21 16v-2l-7.5-4.3V4.5c0-1.1-.6-2-1.5-2z"/>"#,
    ),
    (
        "shield",
        r#"<path d="M12 3l7 3v5.5c0 4.3-3 7.8-7 9.5-4-1.7-7-5.2-7-9.5V6z"/>"#,
    ),
    (
        "fingerprint",
        r#"<path d="M6.5 9.5a5.5 5.5 0 0 1 11 0v2c0 3-.5 5.5-2 8M9.5 11.5a2.5 2.5 0 0 1 5 0v1c0 2.5-.5 4.8-1.8 7M12 12v2.5c0 1.8-.3 3.4-1 5M5 13.5c0 2-.3 3.5-1 5M19 13.5c0 1.5-.2 3-.6 4.5"/>"#,
    ),
    ("bluetooth", r#"<path d="M7 7l10 10-5 5V2l5 5L7 17"/>"#),
    (
        "moon",
        r#"<path d="M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5z"/>"#,
    ),
    (
        "sun",
        r#"<circle cx="12" cy="12" r="4"/><path d="M12 2.5v2M12 19.5v2M2.5 12h2M19.5 12h2M5.3 5.3l1.4 1.4M17.3 17.3l1.4 1.4M5.3 18.7l1.4-1.4M17.3 6.7l1.4-1.4"/>"#,
    ),
    (
        "cloud",
        r#"<path d="M7 18h10a4 4 0 0 0 .8-7.9A5.5 5.5 0 0 0 7.2 9.4 3.8 3.8 0 0 0 7 18z"/>"#,
    ),
    (
        "cloud-rain",
        r#"<path d="M6.5 15.5h11a3.5 3.5 0 0 0 .7-6.9A5 5 0 0 0 8.4 7.8a3.5 3.5 0 0 0-1.9 7.7zM8.5 19l-1 2.5M12.5 19l-1 2.5M16.5 19l-1 2.5"/>"#,
    ),
    (
        "cloud-snow",
        r#"<path d="M6.5 15.5h11a3.5 3.5 0 0 0 .7-6.9A5 5 0 0 0 8.4 7.8a3.5 3.5 0 0 0-1.9 7.7z"/><circle cx="8" cy="19.5" r="1.1" fill="black" stroke="none"/><circle cx="12" cy="20.5" r="1.1" fill="black" stroke="none"/><circle cx="16" cy="19.5" r="1.1" fill="black" stroke="none"/>"#,
    ),
    (
        "cloud-bolt",
        r#"<path d="M6.5 15.5h3M15.5 15.5h2a3.5 3.5 0 0 0 .7-6.9A5 5 0 0 0 8.4 7.8a3.5 3.5 0 0 0-1.9 7.7zM13 12l-2.5 4.5h3L11.5 21"/>"#,
    ),
    (
        "bell",
        r#"<path d="M6 9.5a6 6 0 0 1 12 0c0 5.5 2.5 7 2.5 7h-17S6 15 6 9.5zM10 20a2 2 0 0 0 4 0"/>"#,
    ),
    (
        "bell-off",
        r#"<path d="M8.6 4.4A6 6 0 0 1 18 9.5c0 2.6.6 4.3 1.2 5.3M17 16.5H3.5S6 15 6 9.5c0-.5.1-1 .2-1.5M10 20a2 2 0 0 0 4 0M3 3l18 18"/>"#,
    ),
    (
        "volume",
        r#"<path d="M4 9.5h3.5L12 5.5v13l-4.5-4H4z"/><path d="M15.5 9a4 4 0 0 1 0 6M18.5 6a8 8 0 0 1 0 12"/>"#,
    ),
    // Less of the sound, by volume; and none.
    (
        "volume-1",
        r#"<path d="M4 9.5h3.5L12 5.5v13l-4.5-4H4z"/><path d="M15.5 9a4 4 0 0 1 0 6"/>"#,
    ),
    ("volume-0", r#"<path d="M4 9.5h3.5L12 5.5v13l-4.5-4H4z"/>"#),
    (
        "volume-x",
        r#"<path d="M4 9.5h3.5L12 5.5v13l-4.5-4H4z"/><path d="M16 9.5l5 5M21 9.5l-5 5"/>"#,
    ),
    (
        "search",
        r#"<circle cx="11" cy="11" r="6.5"/><path d="M16 16l4.5 4.5"/>"#,
    ),
    ("power", r#"<path d="M12 3v8M6.6 6.6a8 8 0 1 0 10.8 0"/>"#),
    (
        "battery",
        r#"<rect x="2.5" y="7" width="16.5" height="10" rx="2.5"/><path d="M21.5 10.5v3"/>"#,
    ),
    ("bolt", r#"<path d="M13 4L6.5 13h5l-0.8 7L17.5 11h-5z"/>"#),
    // The power profiles: a leaf for what gives up the most, the scales for
    // the middle, a gauge for what goes fastest.
    (
        "leaf",
        r#"<path d="M11 20.5A7.5 7.5 0 0 1 9.8 5.9C15.5 5 17.5 4.2 19.5 2c1 2 1.5 4.5 1.5 8 0 6.5-4.5 10.5-10 10.5z"/><path d="M2.5 21.5c0-3 1.8-5.4 5-6.2 2.5-.7 5-2.3 6-3.8"/>"#,
    ),
    (
        "scales",
        r#"<path d="M12 3v18M7.5 21h9M3 7h2.5c2 0 4.5-1 6.5-2 2 1 4.5 2 6.5 2H21"/><path d="M16.5 16.5l2.5-7 2.5 7a4.5 4.5 0 0 1-5 0zM2.5 16.5l2.5-7 2.5 7a4.5 4.5 0 0 1-5 0z"/>"#,
    ),
    (
        "gauge",
        r#"<path d="M3.5 18.5a9.5 9.5 0 1 1 17 0"/><path d="M12 13l4-4"/>"#,
    ),
    (
        "music",
        r#"<path d="M9 18V5.5l11-2V16"/><circle cx="6.5" cy="18" r="2.5"/><circle cx="17.5" cy="16" r="2.5"/>"#,
    ),
    ("pause", r#"<path d="M8.5 5.5v13M15.5 5.5v13"/>"#),
    ("play", r#"<path d="M7.5 5v14l11-7z"/>"#),
    ("skip-back", r#"<path d="M6 6v12M18 6l-9 6 9 6z"/>"#),
    ("skip-forward", r#"<path d="M18 6v12M6 6l9 6-9 6z"/>"#),
    (
        "shuffle",
        r#"<path d="M3 7h4l10 10h4M17 14l4 3-4 3M3 17h4l3-3M14 10l3-3h4M17 4l4 3-4 3"/>"#,
    ),
    (
        "repeat",
        r#"<path d="M17 3l3 3-3 3M4 11V9a3 3 0 0 1 3-3h13M7 21l-3-3 3-3M20 13v2a3 3 0 0 1-3 3H4"/>"#,
    ),
    (
        "repeat-one",
        r#"<path d="M17 3l3 3-3 3M4 11V9a3 3 0 0 1 3-3h13M7 21l-3-3 3-3M20 13v2a3 3 0 0 1-3 3H4M11 10.5l1.5-1v5"/>"#,
    ),
    (
        "mic",
        r#"<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5.5 11a6.5 6.5 0 0 0 13 0M12 17.5V21"/>"#,
    ),
    (
        "mic-off",
        r#"<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5.5 11a6.5 6.5 0 0 0 13 0M12 17.5V21M3.5 3.5l17 17"/>"#,
    ),
    (
        "camera",
        r#"<rect x="3" y="7" width="12.5" height="10" rx="2"/><path d="M15.5 10.5l5-3v9l-5-3z"/>"#,
    ),
    (
        "image",
        r#"<rect x="3.5" y="4.5" width="17" height="15" rx="2"/><circle cx="9" cy="9.5" r="1.5"/><path d="M20.5 15.5l-4.5-4.5-6.5 6.5"/>"#,
    ),
    (
        "screen",
        r#"<rect x="3" y="4.5" width="18" height="12" rx="2"/><path d="M8.5 20h7M12 16.5V20"/>"#,
    ),
    // Back as it was: a turn to the left, its arrow at its start.
    (
        "reset",
        r#"<path d="M5.2 8A8 8 0 1 1 4 12"/><path d="M4.5 3.5V8.2h4.7"/>"#,
    ),
    ("trash", r#"<path d="M4 7h16M9.5 7V4.5h5V7M6.5 7l1 13h9l1-13"/>"#),
    // Settings: two sliders.
    (
        "tune",
        r#"<path d="M4 7.5h9M19 7.5h1M4 16.5h1M11 16.5h9"/><circle cx="16" cy="7.5" r="2.5"/><circle cx="8" cy="16.5" r="2.5"/>"#,
    ),
    (
        "info",
        r#"<circle cx="12" cy="12" r="9"/><path d="M12 11v5.5"/><circle cx="12" cy="7.8" r="1.2" fill="black" stroke="none"/>"#,
    ),
    (
        "alert",
        r#"<circle cx="12" cy="12" r="9"/><path d="M12 7v6"/><circle cx="12" cy="16.4" r="1.2" fill="black" stroke="none"/>"#,
    ),
    (
        "palette",
        r#"<path d="M12 3a9 9 0 0 0 0 18c1.5 0 2.2-1 1.7-2.3-.6-1.5.3-2.7 1.8-2.7H18a3 3 0 0 0 3-3c0-5.5-4-10-9-10z"/><circle cx="7.5" cy="11" r="1.2" fill="black" stroke="none"/><circle cx="10.5" cy="7" r="1.2" fill="black" stroke="none"/><circle cx="15.5" cy="8" r="1.2" fill="black" stroke="none"/>"#,
    ),
    // The bar: a screen with a strip at its top.
    (
        "bar",
        r#"<rect x="3" y="4" width="18" height="16" rx="2.5"/><path d="M3 9h18"/>"#,
    ),
    // Applications: four squares, as a launcher has them.
    (
        "apps",
        r#"<rect x="4" y="4" width="6.5" height="6.5" rx="1.5"/><rect x="13.5" y="4" width="6.5" height="6.5" rx="1.5"/><rect x="4" y="13.5" width="6.5" height="6.5" rx="1.5"/><rect x="13.5" y="13.5" width="6.5" height="6.5" rx="1.5"/>"#,
    ),
    // A sum: a calculator's face, its screen and keys.
    (
        "calc",
        r#"<rect x="5" y="3" width="14" height="18" rx="2.5"/><path d="M8.5 7.5h7M8.5 12h.01M12 12h.01M15.5 12h.01M8.5 16h.01M12 16h.01M15.5 16h.01"/>"#,
    ),
    // A face, smiling: emoji.
    (
        "emoji",
        r#"<circle cx="12" cy="12" r="9"/><path d="M8.5 14.5c1 1.3 2.2 2 3.5 2s2.5-.7 3.5-2M9 9.5h.01M15 9.5h.01"/>"#,
    ),
    // A page, its corner folded: a file.
    ("file", r#"<path d="M6 3h8l4 4v14H6z"/><path d="M14 3v4h4"/>"#),
    // A folder.
    (
        "folder",
        r#"<path d="M3 6.5A1.5 1.5 0 0 1 4.5 5H9l2 2.5h8.5A1.5 1.5 0 0 1 21 9v9.5a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 18.5z"/>"#,
    ),
    // An arrow leaving a box: open an external link.
    (
        "external-link",
        r#"<path d="M14 4h6v6M10 14L20 4M19 13v5.5A1.5 1.5 0 0 1 17.5 20h-12A1.5 1.5 0 0 1 4 18.5v-12A1.5 1.5 0 0 1 5.5 5H11"/>"#,
    ),
    // A padlock, shut: a network that wants a password.
    (
        "padlock",
        r#"<rect x="5.5" y="10.5" width="13" height="9.5" rx="2"/><path d="M8.5 10.5V8a3.5 3.5 0 0 1 7 0v2.5"/>"#,
    ),
    // An eye, open: the session kept awake, or a password revealed.
    (
        "eye",
        r#"<path d="M2.5 12S6 5.5 12 5.5 21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12z"/><circle cx="12" cy="12" r="3"/>"#,
    ),
    // An eye crossed out: a password hidden.
    (
        "eye-off",
        r#"<path d="M2.5 12S6 5.5 12 5.5 21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12zM4 4l16 16"/><circle cx="12" cy="12" r="3"/>"#,
    ),
    // A padlock: the screen locked.
    (
        "lock",
        r#"<rect x="5" y="10.5" width="14" height="10" rx="2.5"/><path d="M8 10.5V8a4 4 0 0 1 8 0v2.5"/>"#,
    ),
    // A door left by an arrow: logging out.
    (
        "logout",
        r#"<path d="M10 4H6.5A1.5 1.5 0 0 0 5 5.5v13A1.5 1.5 0 0 0 6.5 20H10M15 8l4 4-4 4M19 12H9.5"/>"#,
    ),
    // A crescent moon: suspended.
    (
        "sleep",
        r#"<path d="M20 14.5A8.5 8.5 0 1 1 9.5 4a7 7 0 0 0 10.5 10.5z"/>"#,
    ),
    // A snowflake: hibernating.
    (
        "hibernate",
        r#"<path d="M12 3v18M4.2 7.5l15.6 9M19.8 7.5l-15.6 9M9.5 4.5L12 7l2.5-2.5M9.5 19.5L12 17l2.5 2.5"/>"#,
    ),
    // An arrow round and back: restarting.
    ("restart", r#"<path d="M19.5 12a7.5 7.5 0 1 1-2.2-5.3M19.5 4v4.5H15"/>"#),
    // A gamepad: game mode.
    (
        "gamepad",
        r#"<path d="M6.5 8.5h11a3.5 3.5 0 0 1 3.4 4.3l-.9 3.6a2.3 2.3 0 0 1-4 .9l-1.5-1.8h-5L8 17.3a2.3 2.3 0 0 1-4-.9l-.9-3.6A3.5 3.5 0 0 1 6.5 8.5zM8 11v3M6.5 12.5h3"/><circle cx="15.5" cy="11.5" r="0.9" fill="black" stroke="none"/><circle cx="17.5" cy="13.5" r="0.9" fill="black" stroke="none"/>"#,
    ),
    // A chip: system monitor.
    (
        "cpu",
        r#"<rect x="6.5" y="6.5" width="11" height="11" rx="2"/><rect x="10" y="10" width="4" height="4" rx="0.5"/><path d="M9.5 3.5v3M14.5 3.5v3M9.5 17.5v3M14.5 17.5v3M3.5 9.5h3M3.5 14.5h3M17.5 9.5h3M17.5 14.5h3"/>"#,
    ),
    // Capture: an area's corners, a window, a recording's dot in its ring.
    (
        "area",
        r#"<path d="M4 9V6a2 2 0 0 1 2-2h3M15 4h3a2 2 0 0 1 2 2v3M20 15v3a2 2 0 0 1-2 2h-3M9 20H6a2 2 0 0 1-2-2v-3"/>"#,
    ),
    (
        "window",
        r#"<rect x="3" y="5" width="18" height="14" rx="2"/><path d="M3 9.5h18"/>"#,
    ),
    (
        "record",
        r#"<circle cx="12" cy="12" r="8.5"/><circle cx="12" cy="12" r="3.5"/>"#,
    ),
    // A board with a clip at its top: the clipboard.
    (
        "clipboard",
        r#"<path d="M9 4.5H6.5A1.5 1.5 0 0 0 5 6v13.5A1.5 1.5 0 0 0 6.5 21h11a1.5 1.5 0 0 0 1.5-1.5V6a1.5 1.5 0 0 0-1.5-1.5H15"/><rect x="9" y="3" width="6" height="3.5" rx="1"/>"#,
    ),
    // A keyboard: keybindings cheatsheet.
    (
        "keyboard",
        r#"<rect x="2.5" y="5.5" width="19" height="13" rx="2"/><path d="M6.5 9.5h.01M10 9.5h.01M14 9.5h.01M17.5 9.5h.01M6.5 13h.01M17.5 13h.01M8.5 15h7"/>"#,
    ),
    // An arrow to the right: submit.
    ("arrow-right", r#"<path d="M5 12h14M13 6l6 6-6 6"/>"#),
];

/// The names of every icon there is.
pub fn names() -> impl Iterator<Item = &'static str> {
    SET.iter().map(|(name, _)| *name)
}

#[derive(Clone, Copy)]
struct Drawn {
    uv: Uv,
    size: i32,
    generation: u64,
}

#[derive(Default)]
pub struct Icons {
    drawn: HashMap<(&'static str, i32), Option<Drawn>>,
    /// Pictures put in the atlas, by their id and the size drawn at.
    pictures: HashMap<(u64, u32, u32), Drawn>,
}

impl Icons {
    /// Paints `picture` filling `rect`, buffer pixels: put in the atlas the
    /// first time at its own size, drawn scaled.
    pub fn paint_picture(&mut self, painter: &mut Painter, picture: &crate::picture::Picture, rect: Rect) {
        if rect.w <= 0.0 || rect.h <= 0.0 {
            return;
        }
        // Made the size it is drawn, whole pixels: none left to the sampler.
        let size = (rect.w.round().max(1.0) as u32, rect.h.round().max(1.0) as u32);
        let key = (picture.id, size.0, size.1);
        let known = self
            .pictures
            .get(&key)
            .copied()
            .filter(|drawn| drawn.generation == painter.atlas.generation);
        let drawn = match known {
            Some(drawn) => drawn,
            None => {
                let before = painter.atlas.generation;
                let sized = if (picture.width, picture.height) == size {
                    None
                } else {
                    picture.resized(size.0, size.1)
                };
                let made = sized.as_ref().unwrap_or(picture);
                let width = made.width as i32;
                let added = painter.atlas.add(width, made.height as i32, made.pixels.to_vec());
                let Some(uv) = added else {
                    // The atlas started over: everything in it is gone.
                    self.pictures.clear();
                    self.drawn.clear();
                    return;
                };
                let drawn = Drawn {
                    uv,
                    size: width,
                    generation: before,
                };
                self.pictures.insert(key, drawn);
                drawn
            }
        };
        painter.glyph(rect, drawn.uv, Color::WHITE, true);
    }

    /// Paints `name` filling `rect`, buffer pixels, in `color`, `scale` of
    /// its size about its middle: drawn once at its full size, the picture
    /// scaled. An unknown name paints nothing.
    pub fn paint(&mut self, painter: &mut Painter, name: &str, rect: Rect, color: Color, scale: f32) {
        let size = rect.w.min(rect.h).round() as i32;
        if size <= 0 {
            return;
        }
        let Some((key, body)) = SET.iter().find(|(known, _)| *known == name).map(|(k, b)| (*k, *b)) else {
            return;
        };
        let known = self.drawn.get(&(key, size)).copied();
        let drawn = match known {
            Some(Some(drawn)) if drawn.generation == painter.atlas.generation => Some(drawn),
            Some(None) => None,
            _ => {
                let before = painter.atlas.generation;
                let made = draw(body, size).and_then(|mask| {
                    let uv = painter.atlas.add(size, size, mask)?;
                    Some(Drawn {
                        uv,
                        size,
                        generation: before,
                    })
                });
                if painter.atlas.generation != before {
                    // The atlas started over: tried again on the next frame.
                    self.drawn.clear();
                    return;
                }
                self.drawn.insert((key, size), made);
                made
            }
        };
        if let Some(drawn) = drawn {
            let full = drawn.size as f32;
            let x = (rect.x + (rect.w - full) / 2.0).round();
            let y = (rect.y + (rect.h - full) / 2.0).round();
            let side = full * scale.max(0.0);
            let at = if scale == 1.0 {
                Rect::new(x, y, full, full)
            } else {
                Rect::new(x + (full - side) / 2.0, y + (full - side) / 2.0, side, side)
            };
            painter.glyph(at, drawn.uv, color, false);
        }
    }
}

/// The stroke of an icon drawn `size` pixels square: the grid's two of
/// twenty-four, and never thinner than two buffer pixels, so that a small
/// icon is drawn as even lines and not as a wobble of a pixel and a half.
fn stroke(size: i32) -> f32 {
    if size < 24 { 48.0 / size as f32 } else { 2.0 }
}

/// The icon `body` drawn `size` pixels square: white with its coverage in
/// alpha, as the atlas keeps masks.
fn draw(body: &str, size: i32) -> Option<Vec<u8>> {
    let width = stroke(size);
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="{width}" stroke-linecap="round" stroke-linejoin="round">{body}</svg>"#
    );
    let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size as u32, size as u32)?;
    let scale = size as f32 / 24.0;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    Some(
        pixmap
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [255, 255, 255, p[3]])
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_icon_is_drawn_with_two_whole_pixels_of_stroke() {
        for size in [14, 16, 18, 20, 22] {
            let pixels = stroke(size) * size as f32 / 24.0;
            assert!((pixels - 2.0).abs() < 1e-4, "{size}: {pixels} pixels");
        }
        // From the grid's own size, the stroke is the grid's: two of 24.
        for size in [24, 28, 36, 48] {
            assert_eq!(stroke(size), 2.0, "{size}");
        }
    }

    #[test]
    fn every_icon_draws_and_covers_some_of_its_square() {
        for (name, body) in SET {
            let mask = draw(body, 24).unwrap_or_else(|| panic!("{name} did not draw"));
            let covered = mask.as_chunks::<4>().0.iter().filter(|p| p[3] > 128).count();
            // A level, as "wifi-1", is a part drawn over its whole: little
            // of it is enough.
            let least = if name.ends_with(|c: char| c.is_ascii_digit()) {
                2
            } else {
                20
            };
            assert!(covered > least && covered < 24 * 24 / 2, "{name}: {covered}");
        }
    }
}
