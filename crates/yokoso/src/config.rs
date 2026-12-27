//! The config: `config.toml`, as Nix or a hand wrote it, and over it
//! `overrides.toml`, what the settings window changed. Both are watched; a
//! broken one is reported with its line and column, and the last good config
//! stays in force.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use serde::{Deserialize, Serialize};
use yokoso_ui::{
    Color,
    motion::{Mode, Motion, Preset},
    theme::{Density, Palette, Theme},
};

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub bar: Bar,
    pub notifications: Notifications,
    pub osd: Osd,
    pub launcher: Launcher,
    pub polkit: Polkit,
    pub night: Night,
    pub lock: Lock,
    pub control: Control,
    pub game: Game,
    pub idle: Idle,
    pub session: Session,
    pub shot: Shot,
    pub clipboard: Clipboard,
    pub sounds: Sounds,
    pub look: Look,
    pub motion: Moves,
    pub probe: Probe,
    pub wallpaper: crate::wallpaper::Config,
    pub debug: Debug,
    pub greeter: Greeter,
}

/// Visual grouping style of the bar surface.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum BarLook {
    /// One continuous floating bar across the screen.
    #[default]
    Whole,
    /// Separate floating rounded pills for left, center, and right groups.
    Islands,
    /// Individual rounded capsules around each bar module.
    Capsules,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Bar {
    pub position: Edge,
    /// Visual style of the bar: `whole`, `islands`, or `capsules`.
    pub look: BarLook,
    /// Logical pixels: its height, and how far it floats from the edges.
    pub height: f32,
    pub margin: f32,
    /// The screens it is on, by their description or connector; none for
    /// the main one: the built-in screen, else the first.
    pub screens: Vec<String>,
    /// Its parts, at its start, in its middle and at its end.
    pub left: Vec<Module>,
    pub center: Vec<Module>,
    pub right: Vec<Module>,
    /// A bar whose modules differ on one screen. The first match wins;
    /// `*` is every screen that a named entry did not take.
    pub layout: Vec<BarLayout>,
    /// With a panel open, the pointer on another part opens that one's.
    pub hover_switch: bool,
    /// Hide the bar until the pointer reaches its screen edge or a panel opens.
    pub auto_hide: bool,
    /// Condition for `bar.auto_hide`: `always`, `fullscreen`, or `occupied`.
    pub auto_hide_mode: AutoHideMode,
    /// How a panel opens: out of its part, or down from the bar's edge.
    pub panels: Panels,
    pub clock: Clock,
    pub tray: Tray,
    pub battery: BatteryPart,
    pub network: Network,
    pub sound: Sound,
    pub media: Media,
    pub privacy: Part,
    pub wheel: Wheel,
    pub workspaces: Workspaces,
    pub weather: Weather,
    /// User-defined shell script modules shown in the bar.
    pub scripts: Vec<BarScript>,
}

impl Default for Bar {
    fn default() -> Self {
        Self {
            position: Edge::Top,
            look: BarLook::Whole,
            height: 40.0,
            margin: 8.0,
            screens: Vec::new(),
            left: vec![Module::Launcher, Module::Workspaces, Module::Media],
            center: vec![Module::Clock],
            right: vec![
                Module::Privacy,
                Module::Units,
                Module::Tray,
                Module::Layout,
                Module::Network,
                Module::Sound,
                Module::Battery,
                Module::Control,
                Module::Notifications,
            ],
            layout: Vec::new(),
            hover_switch: true,
            auto_hide: false,
            auto_hide_mode: AutoHideMode::Always,
            panels: Panels::default(),
            clock: Clock::default(),
            tray: Tray::default(),
            battery: BatteryPart::default(),
            network: Network::default(),
            sound: Sound::default(),
            media: Media::default(),
            privacy: Part::default(),
            wheel: Wheel::default(),
            workspaces: Workspaces::default(),
            weather: Weather::default(),
            scripts: Vec::new(),
        }
    }
}

/// Modules for one screen, instead of `bar.left`, `bar.center`, and `bar.right`.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct BarLayout {
    /// Connector, a piece of the monitor's description, or `*`.
    pub screen: String,
    pub left: Vec<Module>,
    pub center: Vec<Module>,
    pub right: Vec<Module>,
}

impl BarLayout {
    /// Whether this entry is the one for a screen named `connector`, whose
    /// monitor description is `description`.
    pub fn matches(&self, connector: &str, description: &str) -> bool {
        if self.screen.is_empty() {
            return false;
        }
        self.screen == "*" || self.screen == connector || description.contains(&self.screen)
    }
}

/// The layout for this screen: a named match before `*`, else none.
pub fn bar_layout<'a>(layouts: &'a [BarLayout], connector: &str, description: &str) -> Option<&'a BarLayout> {
    layouts
        .iter()
        .find(|layout| layout.screen != "*" && layout.matches(connector, description))
        .or_else(|| layouts.iter().find(|layout| layout.screen == "*"))
}

/// Optional UI feedback sounds played via `pw-play`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Sounds {
    /// Enable UI feedback sounds.
    pub enabled: bool,
    /// Playback volume (0.0 to 1.0).
    pub volume: f32,
    /// Custom sound file for notifications (empty uses freedesktop fallback).
    pub notification: String,
    /// Custom sound file for screenshots (empty uses freedesktop fallback).
    pub screenshot: String,
    /// Custom sound file for calendar timer completion (empty uses freedesktop fallback).
    pub timer: String,
}

impl Default for Sounds {
    fn default() -> Self {
        Self {
            enabled: false,
            volume: 0.6,
            notification: String::new(),
            screenshot: String::new(),
            timer: String::new(),
        }
    }
}

/// Label style shown on each workspace pill.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum WorkspaceLabels {
    /// Abstract window blocks/icons only (no text labels).
    #[default]
    None,
    /// Workspace index numbers (`1`, `2`, `3`, …).
    Numbers,
    /// Roman numerals (`I`, `II`, `III`, …).
    Roman,
    /// Workspace name if set, falling back to its index number.
    Names,
}

/// Active workspace indicator shape on the bar.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum WorkspaceShape {
    /// Rounded frame matching the theme corner radius.
    #[default]
    Round,
    /// Full capsule pill frame.
    Pill,
    /// Accent underline bar along the bottom edge.
    Bar,
}

/// `[bar.workspaces]`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Workspaces {
    /// Show application icons instead of abstract blocks for windows.
    pub apps: bool,
    /// Workspace label style: `none`, `numbers`, `roman`, or `names`.
    pub labels: WorkspaceLabels,
    /// Active workspace indicator shape: `round`, `pill`, or `bar`.
    pub shape: WorkspaceShape,
    /// Show empty inactive workspaces on the map.
    pub empty: bool,
}

impl Default for Workspaces {
    fn default() -> Self {
        Self {
            apps: false,
            labels: WorkspaceLabels::None,
            shape: WorkspaceShape::Round,
            empty: true,
        }
    }
}

/// Which bar section a custom script module is placed in.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum BarSection {
    Left,
    Center,
    #[default]
    Right,
}

/// A user-defined shell script module in `[[bar.scripts]]`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct BarScript {
    /// Unique name for the script module.
    pub name: String,
    /// Section of the bar where the module appears: `left`, `center`, or `right`.
    pub section: BarSection,
    /// Shell command whose stdout sets the module text (plain text or JSON
    /// `{"text", "tooltip", "icon", "class"}`). Empty output hides the module.
    /// `class` is `warning` or `critical`.
    pub command: String,
    /// Polling interval in seconds (0 runs once at startup). Ignored when
    /// `signal` is set.
    pub every: u64,
    /// The command stays running and each line of stdout is a new reading.
    pub signal: bool,
    /// Optional built-in icon name.
    pub icon: String,
    /// Optional shell command run on left click.
    pub on_click: String,
    /// Optional shell command run on right click.
    pub on_right_click: String,
    /// Optional shell command run on scroll. `YOKOSO_SCROLL` is `1` or `-1`.
    pub on_scroll: String,
}

impl Default for BarScript {
    fn default() -> Self {
        Self {
            name: String::new(),
            section: BarSection::Right,
            command: String::new(),
            every: 5,
            signal: false,
            icon: String::new(),
            on_click: String::new(),
            on_right_click: String::new(),
            on_scroll: String::new(),
        }
    }
}

/// Action performed when scrolling on empty space in a bar zone.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum WheelAction {
    #[default]
    None,
    Volume,
    Brightness,
    Workspaces,
    Media,
}

/// Scroll-wheel actions on empty space in the left, center, and right thirds
/// of the bar.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Wheel {
    pub left: WheelAction,
    pub center: WheelAction,
    pub right: WheelAction,
    /// Percent brightness changes per wheel notch.
    pub brightness_step: f32,
}

impl Default for Wheel {
    fn default() -> Self {
        Self {
            left: WheelAction::None,
            center: WheelAction::None,
            right: WheelAction::None,
            brightness_step: 5.0,
        }
    }
}

/// When `bar.auto_hide = true`, which condition hides the bar automatically.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AutoHideMode {
    /// Hide whenever the pointer is away and no panel is open.
    #[default]
    Always,
    /// Stay visible unless a fullscreen window is active on that output.
    Fullscreen,
    /// Stay visible on an empty workspace; hide whenever windows are present.
    Occupied,
}

/// How a panel opens from the bar.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Panels {
    /// Out of its part's lower edge, as wide as the part at first.
    #[default]
    Grow,
    /// Down from the bar's edge under its part, as a list drops; the part
    /// stays as it is.
    Drop,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
}

impl Edge {
    /// Whether this edge runs vertically along the left or right of the screen.
    pub fn is_vertical(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
}

/// A part of the bar.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Module {
    /// The app and command launcher, from its button.
    Launcher,
    Workspaces,
    Media,
    Clock,
    Privacy,
    Tray,
    Layout,
    Network,
    Sound,
    Battery,
    /// The power profile: a bolt in its colour, the next one on a click.
    Power,
    /// The control center: quick sliders and tiles open from it.
    Control,
    /// The bell: how many are new, quiet or not; the history opens from it.
    Notifications,
    /// Clipboard history shortcut: opens the launcher's clipboard mode.
    Clipboard,
    /// Failed systemd units indicator (hidden when none are failed).
    Units,
    /// System CPU, memory, and temperature monitor.
    System,
    /// Active focused window title.
    Title,
    /// Caps Lock / Num Lock indicator (hidden when both are off).
    Locks,
    /// Optional local weather summary and forecast popup (Open-Meteo, cached).
    Weather,
    /// A power button: the session menu opens from it.
    Session,
}

/// Temperature unit for `[bar.weather]`.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TempUnit {
    #[default]
    Celsius,
    Fahrenheit,
}

/// `[bar.weather]`: optional Open-Meteo weather settings (zero network requests
/// unless `"weather"` is included in `bar.left`, `bar.center`, or `bar.right`).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Weather {
    /// Latitude in degrees (-90..90); falls back to `night.latitude` when unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latitude: Option<f64>,
    /// Longitude in degrees (-180..180); falls back to `night.longitude` when unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub longitude: Option<f64>,
    /// Temperature display unit: `celsius` or `fahrenheit`.
    pub unit: TempUnit,
    /// Refresh interval in minutes (minimum 10).
    pub interval: u32,
}

impl Default for Weather {
    fn default() -> Self {
        Self {
            latitude: None,
            longitude: None,
            unit: TempUnit::Celsius,
            interval: 30,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Clock {
    /// As strftime has it: "%H:%M", "%-I:%M %p".
    #[serde(deserialize_with = "strftime")]
    pub format: String,
    /// Show seconds when using the default `%H:%M` format.
    pub seconds: bool,
    /// The date beside the time.
    pub date: bool,
    #[serde(deserialize_with = "strftime")]
    pub date_format: String,
    /// Show ISO week numbers in the calendar popup.
    pub week_numbers: bool,
    /// Local `.ics` files or directories of calendars shown in the calendar popup.
    pub calendars: Vec<String>,
}

/// The system tray on the bar.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Tray {
    /// Keep unpinned items behind a toggle button until opened.
    pub drawer: bool,
    /// Show items whose status is Passive as well.
    pub passive: bool,
    /// Item IDs kept out of the tray altogether.
    pub hidden: Vec<String>,
    /// Item IDs kept on the bar even when `drawer` is enabled.
    pub pinned: Vec<String>,
}

/// A part that opens something elsewhere on a click, until it has a panel
/// of its own: a command, as words.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Part {
    pub on_click: Vec<String>,
}

/// When a bar module shows its text label beside its icon.
/// Accepts booleans (`true` = `always`, `false` = `never`) or strings
/// (`"always"`, `"hover"`, `"never"`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LabelMode {
    Always,
    Hover,
    #[default]
    Never,
}

impl LabelMode {
    pub fn show(self, hovered: bool) -> bool {
        match self {
            Self::Always => true,
            Self::Hover => hovered,
            Self::Never => false,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Self::Always => "always",
            Self::Hover => "hover",
            Self::Never => "never",
        }
    }
}

impl Serialize for LabelMode {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.word())
    }
}

impl<'de> Deserialize<'de> for LabelMode {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl serde::de::Visitor<'_> for Visitor {
            type Value = LabelMode;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a boolean or \"always\", \"hover\", \"never\"")
            }
            fn visit_bool<E: serde::de::Error>(self, v: bool) -> Result<LabelMode, E> {
                Ok(if v { LabelMode::Always } else { LabelMode::Never })
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<LabelMode, E> {
                match v {
                    "always" => Ok(LabelMode::Always),
                    "hover" => Ok(LabelMode::Hover),
                    "never" => Ok(LabelMode::Never),
                    other => Err(E::custom(format!(
                        "invalid label mode {other:?}: want \"always\", \"hover\", \"never\", or a boolean"
                    ))),
                }
            }
        }
        deserializer.deserialize_any(Visitor)
    }
}

/// `[bar.battery]`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct BatteryPart {
    pub on_click: Vec<String>,
    /// Show charge percentage beside the battery icon (`"always"`, `"hover"`, `"never"`, or bool).
    pub label: LabelMode,
}

impl Default for BatteryPart {
    fn default() -> Self {
        Self {
            on_click: Vec::new(),
            label: LabelMode::Always,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Network {
    pub on_click: Vec<String>,
    /// Connections that count as a VPN though NetworkManager doesn't call
    /// them one, by name: a tunnel brought up by hand.
    pub vpn: Vec<String>,
    /// Show SSID or connection name beside the network icon (`"always"`, `"hover"`, `"never"`, or bool).
    pub label: LabelMode,
    /// Poll local Tailscale status (`tailscale status --json`) and expose a quick toggle in Control Center.
    pub tailscale: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Sound {
    pub on_click: Vec<String>,
    /// Percent the wheel moves the volume by, a notch.
    pub step: f32,
    /// How loud the wheel and the sound page go, percent: past 100, up to
    /// 150, is louder than the output is made to be.
    pub max: f32,
    /// Show volume percentage beside the speaker icon (`"always"`, `"hover"`, `"never"`, or bool).
    pub label: LabelMode,
}

impl Default for Sound {
    fn default() -> Self {
        Self {
            on_click: Vec::new(),
            step: 5.0,
            max: 100.0,
            label: LabelMode::Never,
        }
    }
}

/// `[bar.media]`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Media {
    /// Maximum track title characters shown on the bar (`10` to `80`).
    pub max_chars: usize,
}

impl Default for Media {
    fn default() -> Self {
        Self { max_chars: 32 }
    }
}

fn strftime<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let format = String::deserialize(deserializer)?;
    crate::bar::clock::check(&format).map_err(serde::de::Error::custom)?;
    Ok(format)
}

impl Default for Clock {
    fn default() -> Self {
        Self {
            format: "%H:%M".into(),
            seconds: false,
            date: false,
            date_format: "%a %-d %b".into(),
            week_numbers: true,
            calendars: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Probe {
    /// "#rrggbb".
    #[serde(deserialize_with = "color", serialize_with = "color_out")]
    pub accent: Color,
    /// Logical pixels.
    pub radius: f32,
}

impl Default for Probe {
    fn default() -> Self {
        Self {
            accent: Color::hex("#f3a17a").expect("a color"),
            radius: 8.0,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Debug {
    /// Frame times and counts over every surface.
    pub overlay: bool,
}

/// How the shell looks: whose colors, dark or light, accent, density, font, radius, and opacity.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Look {
    pub palette: Source,
    /// For Material's colors; a base16 scheme is dark or light itself.
    pub theme: Shade,
    /// `en`, `ru`, or `auto` (a locale that starts with `ru`).
    pub lang: String,
    /// "#rrggbb", or a base16 slot, "base09"; none for the palette's own:
    /// base09 of a scheme, Material's peach.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accent: Option<Accent>,
    /// Spacing and sizing density across the UI: `compact`, `normal`, or `comfortable`.
    pub density: Pack,
    /// Font family name; empty uses the system sans-serif.
    pub font: String,
    /// Base body font size in logical pixels (`10` to `22`).
    pub font_size: f32,
    /// Global UI size scale multiplier (`0.75` to `1.5`).
    pub scale: f32,
    /// Corner radius in logical pixels (0 to 24).
    pub radius: f32,
    /// Surface background opacity (0.3 to 1.0).
    pub opacity: f32,
    /// Blur behind panels, launcher, and OSD (`ext-background-effect-v1`).
    pub blur: bool,
    /// Blur behind notification toasts (`ext-background-effect-v1`).
    pub toast_blur: bool,
    /// Blur behind the bar. With `real_blur`, the strip samples live windows.
    pub bar_blur: bool,
    /// Blur behind the `yokoso settings` window (`ext-background-effect-v1`).
    pub settings_blur: bool,
    /// Live windows behind the bar, panels, launcher, toasts, OSD, and the
    /// settings window (`xray false` in niri.kdl). Each surface is re-blurred
    /// only when something under it changes.
    pub real_blur: bool,
    /// Sync active/inactive/urgent window border and focus-ring colors into `niri.kdl`.
    pub sync_niri_colors: bool,
    /// Optional shell command (`sh -c`) run whenever the active theme palette changes.
    pub on_palette_change: String,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            palette: Source::default(),
            theme: Shade::default(),
            lang: "auto".into(),
            accent: None,
            density: Pack::default(),
            font: String::new(),
            font_size: 14.0,
            scale: 1.0,
            radius: 8.0,
            opacity: 1.0,
            blur: false,
            toast_blur: false,
            bar_blur: false,
            settings_blur: false,
            real_blur: false,
            sync_niri_colors: false,
            on_palette_change: String::new(),
        }
    }
}

/// UI spacing density.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Pack {
    Compact,
    #[default]
    Normal,
    Comfortable,
}

/// Where the colors come from.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// Stylix's scheme where there is one, else Material's.
    #[default]
    Auto,
    /// Stylix's base16 scheme, `$XDG_CONFIG_HOME/stylix/palette.json`.
    Stylix,
    /// Material 3's, made from the accent.
    Material,
    /// Material 3's, with seed color extracted automatically from `wallpaper.path`.
    Wallpaper,
}

/// An accent: a color, or a slot of the base16 scheme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Accent {
    Color(Color),
    Slot(usize),
}

impl Accent {
    /// "#rrggbb" or "base08" to "base0F", any case.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if let Some(slot) = text.to_lowercase().strip_prefix("base0") {
            return usize::from_str_radix(slot, 16)
                .ok()
                .filter(|_| slot.len() == 1)
                .map(Accent::Slot);
        }
        (text.len() == 7 && text.starts_with('#'))
            .then(|| Color::hex(text))
            .flatten()
            .map(Accent::Color)
    }

    pub fn word(self) -> String {
        match self {
            Accent::Color(color) => {
                let [r, g, b, _] = color.0.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
                format!("#{r:02x}{g:02x}{b:02x}")
            }
            Accent::Slot(slot) => format!("base{slot:02X}"),
        }
    }
}

impl<'de> Deserialize<'de> for Accent {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Accent::parse(&text).ok_or_else(|| {
            serde::de::Error::custom(format!(
                "not an accent: {text:?}, want \"#rrggbb\" or a slot, \"base09\""
            ))
        })
    }
}

impl Serialize for Accent {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.word())
    }
}

/// Stylix's base16 scheme, as it writes it for anything to read, beside
/// yokoso's config: none where there is none, or it can't be read.
pub fn stylix() -> Option<[Color; 16]> {
    let path = dir().parent()?.join("stylix/palette.json");
    let text = std::fs::read_to_string(path).ok()?;
    let json: serde_json::Value = serde_json::from_str(&text).ok()?;
    let mut base = [Color::WHITE; 16];
    for (slot, color) in base.iter_mut().enumerate() {
        let hex = json.get(format!("base{slot:02X}"))?.as_str()?;
        *color = Color::hex(&format!("#{}", hex.trim_start_matches('#')))?;
    }
    Some(base)
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Shade {
    #[default]
    Dark,
    Light,
}

/// How things move: the spring most of them take, how fast, and whether
/// they bounce or move at all. Content, lists and small things keep a
/// snappy spring of their own.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Moves {
    pub preset: Spring,
    /// Times as fast: 0.25 to 4.
    #[serde(deserialize_with = "speed")]
    pub speed: f32,
    pub mode: Pace,
}

impl Default for Moves {
    fn default() -> Self {
        Self {
            preset: Spring::Expressive,
            speed: Motion::default().speed,
            mode: Pace::Normal,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Spring {
    #[default]
    Expressive,
    Bouncy,
    Snappy,
    Calm,
    Gentle,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Pace {
    #[default]
    Normal,
    /// No bounces anywhere.
    Reduced,
    /// Everything at once.
    Off,
}

fn speed<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<f32, D::Error> {
    let speed = f32::deserialize(deserializer)?;
    if !(0.25..=4.0).contains(&speed) {
        return Err(serde::de::Error::custom(format!("speed {speed} is not from 0.25 to 4")));
    }
    Ok(speed)
}

/// Cached wallpaper seed extraction keyed by `(path, mtime, len)`.
fn wallpaper_seed(path: &str) -> Option<Color> {
    use std::sync::Mutex;

    struct Cached {
        path: String,
        modified: Option<std::time::SystemTime>,
        len: u64,
        seed: Option<Color>,
    }

    static CACHE: Mutex<Option<Cached>> = Mutex::new(None);

    let full = crate::wallpaper::expand(path)?;
    let meta = std::fs::metadata(&full).ok()?;
    let (modified, len) = (meta.modified().ok(), meta.len());
    if let Ok(guard) = CACHE.lock()
        && let Some(cached) = guard.as_ref()
        && cached.path == path
        && cached.modified == modified
        && cached.len == len
    {
        return cached.seed;
    }
    let picture = yokoso_ui::picture::Picture::load(&full, 64)?;
    let seed = yokoso_ui::theme::seed_from_picture(&picture);
    if let Ok(mut guard) = CACHE.lock() {
        *guard = Some(Cached {
            path: path.to_owned(),
            modified,
            len,
            seed,
        });
    }
    seed
}

impl Config {
    /// Corner radius niri should clip the bar with, when the bar surface is
    /// that one rounded rect. Islands, capsules, and an auto-hidden bar are
    /// `None`: their blur stays a client region.
    /// Corner radius for a resting panel or launcher card. `None` while blur
    /// is off: those surfaces keep a client region, or no blur at all.
    pub fn panel_blur_radius(&self) -> Option<f32> {
        self.look.blur.then(|| self.look.radius.clamp(0.0, 24.0))
    }

    pub fn bar_blur_radius(&self) -> Option<f32> {
        if !self.look.bar_blur || self.bar.auto_hide || self.bar.look != BarLook::Whole {
            return None;
        }
        let radius = self.look.radius.clamp(0.0, 24.0);
        let thick = self.bar.height.max(0.0);
        Some(radius.min(thick / 2.0).max(0.0))
    }

    /// Resolves `(latitude, longitude)` for `[bar.weather]`, falling back to
    /// `[night]` coordinates when non-zero.
    pub fn weather_coords(&self) -> Option<(f64, f64)> {
        if let (Some(lat), Some(lon)) = (self.bar.weather.latitude, self.bar.weather.longitude)
            && lat.is_finite()
            && lon.is_finite()
            && (-90.0..=90.0).contains(&lat)
            && (-180.0..=180.0).contains(&lon)
        {
            return Some((lat, lon));
        }
        let (lat, lon) = (self.night.latitude, self.night.longitude);
        if (lat != 0.0 || lon != 0.0)
            && lat.is_finite()
            && lon.is_finite()
            && (-90.0..=90.0).contains(&lat)
            && (-180.0..=180.0).contains(&lon)
        {
            return Some((lat, lon));
        }
        None
    }

    /// The theme the shell draws with: the look and the motion asked for,
    /// the rest as it comes.
    pub fn theme(&self) -> Theme {
        crate::lang::use_config(&self.look.lang);
        match self.look.palette {
            Source::Material => self.theme_with_seed(None, None),
            Source::Wallpaper => {
                let derived = wallpaper_seed(&self.wallpaper.path);
                self.theme_with_seed(None, derived)
            }
            Source::Auto | Source::Stylix => self.theme_with_seed(stylix(), None),
        }
    }

    /// The theme, with `scheme` as the base16 one there is.
    #[cfg(test)]
    pub fn theme_with(&self, scheme: Option<[Color; 16]>) -> Theme {
        self.theme_with_seed(scheme, None)
    }

    fn theme_with_seed(&self, scheme: Option<[Color; 16]>, derived_seed: Option<Color>) -> Theme {
        let seed = match (self.look.accent, &scheme, derived_seed) {
            (Some(Accent::Color(color)), _, _) => color,
            (Some(Accent::Slot(slot)), Some(base), _) => base[slot.min(15)],
            (None, Some(base), _) => base[0x9],
            (_, None, Some(seed)) => seed,
            (_, None, None) => Palette::default().seed,
        };
        let dark = match &scheme {
            // A scheme whose background is darker than its text is dark.
            Some(base) => base[0].0[..3].iter().sum::<f32>() < base[5].0[..3].iter().sum::<f32>(),
            None => self.look.theme == Shade::Dark,
        };
        let palette = Palette {
            seed,
            dark,
            base16: scheme,
            ..Palette::default()
        };
        let preset = match self.motion.preset {
            Spring::Expressive => Preset::Expressive,
            Spring::Bouncy => Preset::Bouncy,
            Spring::Snappy => Preset::Snappy,
            Spring::Calm => Preset::Calm,
            Spring::Gentle => Preset::Gentle,
        };
        let mode = match self.motion.mode {
            Pace::Normal => Mode::Normal,
            Pace::Reduced => Mode::Reduced,
            Pace::Off => Mode::Off,
        };
        let motion = Motion {
            global: preset.params(),
            speed: self.motion.speed,
            mode,
            ..Motion::default()
        };
        let density = match self.look.density {
            Pack::Compact => Density::Compact,
            Pack::Normal => Density::Normal,
            Pack::Comfortable => Density::Comfortable,
        };
        let mut theme = Theme::new(palette, density, motion);
        let font = self.look.font.trim();
        theme.font = (!font.is_empty()).then(|| font.to_owned());
        let ui_scale = self.look.scale.clamp(0.75, 1.5);
        if (ui_scale - 1.0).abs() > 1e-3 {
            theme.sizes.gap = (theme.sizes.gap * ui_scale).round().max(4.0);
            theme.sizes.pad = (theme.sizes.pad * ui_scale).round().max(6.0);
            theme.sizes.control = (theme.sizes.control * ui_scale).round().max(24.0);
            theme.sizes.icon = (theme.sizes.icon * ui_scale).round().max(14.0);
        }
        let font_scale = (self.look.font_size.clamp(10.0, 22.0) / 14.0) * ui_scale;
        if (font_scale - 1.0).abs() > 1e-3 {
            theme.sizes.body = (theme.sizes.body * font_scale).round().max(9.0);
            theme.sizes.label = (theme.sizes.label * font_scale).round().max(8.0);
            theme.sizes.small = (theme.sizes.small * font_scale).round().max(8.0);
            theme.sizes.title = (theme.sizes.title * font_scale).round().max(11.0);
            theme.sizes.headline = (theme.sizes.headline * font_scale).round().max(14.0);
        }
        let radius = self.look.radius.clamp(0.0, 24.0);
        theme.sizes.radius = radius;
        theme.sizes.radius_inner = (radius * 0.5).clamp(0.0, 12.0);
        // When any blur is enabled and opacity was left at 1.0, apply a
        // sensible translucent default so blur is visible right away.
        let any_blur = self.look.blur || self.look.toast_blur || self.look.bar_blur || self.look.settings_blur;
        theme.opacity = if any_blur && self.look.opacity >= 0.999 {
            0.78
        } else {
            self.look.opacity.clamp(0.3, 1.0)
        };
        theme
    }
}
fn color_out<S: serde::Serializer>(color: &Color, serializer: S) -> Result<S::Ok, S::Error> {
    let [r, g, b, _] = color.0.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
    serializer.serialize_str(&format!("#{r:02x}{g:02x}{b:02x}"))
}

fn color<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Color, D::Error> {
    let text = String::deserialize(deserializer)?;
    Color::hex(&text).ok_or_else(|| serde::de::Error::custom(format!("not a color: {text:?}, want \"#rrggbb\"")))
}

/// Where the config lives.
pub fn dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("yokoso")
}

pub const FILES: [&str; 2] = ["config.toml", "overrides.toml"];

/// Reads the config from `dir`: its files laid one over the next. A missing
/// file counts as empty.
pub fn load(dir: &Path) -> Result<Config, String> {
    let mut merged = toml::Table::new();
    for name in FILES {
        lay_over(&mut merged, read(&dir.join(name))?);
    }
    Config::deserialize(toml::Value::Table(merged)).map_err(|error| error.message().to_owned())
}

/// One file's table, checked alone so its mistakes are found where they
/// are. A missing file is an empty one.
pub fn read(path: &Path) -> Result<toml::Table, String> {
    let source = match std::fs::read_to_string(path) {
        Ok(source) => source,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(toml::Table::new()),
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    let table: toml::Table = toml::from_str(&source).map_err(|error| located(path, &source, &error))?;
    Config::deserialize(toml::Value::Table(table.clone()))
        .map_err(|error| format!("{}: {}", path.display(), error.message()))?;
    Ok(table)
}

/// Checks one file alone: for `yokoso validate`.
pub fn validate(path: &Path) -> Result<(), String> {
    let source = std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let table: toml::Table = toml::from_str(&source).map_err(|error| located(path, &source, &error))?;
    Config::deserialize(toml::Value::Table(table))
        .map_err(|error| format!("{}: {}", path.display(), error.message()))?;
    Ok(())
}

/// `upper` laid over `lower`: tables merge key by key, anything else is
/// replaced.
pub fn lay_over(lower: &mut toml::Table, upper: toml::Table) {
    for (key, value) in upper {
        match (lower.get_mut(&key), value) {
            (Some(toml::Value::Table(below)), toml::Value::Table(above)) => lay_over(below, above),
            (_, value) => {
                lower.insert(key, value);
            }
        }
    }
}

/// "path:line:column: message", where the parser says where.
fn located(path: &Path, source: &str, error: &toml::de::Error) -> String {
    let Some(span) = error.span() else {
        return format!("{}: {}", path.display(), error.message());
    };
    let before = &source[..span.start.min(source.len())];
    let line = before.matches('\n').count() + 1;
    let column = before.rsplit('\n').next().map_or(0, |last| last.chars().count()) + 1;
    format!("{}:{line}:{column}: {}", path.display(), error.message())
}

/// Watches `dir` and calls `changed` with a fresh load each time one of its
/// files changes, a short while after the last write.
pub fn watch(dir: PathBuf, changed: impl Fn(Result<Config, String>) + Send + 'static) -> Result<(), String> {
    use inotify::{Inotify, WatchMask};
    std::fs::create_dir_all(&dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    let mut inotify = Inotify::init().map_err(|error| error.to_string())?;
    inotify
        .watches()
        .add(
            &dir,
            WatchMask::CLOSE_WRITE | WatchMask::MOVED_TO | WatchMask::CREATE | WatchMask::DELETE,
        )
        .map_err(|error| format!("{}: {error}", dir.display()))?;
    // Stylix's scheme beside it: a rebuild that changes it changes the look.
    if let Some(stylix) = dir
        .parent()
        .map(|config| config.join("stylix"))
        .filter(|stylix| stylix.is_dir())
    {
        let _ = inotify.watches().add(
            &stylix,
            WatchMask::CLOSE_WRITE | WatchMask::MOVED_TO | WatchMask::CREATE | WatchMask::DELETE,
        );
    }
    std::thread::Builder::new()
        .name("config".into())
        .spawn(move || {
            let mut buffer = [0u8; 4096];
            loop {
                let Ok(events) = inotify.read_events_blocking(&mut buffer) else {
                    return;
                };
                let ours = events
                    .filter_map(|event| event.name.map(|name| name.to_string_lossy().into_owned()))
                    .any(|name| FILES.contains(&name.as_str()) || name == "palette.json");
                if !ours {
                    continue;
                }
                // Editors write in several steps: wait for the last one.
                std::thread::sleep(Duration::from_millis(100));
                changed(load(&dir));
            }
        })
        .map_err(|error| error.to_string())?;
    Ok(())
}

/// Notifications: their toasts, their history, quiet times and rules.
/// Screen corner where notification toasts appear.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Corner {
    #[default]
    TopRight,
    TopLeft,
    BottomRight,
    BottomLeft,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Notifications {
    /// Screen corner for toasts: `top-right`, `top-left`, `bottom-right`, `bottom-left`.
    pub position: Corner,
    /// How many toasts show at once; more wait their turn.
    pub visible: usize,
    /// Seconds a toast shows; a low one, a critical one (0: until closed).
    pub timeout: f32,
    pub timeout_low: f32,
    pub timeout_critical: f32,
    /// Critical ones over full-screen windows too.
    pub over_fullscreen: bool,
    /// How many the history keeps.
    pub history: usize,
    /// Quiet from and until, "23:00" and "08:00"; none for no such time.
    #[serde(deserialize_with = "time_of_day")]
    pub quiet_from: String,
    #[serde(deserialize_with = "time_of_day")]
    pub quiet_until: String,
    /// Quiet while the screen is shared.
    pub quiet_sharing: bool,
    /// Battery percentage at which to warn (0 disables); 5% is critical.
    pub low_battery: u8,
    pub rules: Vec<Rule>,
}

impl Default for Notifications {
    fn default() -> Self {
        Self {
            position: Corner::TopRight,
            visible: 3,
            timeout: 5.0,
            timeout_low: 3.0,
            timeout_critical: 10.0,
            over_fullscreen: true,
            history: 100,
            quiet_from: String::new(),
            quiet_until: String::new(),
            quiet_sharing: false,
            low_battery: 20,
            rules: Vec::new(),
        }
    }
}

/// What a rule does with the notifications it takes.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Act {
    /// Gone, not kept.
    Hide,
    /// Kept, never a toast.
    #[default]
    Quiet,
    /// A toast even while quiet.
    Through,
    /// Its command runs, and it goes on as any other.
    Run,
}

/// A rule: notifications from an app, with some words in them, or both.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Rule {
    /// The app's name or its desktop entry, any case.
    pub app: String,
    /// Words in its summary or body, any case.
    pub text: String,
    pub action: Act,
    /// For `run`: a command, as words; the notification's summary and body
    /// in YOKOSO_SUMMARY and YOKOSO_BODY.
    pub run: Vec<String>,
}

fn time_of_day<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let time = String::deserialize(deserializer)?;
    if !time.is_empty() && chrono::NaiveTime::parse_from_str(&time, "%H:%M").is_err() {
        return Err(serde::de::Error::custom(format!(
            "{time:?} is not a time of day, as \"23:00\""
        )));
    }
    Ok(time)
}

/// The launcher.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Launcher {
    /// What runs a terminal application, as `kitty -e`; empty for
    /// `xdg-terminal-exec`, else the first terminal installed.
    pub terminal: String,
    /// Where `?` searches the web: an address with `%s` for the words.
    pub web: String,
    /// Default target currency code (e.g. `"EUR"`, `"USD"`) for single-currency
    /// shorthand queries like `100 usd` or `$50`. Empty requires both currencies.
    pub currency: String,
    /// Desktop entry IDs pinned to the top of the app list (empty query).
    pub pinned: Vec<String>,
    /// Desktop entry IDs hidden from launcher results.
    pub hidden: Vec<String>,
    /// Modes made of scripts, each reached via `/<name> `.
    #[serde(deserialize_with = "modes")]
    pub modes: Vec<Custom>,
}

impl Default for Launcher {
    fn default() -> Self {
        Self {
            terminal: String::new(),
            web: "https://duckduckgo.com/?q=%s".into(),
            currency: String::new(),
            pinned: Vec::new(),
            hidden: Vec::new(),
            modes: Vec::new(),
        }
    }
}

/// The polkit authentication agent: the dialog that asks for a password
/// when something needs more rights than it has.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Polkit {
    /// Whether the shell is the session's authentication agent. Read at
    /// start. Off where another agent runs.
    pub enabled: bool,
    /// polkit's own helper, the program that checks what is typed; empty
    /// for the first there is of the places systems keep it in.
    pub helper: String,
}

impl Default for Polkit {
    fn default() -> Self {
        Self {
            enabled: true,
            helper: String::new(),
        }
    }
}

/// A user-defined quick-toggle tile in `[[control.custom]]`.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct CustomTile {
    /// Unique identifier for the tile (may be placed in `control.tiles`;
    /// appended automatically if omitted).
    pub id: String,
    /// Display title on the tile.
    pub title: String,
    /// Built-in icon name (defaults to `"tune"`).
    pub icon: String,
    /// Shell command whose exit status (`0` = on) and stdout (first line or
    /// JSON `{"on", "line"}`) determine the tile state.
    pub state: String,
    /// Shell command run when the tile is clicked.
    pub on_click: String,
}

/// Tile layout density inside the control center.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TileSize {
    /// Two wide tiles per row with subtitle text.
    #[default]
    Large,
    /// Three compact tiles per row.
    Small,
}

/// The control center.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Control {
    /// Its tiles, in the order shown: wifi, bluetooth, airplane, night,
    /// power, awake, or custom tile ids.
    pub tiles: Vec<String>,
    /// How wide it is.
    pub width: f32,
    /// Tile layout size: `large` (2 per row) or `small` (3 per row).
    pub size: TileSize,
    /// User-defined shell-backed quick tiles.
    pub custom: Vec<CustomTile>,
}

impl Default for Control {
    fn default() -> Self {
        Self {
            tiles: ["wifi", "bluetooth", "airplane", "night", "power", "awake"]
                .map(String::from)
                .to_vec(),
            width: 400.0,
            size: TileSize::Large,
            custom: Vec::new(),
        }
    }
}

/// `[game]`: low-overhead game mode (manual tile/IPC or automatic on fullscreen).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Game {
    /// Automatically enable game mode while a fullscreen window is focused.
    pub fullscreen: bool,
    /// Disable compositor background blur while game mode is active.
    pub disable_blur: bool,
    /// Disable shell animations (`motion.mode = off`) while game mode is active.
    pub disable_animations: bool,
    /// Silence non-critical notification toasts while game mode is active.
    pub quiet: bool,
    /// Keep the session awake (hold back idle timers) while game mode is active.
    pub awake: bool,
}

impl Default for Game {
    fn default() -> Self {
        Self {
            fullscreen: false,
            disable_blur: true,
            disable_animations: true,
            quiet: true,
            awake: true,
        }
    }
}

/// A mode of the launcher made of scripts: gone to by `/name ` typed, or by
/// its tab.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Custom {
    /// What is typed after the slash: small letters, digits, `-` and `_`,
    /// and none of the launcher's own words.
    pub name: String,
    /// A shell command that prints its rows, a line each:
    /// `text<TAB>subtext<TAB>value`, the last two where there are any. Its
    /// `$1` is what is typed, for a live one.
    pub list: String,
    /// A shell command run as a row is used: `$1` the row's value, or its
    /// text where it has none, `$2` what is typed. With none, the value is
    /// copied.
    pub run: String,
    /// Listed again as what is typed changes, a moment after the last key;
    /// else once each time the launcher opens, what is typed finding among
    /// its lines.
    pub live: bool,
    /// One of the shell's own icons, by name; a plain one with none.
    pub icon: String,
}

fn modes<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<Custom>, D::Error> {
    let modes = Vec::<Custom>::deserialize(deserializer)?;
    crate::modes::check(&modes).map_err(serde::de::Error::custom)?;
    Ok(modes)
}

/// What the session menu can do.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum SessionAction {
    Lock,
    Logout,
    Suspend,
    Hibernate,
    Reboot,
    Poweroff,
}

/// The session menu.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Session {
    /// Its actions, in order: lock, logout, suspend, hibernate, reboot,
    /// poweroff. Hibernate shows only where the machine can.
    pub actions: Vec<SessionAction>,
    /// Logging out, restarting and powering off ask once before they do it.
    pub confirm: bool,
    /// Seconds the question waits for its answer.
    pub confirm_seconds: f32,
    /// What locks the screen, as words.
    pub lock_command: Vec<String>,
    /// What logs out, as words; empty to have niri quit.
    pub logout_command: Vec<String>,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            actions: vec![
                SessionAction::Lock,
                SessionAction::Logout,
                SessionAction::Suspend,
                SessionAction::Hibernate,
                SessionAction::Reboot,
                SessionAction::Poweroff,
            ],
            confirm: true,
            confirm_seconds: 5.0,
            lock_command: vec!["yokoso".into(), "lock".into()],
            logout_command: Vec::new(),
        }
    }
}

/// Screen recorder backend selection.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum RecordBackend {
    /// Auto-detect: prefers `gpu-screen-recorder`, then `wl-screenrec`, then `wf-recorder`.
    #[default]
    Auto,
    GpuScreenRecorder,
    WfRecorder,
    WlScreenrec,
}

/// Hardware/software video codec for screen recording.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum RecordCodec {
    #[default]
    Auto,
    H264,
    Hevc,
    Av1,
}

/// Encoding quality preset for screen recording.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum RecordQuality {
    Medium,
    #[default]
    High,
    VeryHigh,
}

/// Audio tracks captured during screen recording.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum RecordAudio {
    None,
    #[default]
    System,
    Mic,
    Both,
}

/// Output container format for screen recordings.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum RecordFormat {
    #[default]
    Mp4,
    Mkv,
}

impl RecordFormat {
    pub fn extension(self) -> &'static str {
        match self {
            RecordFormat::Mp4 => "mp4",
            RecordFormat::Mkv => "mkv",
        }
    }
}

/// Structured screen recording options (ignored when `shot.recorder` sets a custom command).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Record {
    /// Recorder backend: `auto`, `gpu-screen-recorder`, `wf-recorder`, or `wl-screenrec`.
    pub backend: RecordBackend,
    /// Video codec: `auto`, `h264`, `hevc`, or `av1`.
    pub codec: RecordCodec,
    /// Capture frame rate (`15` to `240`).
    #[serde(deserialize_with = "record_fps")]
    pub fps: u32,
    /// Visual quality preset: `medium`, `high`, or `very-high`.
    pub quality: RecordQuality,
    /// Audio source: `none`, `system`, `mic`, or `both`.
    pub audio: RecordAudio,
    /// Include the pointer cursor in recordings.
    pub cursor: bool,
    /// Output container format: `mp4` or `mkv`.
    pub format: RecordFormat,
    /// Explicit DRM render device for VAAPI encoding (e.g. `"/dev/dri/renderD128"`).
    /// Empty auto-selects the integrated GPU so discrete GPUs stay suspended.
    #[serde(deserialize_with = "render_device")]
    pub device: String,
}

impl Default for Record {
    fn default() -> Self {
        Self {
            backend: RecordBackend::Auto,
            codec: RecordCodec::Auto,
            fps: 60,
            quality: RecordQuality::High,
            audio: RecordAudio::System,
            cursor: true,
            format: RecordFormat::Mp4,
            device: String::new(),
        }
    }
}

fn record_fps<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    let fps = u32::deserialize(deserializer)?;
    if !(15..=240).contains(&fps) {
        return Err(serde::de::Error::custom(format!(
            "{fps} is not a frame rate from 15 to 240 fps"
        )));
    }
    Ok(fps)
}

fn render_device<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let dev = String::deserialize(deserializer)?;
    let trimmed = dev.trim();
    if !trimmed.is_empty() && !trimmed.starts_with("/dev/") {
        return Err(serde::de::Error::custom(format!(
            "{trimmed} must be empty or a /dev/... DRM render node"
        )));
    }
    Ok(trimmed.to_owned())
}

/// Screenshots and screen recording.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Shot {
    /// The folder screenshots are saved in, and watched for new ones; `~`
    /// the home.
    pub folder: String,
    /// The folder recordings are saved in.
    pub videos: String,
    /// Optional custom recorder command template with `{file}` (and optional `{geometry}`).
    /// When empty, yokoso builds an optimized hardware-accelerated command from `[shot.record]`.
    pub recorder: String,
    /// Seconds the launcher's delayed rows wait before the picture; 0 for
    /// none of those rows.
    pub delay: u32,
    /// A notification for each screenshot and recording saved.
    pub notify: bool,
    /// Hardware-accelerated recording preferences when `shot.recorder` is empty.
    pub record: Record,
}

impl Default for Shot {
    fn default() -> Self {
        Self {
            folder: "~/Pictures/Screenshots".into(),
            videos: "~/Videos/Recordings".into(),
            recorder: String::new(),
            delay: 3,
            notify: true,
            record: Record::default(),
        }
    }
}

/// The clipboard's history.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Clipboard {
    /// Whether what is copied is remembered at all.
    pub enabled: bool,
    /// The texts remembered, at most.
    pub size: usize,
    /// The longest text remembered, in bytes; a longer one is let go by.
    pub max_bytes: usize,
    /// Whether the history outlasts the shell, on disk; else it lives in
    /// memory alone.
    pub keep: bool,
}

impl Default for Clipboard {
    fn default() -> Self {
        Self {
            enabled: true,
            size: 100,
            max_bytes: 1024 * 1024,
            keep: true,
        }
    }
}

/// The OSD: what changed, a moment at the bottom of the main screen.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Osd {
    /// Screen edge for the OSD pill: `bottom` or `top`.
    pub position: Edge,
    /// Seconds it stays after the last change.
    pub duration: f32,
    /// What it doesn't show: volume, mic, output, brightness, layout,
    /// profile.
    pub hidden: Vec<String>,
}

impl Default for Osd {
    fn default() -> Self {
        Self {
            position: Edge::Bottom,
            duration: 1.5,
            hidden: Vec::new(),
        }
    }
}

/// The greeter: the login screen greetd runs.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Greeter {
    /// Who logs in when nobody has yet: after a login it is whoever did
    /// last. Empty for nobody: the name is typed.
    pub user: String,
    /// The session chosen when none has been yet, by its entry's file name
    /// or its name, as `niri`; empty for the first there is.
    pub session: String,
    /// The people of this machine in a list beside the user's name.
    pub show_users: bool,
    /// Remember the last logged-in user and session across logins.
    pub remember: bool,
    /// More directories of session entries, besides `wayland-sessions` in
    /// the data directories.
    pub session_dirs: Vec<String>,
    /// Preferred output connector or description to show the greeter on.
    pub output: String,
    /// Seconds of inactivity before fading the screen to black (`0` disables).
    pub idle: u64,
    /// Show a Reboot to UEFI Firmware button when supported by logind.
    pub firmware: bool,
    /// Show a systemd-boot entry reboot menu when supported by logind and `bootctl`.
    pub boot_entries: bool,
    /// UI scale multiplier (for kiosk compositors like cage that stay at 1x).
    pub scale: f32,
}

impl Default for Greeter {
    fn default() -> Self {
        Self {
            user: String::new(),
            session: String::new(),
            show_users: true,
            remember: true,
            session_dirs: Vec::new(),
            output: String::new(),
            idle: 120,
            firmware: false,
            boot_entries: false,
            scale: 1.0,
        }
    }
}

/// How the night light goes.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum NightMode {
    /// On while enabled.
    #[default]
    Manual,
    /// On from one time of day until another.
    Schedule,
    /// On from local sunset until sunrise (computed offline from latitude/longitude).
    Solar,
}

/// Night light: the screens warmer, by hand, by clock schedule, or by sunrise/sunset.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Night {
    /// On: by hand all the time, on a schedule within its times.
    pub enabled: bool,
    /// How warm, kelvin: 1000 the warmest, 6500 the screens as they are.
    #[serde(deserialize_with = "kelvin")]
    pub temperature: u32,
    /// `manual`, `schedule` (`from`..`until`), or `solar` (sunset..sunrise).
    pub mode: NightMode,
    /// The schedule's times of day, as "20:00" and "07:00": over midnight
    /// where the second comes first.
    #[serde(deserialize_with = "time_of_day")]
    pub from: String,
    #[serde(deserialize_with = "time_of_day")]
    pub until: String,
    /// Geographic latitude in degrees (`-90` to `90`) for `mode = "solar"`.
    #[serde(deserialize_with = "latitude")]
    pub latitude: f64,
    /// Geographic longitude in degrees (`-180` to `180`) for `mode = "solar"`.
    #[serde(deserialize_with = "longitude")]
    pub longitude: f64,
    /// Seconds a change of warmth takes; 0 for at once.
    pub fade: f32,
}

impl Default for Night {
    fn default() -> Self {
        Self {
            enabled: false,
            temperature: 4000,
            mode: NightMode::Manual,
            from: "20:00".into(),
            until: "07:00".into(),
            latitude: 0.0,
            longitude: 0.0,
            fade: 4.0,
        }
    }
}

fn latitude<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    let lat = f64::deserialize(deserializer)?;
    if !lat.is_finite() || !(-90.0..=90.0).contains(&lat) {
        return Err(serde::de::Error::custom(format!(
            "{lat} is not a latitude from -90 to 90"
        )));
    }
    Ok(lat)
}

fn longitude<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    let lon = f64::deserialize(deserializer)?;
    if !lon.is_finite() || !(-180.0..=180.0).contains(&lon) {
        return Err(serde::de::Error::custom(format!(
            "{lon} is not a longitude from -180 to 180"
        )));
    }
    Ok(lon)
}

fn kelvin<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    let kelvin = u32::deserialize(deserializer)?;
    if !(1000..=6500).contains(&kelvin) {
        return Err(serde::de::Error::custom(format!(
            "{kelvin} is not a temperature from 1000 to 6500 kelvin"
        )));
    }
    Ok(kelvin)
}

/// The lock screen, `yokoso lock`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Lock {
    /// The PAM service the password is checked by: a file of that name in
    /// /etc/pam.d. Where there is none, `login` is asked.
    pub pam_service: String,
    /// The time on it, as strftime has it; empty for the bar's.
    #[serde(deserialize_with = "strftime_or_empty")]
    pub clock_format: String,
    /// The date under the time; empty for the bar's.
    #[serde(deserialize_with = "strftime_or_empty")]
    pub date_format: String,
    /// The battery's charge in a corner, where there is a battery.
    pub show_battery: bool,
    /// Show a compact MPRIS media playback card below the password field when media is active.
    pub show_media: bool,
    /// Enable optional fingerprint unlock via `fprintd` when enrolled fingers exist.
    pub fingerprint: bool,
}

impl Default for Lock {
    fn default() -> Self {
        Self {
            pam_service: "yokoso".into(),
            clock_format: String::new(),
            date_format: String::new(),
            show_battery: true,
            show_media: false,
            fingerprint: true,
        }
    }
}

/// A time format, or none.
fn strftime_or_empty<'de, D: serde::Deserializer<'de>>(from: D) -> Result<String, D::Error> {
    let format = String::deserialize(from)?;
    if !format.is_empty() {
        crate::bar::clock::check(&format).map_err(serde::de::Error::custom)?;
    }
    Ok(format)
}

/// With no input for a while: the screens dim, the session locks, the
/// screens go off, the machine sleeps. Each after its own seconds with no
/// input, 0 for never; what keeps the screen awake, as a film playing,
/// holds them all off.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Idle {
    /// Seconds until the screens dim, a warning of what comes next.
    pub dim: u32,
    /// Seconds until the session locks.
    pub lock: u32,
    /// Seconds until the screens go off.
    pub screens_off: u32,
    /// Seconds until the machine is suspended.
    pub suspend: u32,
    /// Seconds the dimming takes to come, and how dark it gets, 0 to 1.
    #[serde(deserialize_with = "not_negative")]
    pub dim_fade: f32,
    #[serde(deserialize_with = "share")]
    pub dim_opacity: f32,
    /// What locks the session, as words: by a step here, when the system
    /// asks for it, and before the machine sleeps.
    #[serde(deserialize_with = "command")]
    pub lock_command: Vec<String>,
    /// The session locks before the machine sleeps.
    pub lock_before_sleep: bool,
    /// Hold back idle steps while a media player is playing.
    pub playing_holds: bool,
    /// Optional timeout overrides applied while discharging on battery.
    pub battery: IdleBattery,
}

/// `[idle.battery]`: timeout overrides while running on battery power.
/// Unset fields inherit the AC values from `[idle]`.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct IdleBattery {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dim: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lock: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screens_off: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suspend: Option<u32>,
}

impl Idle {
    /// Returns the effective idle config for the current power source.
    pub fn effective(&self, on_battery: bool) -> Self {
        if !on_battery {
            return self.clone();
        }
        let mut out = self.clone();
        if let Some(v) = self.battery.dim {
            out.dim = v;
        }
        if let Some(v) = self.battery.lock {
            out.lock = v;
        }
        if let Some(v) = self.battery.screens_off {
            out.screens_off = v;
        }
        if let Some(v) = self.battery.suspend {
            out.suspend = v;
        }
        out
    }
}

impl Default for Idle {
    fn default() -> Self {
        Self {
            dim: 240,
            lock: 300,
            screens_off: 330,
            suspend: 0,
            dim_fade: 3.0,
            dim_opacity: 0.7,
            lock_command: vec!["yokoso".into(), "lock".into()],
            lock_before_sleep: true,
            playing_holds: true,
            battery: IdleBattery::default(),
        }
    }
}

fn not_negative<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<f32, D::Error> {
    let seconds = f32::deserialize(deserializer)?;
    if !(seconds >= 0.0 && seconds.is_finite()) {
        return Err(serde::de::Error::custom(format!("{seconds} is not a time: 0 or more")));
    }
    Ok(seconds)
}

fn share<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<f32, D::Error> {
    let share = f32::deserialize(deserializer)?;
    if !(0.0..=1.0).contains(&share) {
        return Err(serde::de::Error::custom(format!("{share} is not between 0 and 1")));
    }
    Ok(share)
}

fn command<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
    let words = Vec::<String>::deserialize(deserializer)?;
    if words.first().is_none_or(String::is_empty) {
        return Err(serde::de::Error::custom("a command needs a program: its first word"));
    }
    Ok(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir_with(test: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("yokoso-config-{}-{test}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, source) in files {
            std::fs::write(dir.join(name), source).unwrap();
        }
        dir
    }

    #[test]
    fn a_named_screen_layout_beats_the_star() {
        let named = BarLayout {
            screen: "HDMI-A-1".into(),
            left: vec![Module::Clock],
            ..BarLayout::default()
        };
        let any = BarLayout {
            screen: "*".into(),
            right: vec![Module::Battery],
            ..BarLayout::default()
        };
        let layouts = [named, any];
        assert_eq!(
            bar_layout(&layouts, "HDMI-A-1", "Dell").map(|layout| layout.left.as_slice()),
            Some([Module::Clock].as_slice())
        );
        assert_eq!(
            bar_layout(&layouts, "eDP-1", "Built-in").map(|layout| layout.right.as_slice()),
            Some([Module::Battery].as_slice())
        );
        assert!(bar_layout(&layouts, "eDP-1", "HDMI-A-1 panel").is_some_and(|layout| layout.screen == "HDMI-A-1"));
        assert!(bar_layout(&[], "eDP-1", "").is_none());
    }

    #[test]
    fn no_files_is_the_defaults() {
        let dir = dir_with("none", &[]);
        assert_eq!(load(&dir).unwrap(), Config::default());
    }

    #[test]
    fn overrides_lie_over_the_config_key_by_key() {
        let dir = dir_with(
            "over",
            &[
                ("config.toml", "[probe]\naccent = \"#ff0000\"\nradius = 4\n"),
                ("overrides.toml", "[probe]\nradius = 12\n"),
            ],
        );
        let config = load(&dir).unwrap();
        assert_eq!(config.probe.accent, Color::hex("#ff0000").unwrap());
        assert_eq!(config.probe.radius, 12.0);
    }

    #[test]
    fn the_bar_takes_its_parts_by_name_and_names_one_it_does_not_know() {
        let dir = dir_with(
            "bar",
            &[(
                "config.toml",
                "[bar]\nposition = \"bottom\"\nleft = [\"clock\"]\n[bar.clock]\nformat = \"%H:%M:%S\"\n",
            )],
        );
        let bar = load(&dir).unwrap().bar;
        assert_eq!(bar.position, Edge::Bottom);
        assert_eq!(bar.left, vec![Module::Clock]);
        assert_eq!(bar.clock.format, "%H:%M:%S");
        assert_eq!(bar.right, Bar::default().right, "the rest stays as it was");
        let dir = dir_with("bar-typo", &[("config.toml", "[bar]\nright = [\"clok\"]\n")]);
        assert!(load(&dir).unwrap_err().contains("clok"));
        let dir = dir_with("bar-format", &[("config.toml", "[bar.clock]\nformat = \"%H:%Q\"\n")]);
        assert!(load(&dir).unwrap_err().contains("strftime"));
    }

    #[test]
    fn label_mode_accepts_booleans_and_strings() {
        let parsed: Config = toml::from_str(
            r#"
            [bar.battery]
            label = false
            [bar.sound]
            label = "hover"
            [bar.network]
            label = true
            "#,
        )
        .unwrap();
        assert_eq!(parsed.bar.battery.label, LabelMode::Never);
        assert_eq!(parsed.bar.sound.label, LabelMode::Hover);
        assert_eq!(parsed.bar.network.label, LabelMode::Always);
        assert!(LabelMode::Hover.show(true));
        assert!(!LabelMode::Hover.show(false));
        assert!(toml::from_str::<Config>("[bar.sound]\nlabel = \"maybe\"\n").is_err());
    }

    #[test]
    fn no_look_nor_motion_and_no_scheme_is_the_theme_chosen_live() {
        assert_eq!(Config::default().theme_with(None), Theme::default());
    }

    #[test]
    fn a_scheme_gives_the_colors_and_its_base09_or_the_slot_asked_for_the_accent() {
        let base: [Color; 16] =
            std::array::from_fn(|slot| Color::hex(&format!("#{:02x}{:02x}{:02x}", slot * 16, slot * 8, 40)).unwrap());
        let mut config = Config::default();
        let theme = config.theme_with(Some(base));
        assert_eq!((theme.colors.surface, theme.palette.seed), (base[0], base[9]));
        assert!(theme.palette.dark, "its background darker than its text");
        config.look.accent = Accent::parse("base0D");
        assert_eq!(config.theme_with(Some(base)).palette.seed, base[0xD]);
        config.look.accent = Accent::parse("#123456");
        assert_eq!(
            config.theme_with(Some(base)).palette.seed,
            Color::hex("#123456").unwrap()
        );
        // Material's asked for: no scheme, whatever there is.
        config.look.palette = Source::Material;
        assert_eq!(config.theme().palette.base16, None);
        assert_eq!(Accent::parse("base10"), None);
        assert_eq!(Accent::parse("BASE0f"), Some(Accent::Slot(15)));
        assert_eq!(Accent::Slot(9).word(), "base09");
    }

    #[test]
    fn the_look_and_motion_make_the_theme_and_a_bad_speed_is_named() {
        let dir = dir_with(
            "look",
            &[(
                "config.toml",
                "[look]\ntheme = \"light\"\naccent = \"#3366ff\"\n[motion]\npreset = \"calm\"\nspeed = 2\nmode = \"reduced\"\n",
            )],
        );
        let theme = load(&dir).unwrap().theme_with(None);
        assert!(!theme.palette.dark);
        assert_eq!(theme.palette.seed, Color::hex("#3366ff").unwrap());
        assert_eq!(theme.motion.global, Preset::Calm.params());
        assert_eq!((theme.motion.speed, theme.motion.mode), (2.0, Mode::Reduced));
        assert_eq!(theme.motion.parts, Motion::default().parts, "the parts keep their own");
        let dir = dir_with("speed", &[("config.toml", "[motion]\nspeed = 9\n")]);
        assert!(load(&dir).unwrap_err().contains("speed 9"));
        let dir = dir_with("preset", &[("config.toml", "[motion]\npreset = \"wobbly\"\n")]);
        assert!(load(&dir).unwrap_err().contains("wobbly"));
    }

    #[test]
    fn the_launchers_modes_are_read_and_a_bad_one_is_named() {
        let dir = dir_with(
            "modes",
            &[(
                "config.toml",
                "[[launcher.modes]]\nname = \"todo\"\nlist = \"cat todo.txt\"\n\n[[launcher.modes]]\nname = \"notes\"\nlist = \"notes list \\\"$1\\\"\"\nrun = \"notes open \\\"$1\\\"\"\nlive = true\nicon = \"file\"\n",
            )],
        );
        let modes = load(&dir).unwrap().launcher.modes;
        assert_eq!(modes.len(), 2);
        assert_eq!(
            modes[0],
            Custom {
                name: "todo".into(),
                list: "cat todo.txt".into(),
                ..Custom::default()
            }
        );
        assert_eq!(modes[1].run, "notes open \"$1\"");
        assert!(modes[1].live);
        assert_eq!(modes[1].icon, "file");
        let bad = |test: &str, mode: &str| {
            let source = format!("[[launcher.modes]]\n{mode}\n");
            let dir = dir_with(test, &[("config.toml", source.as_str())]);
            load(&dir).unwrap_err()
        };
        assert!(bad("modes-name", "name = \"To Do\"\nlist = \"true\"").contains("To Do"));
        assert!(bad("modes-own", "name = \"calc\"\nlist = \"true\"").contains("already"));
        assert!(bad("modes-none", "list = \"true\"").contains("no name"));
        assert!(bad("modes-list", "name = \"todo\"").contains("lists nothing"));
        assert!(bad("modes-key", "name = \"todo\"\nlist = \"true\"\nlife = true").contains("life"));
    }

    #[test]
    fn a_broken_file_says_where() {
        let dir = dir_with("broken", &[("config.toml", "[probe]\nradius = = 4\n")]);
        let error = load(&dir).unwrap_err();
        assert!(error.contains("config.toml:2:"), "{error}");
    }

    #[test]
    fn a_typo_and_a_bad_color_are_named() {
        let dir = dir_with("typo", &[("config.toml", "[probe]\nradios = 4\n")]);
        assert!(load(&dir).unwrap_err().contains("radios"));
        let dir = dir_with("color", &[("config.toml", "[probe]\naccent = \"red\"\n")]);
        assert!(load(&dir).unwrap_err().contains("not a color"));
    }

    #[test]
    fn docs_config_covers_every_key_and_names_no_other() {
        use std::collections::BTreeSet;

        fn collect(prefix: &str, value: &toml::Value, out: &mut BTreeSet<String>) {
            match value {
                toml::Value::Table(table) => {
                    for (key, child) in table {
                        let path = if prefix.is_empty() {
                            key.clone()
                        } else {
                            format!("{prefix}.{key}")
                        };
                        collect(&path, child, out);
                    }
                }
                toml::Value::Array(items) if matches!(items.first(), Some(toml::Value::Table(_))) => {
                    collect(prefix, &items[0], out);
                }
                _ => {
                    out.insert(prefix.to_owned());
                }
            }
        }

        let mut full = Config::default();
        full.look.accent = Some(Accent::Slot(9));
        full.bar.weather.latitude = Some(0.0);
        full.bar.weather.longitude = Some(0.0);
        full.idle.battery = IdleBattery {
            dim: Some(0),
            lock: Some(0),
            screens_off: Some(0),
            suspend: Some(0),
        };
        full.notifications.rules.push(Rule::default());
        full.launcher.modes.push(Custom::default());
        full.bar.scripts.push(BarScript::default());
        full.bar.layout.push(BarLayout::default());
        full.control.custom.push(CustomTile::default());
        full.wallpaper.outputs.insert(
            "<screen>".into(),
            crate::wallpaper::Screen {
                path: Some(String::new()),
                fit: Some(crate::wallpaper::Fit::Cover),
            },
        );
        let value = toml::Value::try_from(&full).expect("config serializes to toml");
        let mut actual = BTreeSet::new();
        collect("", &value, &mut actual);

        let docs_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/config.md");
        let docs = std::fs::read_to_string(&docs_path).expect("docs/config.md exists");
        let mut documented = BTreeSet::new();
        for line in docs.lines() {
            let trimmed = line.trim();
            let Some(rest) = trimmed.strip_prefix('|') else {
                continue;
            };
            let Some(cell) = rest.split('|').next().map(str::trim) else {
                continue;
            };
            if let Some(key) = cell.strip_prefix('`').and_then(|s| s.strip_suffix('`'))
                && key.contains('.')
            {
                documented.insert(key.to_owned());
            }
        }

        let missing: Vec<&String> = actual.difference(&documented).collect();
        let extra: Vec<&String> = documented.difference(&actual).collect();
        assert!(
            missing.is_empty() && extra.is_empty(),
            "docs/config.md mismatch:\n  missing: {missing:?}\n  extra: {extra:?}"
        );
    }
}
