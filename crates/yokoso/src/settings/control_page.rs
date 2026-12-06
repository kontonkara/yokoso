//! The control center's page: which tiles its panel has, in what order, how
//! wide it is, and the night light that a tile turns on.

use yokoso_ui::el::{Align, ButtonStyle, CardStyle, Edges, El, Ink, Size, Type};

use super::{Key, Msg, Settings, word};

pub const TILES: Key = &["control", "tiles"];
pub const WIDTH: Key = &["control", "width"];
pub const SIZE: Key = &["control", "size"];
pub const CUSTOM: Key = &["control", "custom"];
pub const GAME_FULLSCREEN: Key = &["game", "fullscreen"];
pub const GAME_BLUR: Key = &["game", "disable_blur"];
pub const GAME_ANIMATIONS: Key = &["game", "disable_animations"];
pub const GAME_QUIET: Key = &["game", "quiet"];
pub const GAME_AWAKE: Key = &["game", "awake"];
pub const TEMPERATURE: Key = &["night", "temperature"];
pub const MODE: Key = &["night", "mode"];
pub const FROM: Key = &["night", "from"];
pub const UNTIL: Key = &["night", "until"];
pub const LATITUDE: Key = &["night", "latitude"];
pub const LONGITUDE: Key = &["night", "longitude"];
pub const FADE: Key = &["night", "fade"];

/// The tiles there are, by their config's word, their name and icon.
pub const KINDS: [(&str, &str, &str); 8] = [
    ("wifi", "Wi-Fi", "wifi"),
    ("bluetooth", "Bluetooth", "bluetooth"),
    ("airplane", "Airplane", "airplane"),
    ("night", "Night light", "moon"),
    ("power", "Power", "bolt"),
    ("awake", "Keep awake", "eye"),
    ("game", "Game mode", "gamepad"),
    ("displays", "Displays", "screen"),
];

/// `item` moved from where it is in `tiles` to `place` among the others.
pub fn over(tiles: &mut Vec<String>, item: usize, place: usize) {
    let Some((id, _, _)) = KINDS.get(item) else {
        return;
    };
    tiles.retain(|shown| shown != id);
    tiles.insert(place.min(tiles.len()), (*id).to_owned());
}

/// The minutes into the day a time of day is at, as "22:00".
fn minutes(time: &str) -> Option<u32> {
    use chrono::Timelike;
    chrono::NaiveTime::parse_from_str(time, "%H:%M")
        .ok()
        .map(|at| at.hour() * 60 + at.minute())
}

impl Settings {
    pub(super) fn control_page(&self) -> Vec<El<Msg>> {
        let control = &self.store.config.control;
        let game = &self.store.config.game;
        let night = &self.store.config.night;
        let toggle = |key: Key, on: bool| El::toggle(on, false, Some(Msg::Set(key, toml::Value::Boolean(!on))));
        // When it is a schedule, its stretch of the day on a bar of its hours;
        // when solar, offline NOAA sunrise/sunset coordinates and today's preview.
        let mut when = vec![self.setting(
            MODE,
            "When",
            "On all the time, within a clock schedule, or from local sunset to sunrise.",
            self.choice(
                MODE,
                &[
                    ("manual", "Manual"),
                    ("schedule", "Schedule"),
                    ("solar", "Solar (sunrise/sunset)"),
                ],
                &word(&night.mode),
            ),
        )];
        if night.mode == crate::config::NightMode::Solar {
            when.push(self.setting(
                LATITUDE,
                "Latitude",
                "Degrees north (negative for south, -90 to 90).",
                self.typed_field(LATITUDE, None, "51.5074", Size::Fixed(120.0)),
            ));
            when.push(self.setting(
                LONGITUDE,
                "Longitude",
                "Degrees east (negative for west, -180 to 180).",
                self.typed_field(LONGITUDE, None, "-0.1278", Size::Fixed(120.0)),
            ));
            let preview = match crate::night::solar_today(night.latitude, night.longitude) {
                crate::night::SolarDay::Normal { sunrise, sunset } => format!(
                    "Today: sunset {} \u{b7} sunrise {} (offline solar calculation)",
                    crate::night::format_minutes(sunset),
                    crate::night::format_minutes(sunrise),
                ),
                crate::night::SolarDay::PolarDay => "Today: polar day (sun does not set)".into(),
                crate::night::SolarDay::PolarNight => "Today: polar night (sun does not rise)".into(),
            };
            when.push(
                El::text(preview, Type::Small)
                    .ink(Ink::OnSurfaceVariant)
                    .width(Size::Fill(1.0)),
            );
        } else if let Some((from, until)) = minutes(&night.from).zip(minutes(&night.until)) {
            when.push(
                El::day(from, until, Some(Msg::NightDay))
                    .width(Size::Fill(1.0))
                    .key("night-day"),
            );
        }
        vec![
            self.group(
                "Tiles",
                vec![
                    self.setting_below(
                        TILES,
                        "Tiles",
                        "The panel's, in their order: drag one, or move it with the arrows; the cross takes it away.",
                        self.tiles(),
                    ),
                    self.setting(
                        WIDTH,
                        "Panel width",
                        "Logical pixels.",
                        El::slider(
                            control.width,
                            280.0,
                            720.0,
                            10.0,
                            Some(|width: f32| Msg::Set(WIDTH, toml::Value::Float(width.round() as f64))),
                        )
                        .show_value()
                        .width(Size::Fixed(220.0)),
                    ),
                    self.setting(
                        SIZE,
                        "Tile layout",
                        "Two wide tiles per row with status text, or three compact tiles per row.",
                        self.choice(
                            SIZE,
                            &[("large", "Large (2/row)"), ("small", "Small (3/row)")],
                            &word(&control.size),
                        ),
                    ),
                ],
            ),
            self.group(
                "Night light",
                vec![
                    self.setting(
                        TEMPERATURE,
                        "Warmth",
                        "Kelvin: lower is warmer.",
                        El::slider(
                            night.temperature as f32,
                            2500.0,
                            6000.0,
                            100.0,
                            Some(|kelvin: f32| Msg::Set(TEMPERATURE, toml::Value::Integer(kelvin.round() as i64))),
                        )
                        .show_value()
                        .width(Size::Fixed(220.0)),
                    ),
                    El::button("Show for a moment", ButtonStyle::Tonal, Some(Msg::TryNight)).key("try-night"),
                    self.setting(
                        FADE,
                        "Coming in takes",
                        "Seconds to warm and to cool; 0 for at once.",
                        El::slider(
                            night.fade,
                            0.0,
                            10.0,
                            0.5,
                            Some(|seconds: f32| {
                                Msg::Set(FADE, toml::Value::Float((f64::from(seconds) * 2.0).round() / 2.0))
                            }),
                        )
                        .show_value()
                        .width(Size::Fixed(220.0)),
                    ),
                ]
                .into_iter()
                .chain(when)
                .collect(),
            ),
            self.group(
                "Game mode",
                vec![
                    self.setting(
                        GAME_FULLSCREEN,
                        "Auto on fullscreen",
                        "Engage game mode automatically while a fullscreen window is focused.",
                        toggle(GAME_FULLSCREEN, game.fullscreen),
                    ),
                    self.setting(
                        GAME_BLUR,
                        "Disable blur",
                        "Turn off compositor background blur while game mode is active.",
                        toggle(GAME_BLUR, game.disable_blur),
                    ),
                    self.setting(
                        GAME_ANIMATIONS,
                        "Disable animations",
                        "Make shell transitions instant while game mode is active.",
                        toggle(GAME_ANIMATIONS, game.disable_animations),
                    ),
                    self.setting(
                        GAME_QUIET,
                        "Silence notifications",
                        "Suppress non-critical notification toasts while game mode is active.",
                        toggle(GAME_QUIET, game.quiet),
                    ),
                    self.setting(
                        GAME_AWAKE,
                        "Keep awake",
                        "Hold back idle dimming, locking, and screen off while game mode is active.",
                        toggle(GAME_AWAKE, game.awake),
                    ),
                ],
            ),
            self.group(
                "Custom tiles",
                vec![self.setting_below(
                    CUSTOM,
                    "Scripted quick tiles",
                    "Shell-backed toggles added to the control center (exit 0 = active; stdout sets subtitle).",
                    self.custom_tiles(),
                )],
            ),
        ]
    }

    fn custom_tiles(&self) -> El<Msg> {
        let sizes = &self.theme.sizes;
        let custom = &self.store.config.control.custom;
        let mut rows: Vec<El<Msg>> = custom
            .iter()
            .enumerate()
            .map(|(at, tile)| {
                El::card(
                    CardStyle::Outlined,
                    None,
                    sizes.gap / 2.0,
                    vec![
                        El::row(
                            sizes.gap / 2.0,
                            vec![
                                El::field(
                                    tile.id.clone(),
                                    "ID",
                                    Some(move |text: String| Msg::CustomTileField(at, "id", text)),
                                )
                                .width(Size::Fixed(110.0))
                                .key(("ctile-id", at)),
                                El::field(
                                    tile.title.clone(),
                                    "Title",
                                    Some(move |text: String| Msg::CustomTileField(at, "title", text)),
                                )
                                .width(Size::Fill(1.0))
                                .key(("ctile-title", at)),
                                El::field(
                                    tile.icon.clone(),
                                    "Icon",
                                    Some(move |text: String| Msg::CustomTileField(at, "icon", text)),
                                )
                                .width(Size::Fixed(110.0))
                                .key(("ctile-icon", at)),
                                El::press(
                                    0.0,
                                    vec![El::icon("close").ink(Ink::OnSurfaceVariant)],
                                    Some(Msg::CustomTileRemove(at)),
                                )
                                .padding(Edges::all(6.0))
                                .tooltip("Remove custom tile")
                                .key(("ctile-remove", at)),
                            ],
                        )
                        .align(Align::Center)
                        .width(Size::Fill(1.0)),
                        El::field(
                            tile.state.clone(),
                            "State command (exit 0 = on)",
                            Some(move |text: String| Msg::CustomTileField(at, "state", text)),
                        )
                        .width(Size::Fill(1.0))
                        .key(("ctile-state", at)),
                        El::field(
                            tile.on_click.clone(),
                            "Toggle command (on press)",
                            Some(move |text: String| Msg::CustomTileField(at, "on_click", text)),
                        )
                        .width(Size::Fill(1.0))
                        .key(("ctile-click", at)),
                    ],
                )
                .padding(Edges::all(sizes.gap))
                .width(Size::Fill(1.0))
            })
            .collect();
        rows.push(El::button("Add custom tile", ButtonStyle::Tonal, Some(Msg::CustomTileAdd)).key("ctile-add"));
        El::column(sizes.gap / 2.0, rows)
            .align(Align::Start)
            .width(Size::Fill(1.0))
    }

    /// The tiles the panel has, in their order: one dragged elsewhere, the
    /// others making room; each off by its cross; and what is not there, to
    /// add.
    fn tiles(&self) -> El<Msg> {
        let sizes = &self.theme.sizes;
        let mut ids: Vec<String> = self
            .store
            .config
            .control
            .tiles
            .iter()
            .filter(|id| KINDS.iter().any(|(known, _, _)| *known == id.as_str()))
            .cloned()
            .collect();
        if let Some((item, place)) = self.tiles_over {
            over(&mut ids, item, place);
        }
        let unused: Vec<usize> = KINDS
            .iter()
            .enumerate()
            .filter(|(_, (id, _, _))| !ids.iter().any(|shown| shown == id))
            .map(|(at, _)| at)
            .collect();
        let mut chips: Vec<El<Msg>> = ids.iter().enumerate().map(|(at, id)| self.tile_chip(at, id)).collect();
        if chips.is_empty() {
            chips.push(El::text("Drop a tile here", Type::Small).ink(Ink::OnSurfaceVariant));
        }
        let mut column = vec![
            El::column(4.0, chips)
                .width(Size::Fill(1.0))
                .padding(Edges::xy(0.0, 4.0)),
        ];
        if !unused.is_empty() {
            let offered = unused.clone();
            column.push(
                El::menu(
                    unused.iter().map(|at| KINDS[*at].1.to_owned()).collect(),
                    None,
                    "Add",
                    Some(move |at: usize| Msg::TileAdd(offered[at])),
                )
                .width(Size::Fixed(180.0))
                .key("tile-add"),
            );
        }
        El::card(CardStyle::Outlined, None, sizes.gap / 2.0, column)
            .padding(Edges::all(sizes.gap / 2.0))
            .width(Size::Fill(1.0))
            .drop_zone("tiles", move |item, place| Msg::TileDrop(item as usize, place))
            .on_drag_over(move |item, place| Msg::TileOver(item as usize, place))
            .key("tiles-zone")
    }

    /// A tile in its place: taken by the pointer elsewhere, moved by the
    /// arrows, out of the panel by its cross.
    fn tile_chip(&self, at: usize, id: &str) -> El<Msg> {
        let (item, (_, name, icon)) = KINDS
            .iter()
            .enumerate()
            .find(|(_, (known, _, _))| *known == id)
            .unwrap_or((0, &KINDS[0]));
        let name = (*name).to_owned();
        El::press(
            6.0,
            vec![
                El::icon("grip").ink(Ink::OnSurfaceVariant),
                El::icon(icon).ink(Ink::OnSurfaceVariant),
                El::text(name.clone(), Type::Body).ellipsis().width(Size::Fill(1.0)),
                El::press(
                    0.0,
                    vec![El::icon("close").ink(Ink::OnSurfaceVariant)],
                    Some(Msg::TileRemove(at)),
                )
                .padding(Edges::all(4.0))
                .tooltip("Out of the panel")
                .key(("tile-remove", name.clone())),
            ],
            None,
        )
        .selected(true)
        .draggable("tiles", item as u64)
        .on_arrows(move |_, dy| Msg::TileShift(at, dy))
        .padding(Edges {
            top: 4.0,
            right: 4.0,
            bottom: 4.0,
            left: 8.0,
        })
        .width(Size::Fill(1.0))
        .glide()
        .roams()
        .key(("tile", name))
    }

    /// What the control page's test presses of its tiles, by name.
    pub(super) fn control_rects(&self, rects: &mut serde_json::Map<String, serde_json::Value>) {
        let at_rect = |r: Option<yokoso_ui::Rect>| r.map(|r| [r.x, r.y, r.w, r.h]);
        let mut put = |name: String, rect| {
            rects.insert(name, serde_json::json!(at_rect(rect)));
        };
        for (id, name, _) in KINDS {
            put(format!("tile.{id}"), self.tree.rect_of(("tile", name.to_owned())));
            put(
                format!("tile-remove.{id}"),
                self.tree.rect_of(("tile-remove", name.to_owned())),
            );
        }
        for name in ["tile-add", "tiles-zone", "try-night"] {
            put(name.into(), self.tree.rect_of(name));
        }
        put("night-day".into(), self.tree.rect_of("night-day"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tile_dropped_goes_there_and_the_others_make_room() {
        let mut tiles: Vec<String> = ["wifi", "night", "power"].map(String::from).to_vec();
        // Wi-Fi between the night light and power: the place among the
        // others, itself left out.
        over(&mut tiles, 0, 1);
        assert_eq!(tiles, ["night", "wifi", "power"].map(String::from));
        // Power to the start; past the end, to the end.
        over(&mut tiles, 4, 0);
        assert_eq!(tiles, ["power", "night", "wifi"].map(String::from));
        over(&mut tiles, 0, 9);
        assert_eq!(tiles, ["power", "night", "wifi"].map(String::from));
        // A tile not among them: nothing.
        over(&mut tiles, 19, 0);
        assert_eq!(tiles, ["power", "night", "wifi"].map(String::from));
    }
}
