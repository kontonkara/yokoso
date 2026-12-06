//! The wallpaper's page: the picture behind everything, how it fits, the
//! color around it, and the blurred copy behind niri's overview.

use yokoso_ui::el::{Align, ButtonStyle, CardStyle, Edges, El, Ink, Size, Type};

use super::{Key, Msg, Settings};

pub const PATH: Key = &["wallpaper", "path"];
pub const FIT: Key = &["wallpaper", "fit"];
pub const COLOR: Key = &["wallpaper", "color"];
pub const BACKDROP: Key = &["wallpaper", "backdrop"];
pub const FADE: Key = &["wallpaper", "fade"];
pub const FOLDER: Key = &["wallpaper", "folder"];
pub const EVERY: Key = &["wallpaper", "every"];
pub const RANDOM: Key = &["wallpaper", "random"];
pub const OUTPUTS: Key = &["wallpaper", "outputs"];

/// A file as it was last read: which, how it was then, and whether it read
/// as a picture.
struct Seen {
    path: String,
    modified: Option<std::time::SystemTime>,
    len: u64,
    picture: bool,
}

/// Whether the file at `path` reads as a picture, as the shell would read
/// it. Read once for a file as it is: a field is laid out often, and a
/// large picture takes a while.
pub(super) fn reads(path: &str) -> bool {
    use std::cell::RefCell;
    thread_local! {
        static LAST: RefCell<Option<Seen>> = const { RefCell::new(None) };
    }
    let Some(full) = crate::wallpaper::expand(path) else {
        return false;
    };
    let Ok(meta) = std::fs::metadata(&full) else {
        return false;
    };
    let (modified, len) = (meta.modified().ok(), meta.len());
    let known = LAST.with(|last| {
        last.borrow().as_ref().and_then(|seen| {
            (seen.path == path && seen.modified == modified && seen.len == len).then_some(seen.picture)
        })
    });
    if let Some(picture) = known {
        return picture;
    }
    let picture = crate::wallpaper::fit::Source::read(&full).is_ok();
    if modified.is_some() {
        LAST.with(|last| {
            *last.borrow_mut() = Some(Seen {
                path: path.to_owned(),
                modified,
                len,
                picture,
            })
        });
    }
    picture
}

/// The fits it offers, by the config's word and a name.
pub const FITS: [(&str, &str); 5] = [
    ("cover", "Fill the screen"),
    ("contain", "All of it"),
    ("stretch", "Stretched"),
    ("center", "In the middle"),
    ("tile", "Tiled"),
];

/// Fit choices for per-output overrides (first option inherits the global fit).
pub const OUTPUT_FITS: [(&str, &str); 6] = [
    ("", "Inherit global"),
    ("cover", "Fill the screen"),
    ("contain", "All of it"),
    ("stretch", "Stretched"),
    ("center", "In the middle"),
    ("tile", "Tiled"),
];

impl Settings {
    pub(super) fn wallpaper_page(&self) -> Vec<El<Msg>> {
        let sizes = &self.theme.sizes;
        let wallpaper = &self.store.config.wallpaper;
        let toggle = |key: Key, on: bool| El::toggle(on, false, Some(Msg::Set(key, toml::Value::Boolean(!on))));
        let fade = El::slider(
            wallpaper.fade,
            0.0,
            2.0,
            0.1,
            Some(|seconds: f32| Msg::Set(FADE, toml::Value::Float((f64::from(seconds) * 10.0).round() / 10.0))),
        )
        .show_value()
        .width(Size::Fixed(220.0));
        let every = El::slider(
            wallpaper.every as f32 / 60.0,
            0.0,
            120.0,
            5.0,
            Some(|minutes: f32| Msg::Set(EVERY, toml::Value::Integer((minutes.round() as i64) * 60))),
        )
        .show_value()
        .width(Size::Fixed(220.0));
        let mut out_rows: Vec<El<Msg>> = wallpaper
            .outputs
            .iter()
            .map(|(screen, cfg)| {
                let draft = self
                    .wall_output_paths
                    .get(screen)
                    .cloned()
                    .unwrap_or_else(|| cfg.path.clone().unwrap_or_default());
                let valid = draft.trim().is_empty()
                    || ((draft.trim().starts_with('/') || draft.trim().starts_with("~/")) && reads(draft.trim()));
                let fit_word = cfg.fit.map(|f| f.word()).unwrap_or("");
                let fit_idx = OUTPUT_FITS.iter().position(|(w, _)| *w == fit_word);
                let screen_path = screen.clone();
                let screen_fit = screen.clone();
                let screen_rm = screen.clone();
                El::card(
                    CardStyle::Outlined,
                    None,
                    sizes.gap / 2.0,
                    vec![
                        El::row(
                            sizes.gap / 2.0,
                            vec![
                                El::text(screen.clone(), Type::Body)
                                    .weight(500.0)
                                    .width(Size::Fill(1.0)),
                                El::menu(
                                    OUTPUT_FITS.iter().map(|(_, label)| (*label).to_owned()).collect(),
                                    fit_idx,
                                    "",
                                    Some(move |idx: usize| Msg::WallOutputFit(screen_fit.clone(), idx)),
                                )
                                .width(Size::Fixed(160.0)),
                                El::press(
                                    0.0,
                                    vec![El::icon("close").ink(Ink::OnSurfaceVariant)],
                                    Some(Msg::WallOutputRemove(screen_rm)),
                                )
                                .padding(Edges::all(6.0))
                                .tooltip("Remove screen override")
                                .key(("wall-out-remove", screen.clone())),
                            ],
                        )
                        .align(Align::Center)
                        .width(Size::Fill(1.0)),
                        El::field(
                            draft,
                            "~/pictures/monitor.jpg (empty inherits global)",
                            Some(move |text: String| Msg::WallOutputPath(screen_path.clone(), text)),
                        )
                        .invalid(!valid)
                        .width(Size::Fill(1.0))
                        .key(("wall-out-path", screen.clone())),
                    ],
                )
                .padding(Edges::all(sizes.gap))
                .width(Size::Fill(1.0))
            })
            .collect();
        let connected: Vec<String> = self
            .outputs
            .borrow()
            .iter()
            .map(|o| o.name.clone())
            .filter(|name| !name.is_empty() && !wallpaper.outputs.contains_key(name))
            .collect();
        let mut add_controls: Vec<El<Msg>> = vec![
            El::field(
                self.wall_output_new.clone(),
                "Connector or monitor name (e.g. DP-1)",
                Some(Msg::WallOutputNew),
            )
            .on_submit(Msg::WallOutputAdd(None))
            .width(Size::Fill(1.0))
            .key("wall-out-new"),
            El::button("Add", ButtonStyle::Tonal, Some(Msg::WallOutputAdd(None))).key("wall-out-add"),
        ];
        if !connected.is_empty() {
            let quick: Vec<El<Msg>> = connected
                .into_iter()
                .map(|name| {
                    let label = format!("+ {name}");
                    El::button(label, ButtonStyle::Text, Some(Msg::WallOutputAdd(Some(name.clone()))))
                        .key(("wall-out-quick", name))
                })
                .collect();
            out_rows.push(El::row(sizes.gap / 2.0, quick).align(Align::Center));
        }
        out_rows.push(El::row(sizes.gap / 2.0, std::mem::take(&mut add_controls)).width(Size::Fill(1.0)));
        vec![
            self.group(
                "Picture",
                vec![
                    self.setting_below(
                        PATH,
                        "Picture",
                        "A PNG, JPEG, WebP or SVG file; empty for the color alone.",
                        self.typed_field(PATH, None, "~/pictures/wallpaper.jpg", Size::Fill(1.0)),
                    ),
                    self.setting(
                        FIT,
                        "Fits",
                        "How the picture fills the screen.",
                        self.choice(FIT, &FITS, wallpaper.fit.word()),
                    ),
                    self.setting_below(
                        COLOR,
                        "Around it",
                        "Where the picture does not reach; empty for the theme's background.",
                        self.typed_field(COLOR, None, "#1d1b20", Size::Fill(1.0)),
                    ),
                    self.setting(
                        BACKDROP,
                        "Behind the overview",
                        "A blurred copy under niri's overview, for the rule yokoso writes for niri's config to include.",
                        toggle(BACKDROP, wallpaper.backdrop),
                    ),
                    self.setting(
                        FADE,
                        "Cross-fade",
                        "Transition duration in seconds when changing wallpapers; 0 for instant.",
                        fade,
                    ),
                ],
            ),
            self.group(
                "Slideshow",
                vec![
                    self.setting_below(
                        FOLDER,
                        "Folder",
                        "Directory of wallpapers for /wall and the slideshow.",
                        self.typed_field(FOLDER, None, "~/pictures/wallpapers", Size::Fill(1.0)),
                    ),
                    self.setting(
                        EVERY,
                        "Change every",
                        "Minutes between wallpapers; 0 disables the slideshow.",
                        every,
                    ),
                    self.setting(
                        RANDOM,
                        "Random order",
                        "Pick a random wallpaper instead of alphabetical order.",
                        toggle(RANDOM, wallpaper.random),
                    ),
                ],
            ),
            self.group(
                "Per-monitor overrides",
                vec![self.setting_below(
                    OUTPUTS,
                    "Monitor pictures",
                    "Set a different image or fit mode for specific outputs by connector or description.",
                    El::column(sizes.gap / 2.0, out_rows).width(Size::Fill(1.0)),
                )],
            ),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_fit_offered_is_one_the_config_takes_by_that_word() {
        use serde::Deserialize;
        for (word, _) in FITS {
            assert!(
                crate::wallpaper::Fit::deserialize(toml::Value::String(word.into())).is_ok(),
                "{word}"
            );
        }
        for fit in [
            crate::wallpaper::Fit::Cover,
            crate::wallpaper::Fit::Contain,
            crate::wallpaper::Fit::Stretch,
            crate::wallpaper::Fit::Center,
            crate::wallpaper::Fit::Tile,
        ] {
            assert!(FITS.iter().any(|(word, _)| *word == fit.word()));
        }
    }
}
