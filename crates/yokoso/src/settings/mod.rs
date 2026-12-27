//! The settings window: a process of its own, `yokoso settings [page]`, that
//! changes the shell through `overrides.toml` only. A second call finds the
//! first on its socket: it turns to the page asked for and is raised.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use yokoso_ui::{
    Color, Rect,
    app::{Blur, Frame, FrameTime, Output, Shell, Spec, Ui, View, WindowSpec},
    el::{Align, ButtonStyle, CardStyle, Edges, El, Ink, Size, Type, tree::Tree},
    input::Input,
    text::Text,
    theme::Theme,
};

use crate::config;

use store::{Key, Store};

mod bar_page;
mod clipboard_page;
mod control_page;
mod export;
mod greeter_page;
mod launcher_page;
mod lock_page;
mod session_page;
mod shot_page;
pub(crate) mod store;
mod wallpaper_page;

/// The app id it goes by, and finds itself by in niri.
pub const APP_ID: &str = "yokoso-settings";
/// Its socket's name, beside the shell's.
pub const SOCKET: &str = "yokoso-settings";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Page {
    #[default]
    Look,
    Bar,
    Wallpaper,
    Launcher,
    Control,
    Notifications,
    Osd,
    Clipboard,
    Screenshots,
    Lock,
    Session,
    Greeter,
    About,
}

impl Page {
    pub const ALL: [Page; 13] = [
        Page::Look,
        Page::Bar,
        Page::Wallpaper,
        Page::Launcher,
        Page::Control,
        Page::Notifications,
        Page::Osd,
        Page::Clipboard,
        Page::Screenshots,
        Page::Lock,
        Page::Session,
        Page::Greeter,
        Page::About,
    ];

    /// Grouped navigation sections shown in the sidebar (About lives in the
    /// sticky export footer below them).
    const GROUPS: [(crate::lang::Phrase, &'static [Page]); 3] = [
        (
            crate::lang::Phrase::Appearance,
            &[Page::Look, Page::Bar, Page::Wallpaper],
        ),
        (
            crate::lang::Phrase::Shell,
            &[
                Page::Launcher,
                Page::Control,
                Page::Notifications,
                Page::Osd,
                Page::Clipboard,
                Page::Screenshots,
            ],
        ),
        (crate::lang::Phrase::System, &[Page::Lock, Page::Session, Page::Greeter]),
    ];

    fn name(self) -> &'static str {
        use crate::lang::{Phrase, t};
        t(match self {
            Page::Look => Phrase::LookMotion,
            Page::Bar => Phrase::Bar,
            Page::Wallpaper => Phrase::Wallpaper,
            Page::Launcher => Phrase::Launcher,
            Page::Control => Phrase::ControlCenter,
            Page::Notifications => Phrase::Notifications,
            Page::Osd => Phrase::Osd,
            Page::Clipboard => Phrase::Clipboard,
            Page::Screenshots => Phrase::Screenshots,
            Page::Lock => Phrase::LockIdle,
            Page::Session => Phrase::SessionPage,
            Page::Greeter => Phrase::Greeter,
            Page::About => Phrase::ExportAbout,
        })
    }

    fn icon(self) -> &'static str {
        match self {
            Page::Look => "palette",
            Page::Bar => "bar",
            Page::Wallpaper => "screen",
            Page::Launcher => "apps",
            Page::Control => "tune",
            Page::Notifications => "bell",
            Page::Osd => "volume",
            Page::Clipboard => "clipboard",
            Page::Screenshots => "camera",
            Page::Lock => "lock",
            Page::Session => "shield",
            Page::Greeter => "power",
            Page::About => "info",
        }
    }

    /// What it holds, a line under its name.
    fn about(self) -> &'static str {
        crate::lang::help(match self {
            Page::Look => "Theme, accent, glass blur, typography, motion, and UI sounds.",
            Page::Bar => "Position, style, modules, workspaces, clock, tray, and wheel actions.",
            Page::Wallpaper => "Background image, fit mode, slideshow folder, and overview backdrop.",
            Page::Launcher => "Terminal prefix, web search URL, default currency, and custom slash-modes.",
            Page::Control => "Quick-toggle tiles, panel width, and night light schedule.",
            Page::Notifications => "Toast position, timeouts, quiet hours, history, and per-app rules.",
            Page::Osd => "Edge, duration, and which system changes show an on-screen pill.",
            Page::Clipboard => "Text and image clipboard history size and persistence.",
            Page::Screenshots => "Folders, delayed capture, hardware-accelerated recording, and audio options.",
            Page::Lock => "Idle dim/lock/suspend timers and lock screen appearance.",
            Page::Session => "Session menu confirmation, visible actions, and polkit authentication agent.",
            Page::Greeter => "Login screen defaults, monitor pinning, idle fade, UEFI, and boot entries.",
            Page::About => "Live Nix / TOML export of overrides.toml, reset controls, and paths.",
        })
    }

    /// Top-level TOML sections owned by this page (used to mark pages with overrides).
    fn sections(self) -> &'static [&'static str] {
        match self {
            Page::Look => &["look", "motion", "sounds"],
            Page::Bar => &["bar"],
            Page::Wallpaper => &["wallpaper"],
            Page::Launcher => &["launcher"],
            Page::Control => &["control", "night", "game"],
            Page::Notifications => &["notifications"],
            Page::Osd => &["osd"],
            Page::Clipboard => &["clipboard"],
            Page::Screenshots => &["shot"],
            Page::Lock => &["lock", "idle"],
            Page::Session => &["session", "polkit"],
            Page::Greeter => &["greeter"],
            Page::About => &[],
        }
    }

    /// As the command line and the state file spell it.
    pub fn word(self) -> &'static str {
        match self {
            Page::Look => "look",
            Page::Bar => "bar",
            Page::Wallpaper => "wallpaper",
            Page::Launcher => "launcher",
            Page::Control => "control",
            Page::Notifications => "notifications",
            Page::Osd => "osd",
            Page::Clipboard => "clipboard",
            Page::Screenshots => "screenshots",
            Page::Lock => "lock",
            Page::Session => "session",
            Page::Greeter => "greeter",
            Page::About => "about",
        }
    }

    /// The page `word` names, or begins to: "notif" will do.
    pub fn named(word: &str) -> Option<Page> {
        let word = word.to_lowercase();
        Page::ALL
            .into_iter()
            .find(|page| !word.is_empty() && page.word().starts_with(&word))
    }
}

/// What the window keeps between runs: its last page and size.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub page: Page,
    pub size: (u32, u32),
}

impl Default for Kept {
    fn default() -> Self {
        Self {
            page: Page::default(),
            size: (900, 640),
        }
    }
}

impl Kept {
    /// `$XDG_STATE_HOME/yokoso/settings-window.json`.
    pub fn path() -> PathBuf {
        crate::notes::Store::path().with_file_name("settings-window.json")
    }

    pub fn read() -> Self {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    fn write(&self) {
        let path = Self::path();
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&path, serde_json::to_string(self).unwrap_or_default()));
        if let Err(error) = written {
            tracing::warn!(%error, path = %path.display(), "the window's state not kept");
        }
    }
}

#[derive(Clone, Debug)]
pub enum Msg {
    Page(Page),
    /// A setting to a value.
    Set(Key, toml::Value),
    /// A setting back to the config's.
    Reset(Key),
    /// Settings of one row back to the config's.
    ResetKeys(Vec<Key>),
    /// All overrides belonging to a single settings page back to config.toml.
    ResetPage(Page),
    /// Everything back to the config: asked first, done on the second press.
    ResetAll,
    /// Apply a curated look/bar style preset.
    LookPreset(&'static str),
    /// Play a sample notification sound at the current configured volume.
    TrySound,
    /// The accent's field, as typed.
    Accent(String),
    /// A kind of OSD shown, or hidden.
    Show(&'static str, bool),
    /// A pill from the shell, to see.
    TryOsd,
    /// A field typed in that is written only when it is right: a time, a
    /// command. By its key and, for a rule's, its place.
    Typed(Key, Option<usize>, String),
    /// Focus moved off a typed field: what can't be written goes back to
    /// what is in force.
    TypedLeft(Key, Option<usize>),
    /// Quiet hours on, from ten at night to seven, or off.
    Quiet(bool),
    /// The quiet stretch of the day, in minutes from midnight.
    QuietDay(u32, u32),
    /// A rule's app or words, as typed.
    RuleApp(usize, String),
    RuleText(usize, String),
    /// A rule's action, by its place in `ACTS`.
    RuleAct(usize, usize),
    /// A rule up (-1) or down (1).
    RuleMove(usize, i32),
    RuleDelete(usize),
    RuleAdd,
    /// A notification as if from the app of a rule, with its words; or
    /// from no app in particular.
    TryNote(Option<usize>),
    /// What a click runs, shown or put away.
    Advanced,
    /// A screen the bar is on, or not, by its description.
    Screen(String, bool),
    /// A part dropped in a place (0 start, 1 middle, 2 end), at a place
    /// among the others there.
    ModuleDrop(crate::config::Module, usize, usize),
    /// A part dragged over a place, where it would go there, or off it:
    /// laid out there meanwhile, the others making room.
    ModuleOver(crate::config::Module, usize, Option<usize>),
    /// A part moved by the arrows: across to the next place, or up and
    /// down in its own; by place and part.
    ModuleShift(usize, usize, i32, i32),
    ModuleRemove(usize, usize),
    /// A part on the bar, at the end of a place.
    ModuleAdd(usize, crate::config::Module),
    /// What is changed here to the clipboard: as Nix, or as TOML.
    Copy(bool),
    /// What is searched for, as typed.
    Search(String),
    /// Return in the search: to the first found.
    SearchGo,
    /// To a setting found: its page, the setting brought into view and marked.
    Goto(Page, Key),
    /// A VPN name to add, as typed; added; one removed.
    VpnNew(String),
    VpnAdd,
    VpnRemove(usize),
    /// Per-monitor wallpaper override controls.
    WallOutputNew(String),
    WallOutputAdd(Option<String>),
    WallOutputRemove(String),
    WallOutputPath(String, String),
    WallOutputFit(String, usize),
    /// Custom bar script module controls.
    ScriptAdd,
    ScriptRemove(usize),
    ScriptField(usize, &'static str, String),
    ScriptSection(usize, usize),
    /// Custom control center tile controls.
    CustomTileAdd,
    CustomTileRemove(usize),
    CustomTileField(usize, &'static str, String),
    /// Custom launcher slash-mode controls.
    ModeAdd,
    ModeRemove(usize),
    ModeField(usize, &'static str, String),
    ModeLive(usize, bool),
    /// A tile dropped in the panel's order, at a place among the others.
    TileDrop(usize, usize),
    /// A tile dragged over an order, where it would go there, or off it:
    /// laid out there meanwhile, the others making room.
    TileOver(usize, Option<usize>),
    /// A tile moved by the arrows, up (-1) or down (1).
    TileShift(usize, i32),
    TileRemove(usize),
    /// A tile added to the panel's end, by its place in `KINDS`.
    TileAdd(usize),
    /// The night light's stretch of the day, in minutes from midnight.
    NightDay(u32, u32),
    /// The night light for a moment, from the shell.
    TryNight,
    /// Lock the session now.
    LockNow,
    /// What checks the lock screen's passwords shows, or is put away.
    LockMore,
    /// Toggle a session action in `session.actions`.
    SessionActionToggle(crate::config::SessionAction),
    /// Switch the live export preview between Nix (`true`) and TOML (`false`).
    PreviewNix(bool),
    /// Show or hide the installed font family browser under `look.font`.
    FontPicker,
    /// Pick an installed font family (empty string resets to system default).
    PickFont(String),
}

const PALETTE: Key = &["look", "palette"];
const THEME: Key = &["look", "theme"];
const DENSITY: Key = &["look", "density"];
const LANG: Key = &["look", "lang"];
pub const LOOK_FONT: Key = &["look", "font"];
const LOOK_FONT_SIZE: Key = &["look", "font_size"];
const LOOK_SCALE: Key = &["look", "scale"];
const LOOK_RADIUS: Key = &["look", "radius"];
const LOOK_OPACITY: Key = &["look", "opacity"];
const LOOK_BLUR: Key = &["look", "blur"];
const LOOK_TOAST_BLUR: Key = &["look", "toast_blur"];
const LOOK_BAR_BLUR: Key = &["look", "bar_blur"];
const LOOK_SETTINGS_BLUR: Key = &["look", "settings_blur"];
const LOOK_REAL_BLUR: Key = &["look", "real_blur"];
const LOOK_SYNC_NIRI: Key = &["look", "sync_niri_colors"];
pub const LOOK_PALETTE_HOOK: Key = &["look", "on_palette_change"];
const ACCENT: Key = &["look", "accent"];
const PRESET: Key = &["motion", "preset"];
const SPEED: Key = &["motion", "speed"];
const MODE: Key = &["motion", "mode"];
const SOUNDS_ENABLED: Key = &["sounds", "enabled"];
const SOUNDS_VOLUME: Key = &["sounds", "volume"];
const OSD_POSITION: Key = &["osd", "position"];
const OSD_DURATION: Key = &["osd", "duration"];
const OSD_HIDDEN: Key = &["osd", "hidden"];
const NOTIFICATIONS_POSITION: Key = &["notifications", "position"];
const VISIBLE: Key = &["notifications", "visible"];
const TIMEOUT: Key = &["notifications", "timeout"];
const TIMEOUT_LOW: Key = &["notifications", "timeout_low"];
const TIMEOUT_CRITICAL: Key = &["notifications", "timeout_critical"];
const FULLSCREEN: Key = &["notifications", "over_fullscreen"];
const HISTORY: Key = &["notifications", "history"];
const QUIET_FROM: Key = &["notifications", "quiet_from"];
const QUIET_UNTIL: Key = &["notifications", "quiet_until"];
const QUIET_SHARING: Key = &["notifications", "quiet_sharing"];
const LOW_BATTERY: Key = &["notifications", "low_battery"];
const RULES: Key = &["notifications", "rules"];

/// What a rule does, by the config's word and a name.
const ACTS: [(&str, &str); 4] = [
    ("hide", "Hide it"),
    ("quiet", "Keep it quiet"),
    ("through", "Show it, even quiet"),
    ("run", "Run a command"),
];

/// What the OSD can show, by the config's word and a name.
const OSD_KINDS: [(&str, &str); 6] = [
    ("volume", "Volume"),
    ("mic", "Microphone"),
    ("output", "Sound output"),
    ("brightness", "Brightness"),
    ("layout", "Keyboard layout"),
    ("profile", "Power profile"),
];

/// Accents to pick from at once, by name; any other is typed.
const ACCENTS: [(&str, &str); 6] = [
    ("Peach", "#f3a17a"),
    ("Rose", "#f06292"),
    ("Violet", "#9575cd"),
    ("Blue", "#64b5f6"),
    ("Teal", "#4db6ac"),
    ("Green", "#81c784"),
];

/// A setting as a search sees it.
#[derive(Clone, Debug)]
struct Found {
    page: Page,
    key: Key,
    name: String,
    about: String,
}

/// A setting, for the launcher to find: its page's word and name, its key,
/// its name and its line.
#[derive(Clone, Debug, PartialEq)]
pub struct Setting {
    pub page: &'static str,
    pub page_name: &'static str,
    pub key: String,
    pub name: String,
    pub about: String,
}

/// Every setting there is, with the config in `dir`, as the window's own
/// search finds them.
pub fn all(dir: PathBuf) -> Vec<Setting> {
    let settings = Settings::new(dir, None);
    settings.index_all();
    let index = settings.index.borrow();
    index
        .iter()
        .map(|found| Setting {
            page: found.page.word(),
            page_name: found.page.name(),
            key: found.key.join("."),
            name: found.name.clone(),
            about: found.about.clone(),
        })
        .collect()
}

pub struct Settings {
    store: Store,
    /// What the last change could not be, said until the next one.
    problem: Option<String>,
    /// Reset all was pressed once: the next press does it.
    confirming: bool,
    /// The accent's field while it is typed in.
    accent: Option<String>,
    /// Fields while they are typed in, by key, and place for a rule's:
    /// what they hold may not be written yet.
    typed: std::collections::HashMap<(Key, Option<usize>), String>,
    theme: Theme,
    tree: Tree<Msg>,
    /// The description is to be built anew before the next layout.
    stale: bool,
    kept: Kept,
    /// Too narrow for the pages' names: their icons alone.
    narrow: bool,
    /// Too narrow for controls beside their names: below them.
    stacked: bool,
    /// What a click runs shows.
    advanced: bool,
    /// A part being dragged, and where it would go now: the place and its
    /// spot there.
    parts_over: Option<(crate::config::Module, usize, usize)>,
    /// A tile being dragged, and where it would go now: the tile and its
    /// spot there.
    tiles_over: Option<(usize, usize)>,
    /// What checks the lock screen's passwords shows.
    lock_more: bool,
    /// For the clipboard, once the input that asked for it is done.
    copy: Option<String>,
    /// What was copied last: as Nix, or as TOML.
    copied: Option<bool>,
    /// Whether the live export preview shows Nix (`true`) or TOML (`false`).
    preview_nix: bool,
    /// Whether the installed font browser under `look.font` is expanded.
    font_picker: bool,
    /// What is searched for: while there is any, what is found shows.
    query: String,
    /// The setting gone to from a search: marked until the next change.
    marked: Option<Key>,
    /// To be brought into view once laid out.
    reveal: Option<Key>,
    /// A group just opened, to be brought into view once it is laid out.
    reveal_group: Option<&'static str>,
    /// Brought into view at the last layout: a frame is wanted to move.
    revealing: bool,
    /// While pages are built to search them: the page, and what they hold.
    indexing: std::cell::Cell<Option<Page>>,
    index: std::cell::RefCell<Vec<Found>>,
    /// A VPN name to add, as typed.
    vpn_new: String,
    /// Per-monitor wallpaper override drafts.
    wall_output_new: String,
    wall_output_paths: std::collections::HashMap<String, String>,
    /// Draft fields for custom launcher modes so invalid edits never overwrite overrides.toml.
    mode_name_drafts: std::collections::HashMap<usize, String>,
    mode_list_drafts: std::collections::HashMap<usize, String>,
    /// The screens there are, as the app last told; new ones build the
    /// page anew.
    outputs: std::cell::RefCell<Vec<Output>>,
    outputs_new: std::cell::Cell<bool>,
}

/// Narrower than this, logical pixels, the pages show by their icons.
const NARROW: f32 = 640.0;
/// Narrower than this, a setting's control goes below its name.
const STACKED: f32 = 860.0;

/// A time of day as the config takes it, "23:00", or none.
fn time_ok(text: &str) -> bool {
    text.is_empty() || chrono::NaiveTime::parse_from_str(text, "%H:%M").is_ok()
}

/// A word the config takes, as it writes it: "dark".
fn word<T: Serialize>(value: &T) -> String {
    toml::Value::try_from(value)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// A color as the config writes it.
fn hex(color: Color) -> String {
    let [r, g, b, _] = color.0.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Installed font families reported by `fc-list : family`, sorted and
/// deduplicated once on first demand.
fn installed_fonts() -> &'static [String] {
    static FONTS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    FONTS.get_or_init(|| {
        let Ok(out) = std::process::Command::new("fc-list")
            .args([":", "family"])
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
        else {
            return Vec::new();
        };
        if !out.status.success() {
            return Vec::new();
        }
        let mut seen = std::collections::HashSet::new();
        let mut list = Vec::new();
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            for part in line.split(',') {
                let name = part.trim();
                if !name.is_empty() && seen.insert(name.to_lowercase()) {
                    list.push(name.to_owned());
                }
            }
        }
        list.sort_by_key(|name| name.to_lowercase());
        list
    })
}

impl Settings {
    pub fn new(dir: PathBuf, page: Option<Page>) -> Self {
        let mut kept = Kept::read();
        if let Some(page) = page {
            kept.page = page;
        }
        let store = Store::open(dir);
        Self {
            theme: store.config.theme(),
            store,
            problem: None,
            confirming: false,
            accent: None,
            typed: std::collections::HashMap::new(),
            tree: Tree::default(),
            stale: true,
            narrow: kept.size.0 < NARROW as u32,
            stacked: kept.size.0 < STACKED as u32,
            advanced: false,
            parts_over: None,
            tiles_over: None,
            lock_more: false,
            copy: None,
            copied: None,
            preview_nix: true,
            font_picker: false,
            query: String::new(),
            marked: None,
            reveal: None,
            reveal_group: None,
            revealing: false,
            indexing: std::cell::Cell::new(None),
            index: std::cell::RefCell::new(Vec::new()),
            vpn_new: String::new(),
            wall_output_new: String::new(),
            wall_output_paths: std::collections::HashMap::new(),
            mode_name_drafts: std::collections::HashMap::new(),
            mode_list_drafts: std::collections::HashMap::new(),
            outputs: std::cell::RefCell::new(Vec::new()),
            outputs_new: std::cell::Cell::new(false),
            kept,
        }
    }

    fn apply(&mut self, message: Msg) {
        let was = (self.store.config.look.clone(), self.store.config.motion.clone());
        if !matches!(message, Msg::ResetAll) {
            self.confirming = false;
        }
        if !matches!(message, Msg::Goto(..) | Msg::SearchGo) {
            self.marked = None;
        }
        if !matches!(message, Msg::Copy(_)) {
            self.copied = None;
        }
        match message {
            Msg::Page(page) => {
                self.kept.page = page;
                self.kept.write();
            }
            Msg::Set(key, value) => self.problem = self.store.set(key, value).err(),
            Msg::Reset(key) => {
                self.problem = self.store.reset(key).err();
                self.typed.retain(|(typed, _), _| *typed != key);
                if key == ACCENT {
                    self.accent = None;
                }
            }
            Msg::ResetKeys(keys) => {
                for key in keys {
                    self.apply(Msg::Reset(key));
                }
                return;
            }
            Msg::ResetPage(page) => {
                let sections = page.sections();
                self.problem = self.store.reset_sections(sections).err();
                self.typed
                    .retain(|(typed, _), _| !typed.first().is_some_and(|s| sections.contains(s)));
                if sections.contains(&"look") {
                    self.accent = None;
                }
                if sections.contains(&"wallpaper") {
                    self.wall_output_paths.clear();
                }
                if sections.contains(&"launcher") {
                    self.mode_name_drafts.clear();
                    self.mode_list_drafts.clear();
                }
            }
            Msg::LookPreset(name) => self.apply_look_preset(name),
            Msg::TrySound => {
                let mut sounds = self.store.config.sounds.clone();
                sounds.enabled = true;
                crate::sfx::play(&sounds, crate::sfx::Cue::Notification);
            }
            Msg::ResetAll if self.confirming => {
                self.problem = self.store.reset_all().err();
                self.typed.clear();
                self.wall_output_paths.clear();
                self.mode_name_drafts.clear();
                self.mode_list_drafts.clear();
                self.confirming = false;
                self.accent = None;
            }
            Msg::ResetAll => self.confirming = true,
            Msg::Show(kind, shown) => {
                let hidden = &self.store.config.osd.hidden;
                let now: Vec<toml::Value> = OSD_KINDS
                    .iter()
                    .map(|(word, _)| *word)
                    .filter(|word| {
                        if *word == kind {
                            !shown
                        } else {
                            hidden.iter().any(|h| h == word)
                        }
                    })
                    .map(|word| toml::Value::String(word.into()))
                    .collect();
                self.problem = self.store.set(OSD_HIDDEN, toml::Value::Array(now)).err();
            }
            Msg::TryOsd => {
                self.problem = match crate::ipc::ask("yokoso", &["osd".into(), "try".into()]) {
                    Ok(_) => None,
                    Err(Some(error)) => Some(format!("No pill: {error}")),
                    Err(None) => Some("No pill: the shell is not running".into()),
                };
            }
            Msg::Copy(as_nix) => {
                let over = self.store.over();
                self.copy = Some(if as_nix { export::nix(over) } else { export::toml(over) });
                self.copied = Some(as_nix);
            }
            Msg::Search(text) => self.query = text,
            Msg::SearchGo => {
                if let Some(found) = self.found().first() {
                    self.apply(Msg::Goto(found.page, found.key));
                    return;
                }
            }
            Msg::Goto(page, key) => {
                self.query.clear();
                self.kept.page = page;
                self.kept.write();
                self.marked = Some(key);
                self.reveal = Some(key);
                if bar_page::ON_CLICK.iter().any(|(click, _)| *click == key) {
                    self.advanced = true;
                }
            }
            Msg::Typed(key, place, text) => self.take_typed(key, place, text),
            Msg::TypedLeft(key, place) => {
                let wrong = self
                    .typed
                    .get(&(key, place))
                    .is_some_and(|text| bar_page::typed_value(&self.store, key, place, text).is_none());
                if wrong {
                    self.typed.remove(&(key, place));
                }
            }
            Msg::Quiet(on) => {
                let (from, until) = if on { ("22:00", "07:00") } else { ("", "") };
                self.set_quiet(from, until);
            }
            Msg::QuietDay(from, until) => {
                let word = |minutes: u32| format!("{:02}:{:02}", minutes / 60, minutes % 60);
                self.set_quiet(&word(from), &word(until));
            }
            Msg::Advanced => {
                self.advanced = !self.advanced;
                // Opened, it comes into view as it unfolds: no scrolling after it.
                if self.advanced {
                    self.reveal_group = Some("advanced-open");
                }
            }
            Msg::Screen(screen, on) => self.set_screen(screen, on),
            Msg::ModuleDrop(module, to, place) => {
                self.parts_over = None;
                self.change_modules(|places| bar_page::over(places, module, to, place));
            }
            Msg::ModuleOver(module, to, Some(place)) => self.parts_over = Some((module, to, place)),
            Msg::ModuleOver(_, from, None) => {
                if self.parts_over.is_some_and(|(_, over, _)| over == from) {
                    self.parts_over = None;
                }
            }
            Msg::ModuleShift(section, at, dx, dy) => self.change_modules(|places| {
                if at >= places[section].len() {
                    return;
                }
                if dx != 0 {
                    // To the place beside, as far in as it was.
                    let to = section as i32 + dx;
                    if (0..3).contains(&to) {
                        let module = places[section].remove(at);
                        let parts = &mut places[to as usize];
                        parts.insert(at.min(parts.len()), module);
                    }
                } else {
                    let to = at as i32 + dy;
                    if to >= 0 && (to as usize) < places[section].len() {
                        places[section].swap(at, to as usize);
                    }
                }
            }),
            Msg::ModuleRemove(section, at) => self.change_modules(|places| {
                if at < places[section].len() {
                    places[section].remove(at);
                }
            }),
            Msg::ModuleAdd(section, module) => self.change_modules(|places| places[section.min(2)].push(module)),
            Msg::VpnNew(text) => self.vpn_new = text,
            Msg::VpnAdd => {
                let name = self.vpn_new.trim().to_owned();
                if !name.is_empty() {
                    let mut names = self.store.config.bar.network.vpn.clone();
                    names.push(name);
                    let value = toml::Value::Array(names.into_iter().map(toml::Value::String).collect());
                    self.problem = self.store.set(bar_page::VPN, value).err();
                    if self.problem.is_none() {
                        self.vpn_new.clear();
                    }
                }
            }
            Msg::VpnRemove(at) => {
                self.typed.retain(|(key, _), _| *key != bar_page::VPN);
                let mut names = self.store.config.bar.network.vpn.clone();
                if at < names.len() {
                    names.remove(at);
                }
                let value = toml::Value::Array(names.into_iter().map(toml::Value::String).collect());
                self.problem = self.store.set(bar_page::VPN, value).err();
            }
            Msg::WallOutputNew(text) => self.wall_output_new = text,
            Msg::WallOutputAdd(explicit) => {
                let name = explicit
                    .unwrap_or_else(|| self.wall_output_new.clone())
                    .trim()
                    .to_owned();
                if !name.is_empty() {
                    let mut outputs = self.store.config.wallpaper.outputs.clone();
                    outputs.entry(name).or_default();
                    if let Ok(value) = toml::Value::try_from(&outputs) {
                        self.problem = self.store.set(wallpaper_page::OUTPUTS, value).err();
                        if self.problem.is_none() {
                            self.wall_output_new.clear();
                        }
                    }
                }
            }
            Msg::WallOutputRemove(screen) => {
                self.wall_output_paths.remove(&screen);
                let mut outputs = self.store.config.wallpaper.outputs.clone();
                outputs.remove(&screen);
                if let Ok(value) = toml::Value::try_from(&outputs) {
                    self.problem = self.store.set(wallpaper_page::OUTPUTS, value).err();
                }
            }
            Msg::WallOutputPath(screen, text) => {
                let trimmed = text.trim();
                let valid = trimmed.is_empty()
                    || ((trimmed.starts_with('/') || trimmed.starts_with("~/")) && wallpaper_page::reads(trimmed));
                if valid {
                    let mut outputs = self.store.config.wallpaper.outputs.clone();
                    let entry = outputs.entry(screen.clone()).or_default();
                    entry.path = (!trimmed.is_empty()).then(|| trimmed.to_owned());
                    if let Ok(value) = toml::Value::try_from(&outputs) {
                        self.problem = self.store.set(wallpaper_page::OUTPUTS, value).err();
                    }
                }
                self.wall_output_paths.insert(screen, text);
            }
            Msg::WallOutputFit(screen, idx) => {
                let Some((fit_word, _)) = wallpaper_page::OUTPUT_FITS.get(idx) else {
                    return;
                };
                let fit = if fit_word.is_empty() {
                    None
                } else {
                    serde::Deserialize::deserialize(toml::Value::String((*fit_word).into())).ok()
                };
                let mut outputs = self.store.config.wallpaper.outputs.clone();
                outputs.entry(screen).or_default().fit = fit;
                if let Ok(value) = toml::Value::try_from(&outputs) {
                    self.problem = self.store.set(wallpaper_page::OUTPUTS, value).err();
                }
            }
            Msg::ScriptAdd => {
                let mut scripts = self.store.config.bar.scripts.clone();
                let mut n = scripts.len() + 1;
                while scripts.iter().any(|s| s.name == format!("script-{n}")) {
                    n += 1;
                }
                scripts.push(config::BarScript {
                    name: format!("script-{n}"),
                    section: config::BarSection::Right,
                    command: "echo ok".into(),
                    every: 5,
                    signal: false,
                    icon: String::new(),
                    on_click: String::new(),
                    on_right_click: String::new(),
                    on_scroll: String::new(),
                });
                if let Ok(value) = toml::Value::try_from(&scripts) {
                    self.problem = self.store.set(bar_page::SCRIPTS, value).err();
                }
            }
            Msg::ScriptRemove(at) => {
                let mut scripts = self.store.config.bar.scripts.clone();
                if at < scripts.len() {
                    scripts.remove(at);
                    if let Ok(value) = toml::Value::try_from(&scripts) {
                        self.problem = self.store.set(bar_page::SCRIPTS, value).err();
                    }
                }
            }
            Msg::ScriptField(at, field, text) => {
                let mut scripts = self.store.config.bar.scripts.clone();
                if let Some(script) = scripts.get_mut(at) {
                    match field {
                        "name" => script.name = text,
                        "command" => script.command = text,
                        "icon" => script.icon = text.trim().to_owned(),
                        "on_click" => script.on_click = text,
                        "on_scroll" => script.on_scroll = text,
                        "signal" => script.signal = text == "true",
                        "every" => {
                            if let Ok(secs) = text.trim().parse::<u64>() {
                                script.every = secs;
                            } else {
                                return;
                            }
                        }
                        _ => return,
                    }
                    if let Ok(value) = toml::Value::try_from(&scripts) {
                        self.problem = self.store.set(bar_page::SCRIPTS, value).err();
                    }
                }
            }
            Msg::ScriptSection(at, idx) => {
                let section = match idx {
                    0 => config::BarSection::Left,
                    1 => config::BarSection::Center,
                    _ => config::BarSection::Right,
                };
                let mut scripts = self.store.config.bar.scripts.clone();
                if let Some(script) = scripts.get_mut(at) {
                    script.section = section;
                    if let Ok(value) = toml::Value::try_from(&scripts) {
                        self.problem = self.store.set(bar_page::SCRIPTS, value).err();
                    }
                }
            }
            Msg::CustomTileAdd => {
                let mut tiles = self.store.config.control.custom.clone();
                let mut n = tiles.len() + 1;
                while tiles.iter().any(|t| t.id == format!("tile-{n}")) {
                    n += 1;
                }
                tiles.push(config::CustomTile {
                    id: format!("tile-{n}"),
                    title: format!("Tile {n}"),
                    icon: "tune".into(),
                    state: "false".into(),
                    on_click: "true".into(),
                });
                if let Ok(value) = toml::Value::try_from(&tiles) {
                    self.problem = self.store.set(control_page::CUSTOM, value).err();
                }
            }
            Msg::CustomTileRemove(at) => {
                let mut tiles = self.store.config.control.custom.clone();
                if at < tiles.len() {
                    tiles.remove(at);
                    if let Ok(value) = toml::Value::try_from(&tiles) {
                        self.problem = self.store.set(control_page::CUSTOM, value).err();
                    }
                }
            }
            Msg::CustomTileField(at, field, text) => {
                let mut tiles = self.store.config.control.custom.clone();
                if let Some(tile) = tiles.get_mut(at) {
                    match field {
                        "id" => tile.id = text.trim().to_owned(),
                        "title" => tile.title = text,
                        "icon" => tile.icon = text.trim().to_owned(),
                        "state" => tile.state = text,
                        "on_click" => tile.on_click = text,
                        _ => return,
                    }
                    if let Ok(value) = toml::Value::try_from(&tiles) {
                        self.problem = self.store.set(control_page::CUSTOM, value).err();
                    }
                }
            }
            Msg::ModeAdd => {
                let mut modes = self.store.config.launcher.modes.clone();
                let mut n = modes.len() + 1;
                while modes.iter().any(|m| m.name == format!("custom-{n}")) {
                    n += 1;
                }
                modes.push(config::Custom {
                    name: format!("custom-{n}"),
                    list: "printf 'Example\\tdescription\\tvalue\\n'".into(),
                    run: String::new(),
                    live: false,
                    icon: "file".into(),
                });
                if let Ok(value) = toml::Value::try_from(&modes) {
                    self.problem = self.store.set(launcher_page::MODES, value).err();
                }
            }
            Msg::ModeRemove(at) => {
                self.mode_name_drafts.clear();
                self.mode_list_drafts.clear();
                let mut modes = self.store.config.launcher.modes.clone();
                if at < modes.len() {
                    modes.remove(at);
                    if let Ok(value) = toml::Value::try_from(&modes) {
                        self.problem = self.store.set(launcher_page::MODES, value).err();
                    }
                }
            }
            Msg::ModeField(at, field, text) => {
                let mut modes = self.store.config.launcher.modes.clone();
                let Some(mode) = modes.get_mut(at) else { return };
                match field {
                    "name" => {
                        let trimmed = text.trim().to_owned();
                        self.mode_name_drafts.insert(at, text);
                        if crate::modes::check_name(&trimmed).is_err() {
                            return;
                        }
                        mode.name = trimmed;
                    }
                    "list" => {
                        let trimmed = text.trim().to_owned();
                        self.mode_list_drafts.insert(at, text);
                        if trimmed.is_empty() {
                            return;
                        }
                        mode.list = trimmed;
                    }
                    "run" => mode.run = text,
                    "icon" => mode.icon = text.trim().to_owned(),
                    _ => return,
                }
                if let Ok(value) = toml::Value::try_from(&modes) {
                    self.problem = self.store.set(launcher_page::MODES, value).err();
                }
            }
            Msg::ModeLive(at, live) => {
                let mut modes = self.store.config.launcher.modes.clone();
                if let Some(mode) = modes.get_mut(at) {
                    mode.live = live;
                    if let Ok(value) = toml::Value::try_from(&modes) {
                        self.problem = self.store.set(launcher_page::MODES, value).err();
                    }
                }
            }
            Msg::TileDrop(item, place) => {
                self.tiles_over = None;
                self.change_tiles(|tiles| control_page::over(tiles, item, place));
            }
            Msg::TileOver(item, place) => self.tiles_over = place.map(|place| (item, place)),
            Msg::TileShift(at, dy) => self.change_tiles(|tiles| {
                let to = at as i32 + dy;
                if to >= 0 && (to as usize) < tiles.len() {
                    tiles.swap(at, to as usize);
                }
            }),
            Msg::TileRemove(at) => self.change_tiles(|tiles| {
                if at < tiles.len() {
                    tiles.remove(at);
                }
            }),
            Msg::TileAdd(item) => self.change_tiles(|tiles| {
                if let Some((id, _, _)) = control_page::KINDS.get(item) {
                    tiles.push((*id).to_owned());
                }
            }),
            Msg::NightDay(from, until) => self.set_night(from, until),
            Msg::TryNight => {
                self.problem = match crate::ipc::ask("yokoso", &["night".into(), "try".into()]) {
                    Ok(_) => None,
                    Err(Some(error)) => Some(format!("No night light: {error}")),
                    Err(None) => Some("No night light: the shell is not running".into()),
                };
            }
            Msg::LockNow => {
                self.problem = match crate::ipc::ask("yokoso", &["lock".into()]) {
                    Ok(_) => None,
                    Err(Some(error)) => Some(format!("Not locked: {error}")),
                    Err(None) => Some("Not locked: the shell is not running".into()),
                };
            }
            Msg::LockMore => self.lock_more = !self.lock_more,
            Msg::PreviewNix(as_nix) => self.preview_nix = as_nix,
            Msg::FontPicker => self.font_picker = !self.font_picker,
            Msg::PickFont(family) => {
                self.font_picker = false;
                self.typed.remove(&(LOOK_FONT, None));
                self.problem = self.store.set(LOOK_FONT, toml::Value::String(family)).err();
            }
            Msg::SessionActionToggle(action) => {
                let mut actions = self.store.config.session.actions.clone();
                if let Some(pos) = actions.iter().position(|a| *a == action) {
                    actions.remove(pos);
                } else {
                    // Insert in canonical order so toggling stays tidy.
                    let order = |a: &crate::config::SessionAction| {
                        session_page::ALL_ACTIONS
                            .iter()
                            .position(|(known, _, _)| known == a)
                            .unwrap_or(99)
                    };
                    let idx = actions
                        .iter()
                        .position(|existing| order(existing) > order(&action))
                        .unwrap_or(actions.len());
                    actions.insert(idx, action);
                }
                if let Ok(value) = toml::Value::try_from(&actions) {
                    self.problem = self.store.set(session_page::ACTIONS, value).err();
                }
            }
            Msg::RuleApp(at, app) => self.change_rules(|rules| {
                if let Some(rule) = rules.get_mut(at) {
                    rule.app = app;
                }
            }),
            Msg::RuleText(at, text) => self.change_rules(|rules| {
                if let Some(rule) = rules.get_mut(at) {
                    rule.text = text;
                }
            }),
            Msg::RuleAct(at, act) => {
                let act = ACTS
                    .get(act)
                    .and_then(|(word, _)| crate::config::Act::deserialize(toml::Value::String((*word).into())).ok());
                self.change_rules(|rules| {
                    if let (Some(rule), Some(act)) = (rules.get_mut(at), act) {
                        rule.action = act;
                    }
                });
            }
            Msg::RuleMove(at, by) => {
                self.typed.retain(|(key, _), _| *key != RULES);
                self.change_rules(|rules| {
                    let to = at as i64 + i64::from(by);
                    if at < rules.len() && to >= 0 && (to as usize) < rules.len() {
                        rules.swap(at, to as usize);
                    }
                });
            }
            Msg::RuleDelete(at) => {
                self.typed.retain(|(key, _), _| *key != RULES);
                self.change_rules(|rules| {
                    if at < rules.len() {
                        rules.remove(at);
                    }
                });
            }
            Msg::RuleAdd => self.change_rules(|rules| rules.push(crate::config::Rule::default())),
            Msg::TryNote(rule) => {
                let rule = rule.and_then(|at| self.store.config.notifications.rules.get(at));
                let app = rule
                    .map(|rule| rule.app.clone())
                    .filter(|app| !app.is_empty())
                    .unwrap_or_else(|| "yokoso".into());
                let body = rule
                    .map(|rule| rule.text.clone())
                    .filter(|text| !text.is_empty())
                    .map_or_else(
                        || "How a notification shows now.".to_owned(),
                        |text| format!("With {text} in it."),
                    );
                crate::notify::send(app, "A test notification".into(), body);
            }
            Msg::Accent(text) => {
                let accent = crate::config::Accent::parse(&text);
                self.accent = Some(text);
                if let Some(accent) = accent {
                    self.problem = self.store.set(ACCENT, toml::Value::String(accent.word())).err();
                }
            }
        }
        self.follow(was);
        self.stale = true;
    }

    /// The theme anew, if the look or the motion is not what it `was`.
    fn follow(&mut self, was: (crate::config::Look, crate::config::Moves)) {
        if (&was.0, &was.1) != (&self.store.config.look, &self.store.config.motion) {
            self.theme = self.store.config.theme();
        }
    }

    /// The rules changed by `change`, written whole.
    fn change_rules(&mut self, change: impl FnOnce(&mut Vec<crate::config::Rule>)) {
        let mut rules = self.store.config.notifications.rules.clone();
        change(&mut rules);
        self.problem = match toml::Value::try_from(&rules) {
            Ok(value) => self.store.set(RULES, value).err(),
            Err(error) => Some(error.to_string()),
        };
    }

    /// The panel's tiles, changed: `change` gets them in their order.
    fn change_tiles(&mut self, change: impl FnOnce(&mut Vec<String>)) {
        let mut tiles: Vec<String> = self
            .store
            .config
            .control
            .tiles
            .iter()
            .filter(|id| control_page::KINDS.iter().any(|(known, _, _)| *known == id.as_str()))
            .cloned()
            .collect();
        change(&mut tiles);
        let value = toml::Value::Array(tiles.into_iter().map(toml::Value::String).collect());
        self.problem = self.store.set(control_page::TILES, value).err();
    }

    /// The night light's stretch of the day, from `from` to `until` minutes
    /// into it, both written.
    fn set_night(&mut self, from: u32, until: u32) {
        let at = |minutes: u32| format!("{:02}:{:02}", minutes / 60, minutes % 60);
        for (key, minutes) in [(control_page::FROM, from), (control_page::UNTIL, until)] {
            if let Err(error) = self.store.set(key, toml::Value::String(at(minutes))) {
                self.problem = Some(error);
                return;
            }
        }
        self.problem = None;
    }

    /// A file changed on disk: the window shows it, and looks as the shell.
    fn reload(&mut self, ui: &mut Ui<Self>) {
        let was = (self.store.config.look.clone(), self.store.config.motion.clone());
        let accent = self.store.config.look.accent;
        self.store.reload();
        if self.store.config.look.accent != accent {
            self.accent = None;
        }
        let typed = std::mem::take(&mut self.typed);
        self.typed = typed
            .into_iter()
            .filter(|((key, place), text)| self.still_typed(key, *place, text))
            .collect();
        self.follow(was);
        // Stylix's scheme may have changed with nothing in the config.
        let theme = self.store.config.theme();
        if theme != self.theme {
            self.theme = theme;
        }
        self.stale = true;
        ui.dirty_all();
    }
    /// Whether `page` owns any key currently overridden in `overrides.toml`.
    fn page_changed(&self, page: Page) -> bool {
        let over = self.store.over();
        page.sections().iter().any(|section| over.contains_key(*section))
    }

    fn nav_button(&self, page: Page, badge: Option<usize>) -> El<Msg> {
        let sizes = &self.theme.sizes;
        let on = page == self.kept.page;
        let ink = if on { Ink::OnSurface } else { Ink::OnSurfaceVariant };
        let mut inside = vec![El::icon(page.icon()).ink(ink)];
        if !self.narrow {
            inside.push(
                El::text(page.name(), Type::Label)
                    .weight(if on { 600.0 } else { 500.0 })
                    .ink(ink)
                    .width(Size::Fill(1.0)),
            );
            if let Some(count) = badge
                && count > 0
            {
                inside.push(
                    El::text(count.to_string(), Type::Small)
                        .weight(700.0)
                        .ink(Ink::Primary)
                        .tabular(),
                );
            } else if self.page_changed(page) {
                inside.push(
                    El::block(Ink::Primary, 3.0)
                        .width(Size::Fixed(6.0))
                        .height(Size::Fixed(6.0)),
                );
            }
        }
        let item = El::press(sizes.gap * 0.75, inside, Some(Msg::Page(page)))
            .selected(on)
            .padding(Edges::xy(sizes.pad * 0.85, 0.0))
            .width(Size::Fill(1.0))
            .height(Size::Fixed(34.0));
        if self.narrow {
            item.tooltip(page.name()).key(("page", page.word()))
        } else {
            item.key(("page", page.word()))
        }
    }

    fn view(&self) -> El<Msg> {
        let sizes = &self.theme.sizes;
        let mut sections: Vec<El<Msg>> = Vec::new();
        for (idx, (heading, pages)) in Page::GROUPS.iter().enumerate() {
            if !self.narrow {
                sections.push(
                    El::text(crate::lang::t(*heading), Type::Small)
                        .weight(600.0)
                        .ink(Ink::OnSurfaceVariant)
                        .padding(Edges {
                            left: sizes.pad * 0.85,
                            top: if idx == 0 { 0.0 } else { 8.0 },
                            bottom: 2.0,
                            right: 0.0,
                        }),
                );
            }
            for &page in *pages {
                sections.push(self.nav_button(page, None));
            }
        }
        let nav_width = if self.narrow { sizes.control + 12.0 } else { 212.0 };
        let nav_scroll = El::scroll(El::column(2.0, sections).align(Align::Start).width(Size::Fill(1.0)))
            .width(Size::Fill(1.0))
            .height(Size::Fill(1.0))
            .key("nav-scroll");
        let footer = self.nav_button(Page::About, Some(self.store.count()));
        let nav = El::column(sizes.gap * 0.75, vec![nav_scroll, footer])
            .align(Align::Start)
            .width(Size::Fixed(nav_width))
            .height(Size::Fill(1.0));
        let page = self.kept.page;
        let mut header_row = vec![
            El::text(page.name(), Type::Headline)
                .weight(600.0)
                .width(Size::Fill(1.0)),
        ];
        if page != Page::About && self.page_changed(page) {
            header_row.push(El::button("Reset page", ButtonStyle::Text, Some(Msg::ResetPage(page))).key("reset-page"));
        }
        let mut content = vec![
            El::row(sizes.gap, header_row)
                .align(Align::Center)
                .width(Size::Fill(1.0)),
            El::text(page.about(), Type::Body).ink(Ink::OnSurfaceVariant),
        ];
        if let Some(banner) = self.banner() {
            content.push(banner);
        }
        if !self.query.trim().is_empty() {
            content = vec![El::text("Found", Type::Headline).weight(600.0)];
            content.extend(self.results(&self.found()));
        } else {
            match page {
                Page::Look => content.extend(self.look()),
                Page::Bar => content.extend(self.bar_page()),
                Page::Wallpaper => content.extend(self.wallpaper_page()),
                Page::Launcher => content.extend(self.launcher_page()),
                Page::Control => content.extend(self.control_page()),
                Page::Notifications => content.extend(self.notifications()),
                Page::Osd => content.extend(self.osd()),
                Page::Clipboard => content.extend(self.clipboard()),
                Page::Screenshots => content.extend(self.shot_page()),
                Page::Lock => content.extend(self.lock_page()),
                Page::Session => content.extend(self.session_page()),
                Page::Greeter => content.extend(self.greeter_page()),
                Page::About => content.extend(self.about()),
            }
        }
        let search = El::field(self.query.clone(), "Search settings", Some(Msg::Search))
            .on_submit(Msg::SearchGo)
            .width(Size::Fill(1.0))
            .key("search");
        El::row(
            sizes.pad * 1.5,
            vec![
                nav,
                El::column(
                    sizes.gap,
                    vec![
                        search,
                        El::scroll(
                            El::column(sizes.gap, content)
                                .align(Align::Start)
                                .padding(Edges {
                                    right: sizes.gap,
                                    ..Edges::all(0.0)
                                })
                                .stagger()
                                .key((
                                    "content",
                                    if self.query.trim().is_empty() {
                                        page.word()
                                    } else {
                                        "found"
                                    },
                                )),
                        )
                        .key("scroll"),
                    ],
                )
                .width(Size::Fill(1.0))
                .height(Size::Fill(1.0)),
            ],
        )
        .align(Align::Start)
        .padding(Edges::all(sizes.pad * 1.5))
        .fill()
    }

    /// Every setting on every page, as a search sees them.
    fn index_all(&self) {
        self.index.borrow_mut().clear();
        for page in [
            Page::Look,
            Page::Bar,
            Page::Wallpaper,
            Page::Launcher,
            Page::Control,
            Page::Notifications,
            Page::Osd,
            Page::Clipboard,
            Page::Screenshots,
            Page::Lock,
            Page::Session,
            Page::Greeter,
        ] {
            self.indexing.set(Some(page));
            let _ = match page {
                Page::Look => self.look(),
                Page::Bar => self.bar_page(),
                Page::Wallpaper => self.wallpaper_page(),
                Page::Launcher => self.launcher_page(),
                Page::Control => self.control_page(),
                Page::Notifications => self.notifications(),
                Page::Osd => self.osd(),
                Page::Clipboard => self.clipboard(),
                Page::Screenshots => self.shot_page(),
                Page::Lock => self.lock_page(),
                Page::Session => self.session_page(),
                Page::Greeter => self.greeter_page(),
                Page::About => Vec::new(),
            };
        }
        self.indexing.set(None);
    }

    /// To the setting of key `key` (`bar.height`): its page, it brought
    /// into view and marked. Whether there is one.
    pub fn goto(&mut self, key: &str) -> bool {
        self.index_all();
        let found = self
            .index
            .borrow()
            .iter()
            .find(|found| found.key.join(".") == key)
            .cloned();
        match found {
            Some(found) => {
                self.apply(Msg::Goto(found.page, found.key));
                true
            }
            None => false,
        }
    }

    /// The settings `query` finds, on every page: each of its words in the
    /// setting's name, its line, its key or its page's name.
    fn found(&self) -> Vec<Found> {
        self.index_all();
        let words: Vec<String> = self.query.split_whitespace().map(str::to_lowercase).collect();
        self.index
            .borrow()
            .iter()
            .filter(|found| {
                let all = format!(
                    "{} {} {} {}",
                    found.name,
                    found.about,
                    found.key.join("."),
                    found.page.name()
                )
                .to_lowercase();
                words.iter().all(|word| all.contains(word))
            })
            .cloned()
            .collect()
    }

    /// What a search finds, each a way to its setting.
    fn results(&self, found: &[Found]) -> Vec<El<Msg>> {
        let sizes = &self.theme.sizes;
        if found.is_empty() {
            return vec![El::text("Nothing found", Type::Body).ink(Ink::OnSurfaceVariant)];
        }
        found
            .iter()
            .enumerate()
            .map(|(at, found)| {
                El::press(
                    sizes.gap,
                    vec![
                        El::icon(found.page.icon()).ink(Ink::OnSurfaceVariant),
                        El::column(
                            2.0,
                            vec![
                                El::text(found.name.clone(), Type::Body).weight(500.0),
                                El::text(format!("{} · {}", found.page.name(), found.key.join(".")), Type::Small)
                                    .ink(Ink::OnSurfaceVariant),
                            ],
                        )
                        .align(Align::Start)
                        .width(Size::Fill(1.0)),
                    ],
                    Some(Msg::Goto(found.page, found.key)),
                )
                .padding(Edges::xy(sizes.pad, sizes.gap / 2.0))
                .width(Size::Fill(1.0))
                .key(("found", at))
            })
            .collect()
    }
    /// What is wrong, over the page: a file that can't be read, or a change
    /// that could not be made.
    fn banner(&self) -> Option<El<Msg>> {
        let sizes = &self.theme.sizes;
        let error = match (&self.store.error, &self.problem) {
            (Some(error), _) => format!("{error}\nThe shell keeps the last config that worked."),
            (None, Some(problem)) => problem.clone(),
            (None, None) => return None,
        };
        Some(
            El::card(
                CardStyle::Error,
                None,
                0.0,
                vec![
                    El::row(
                        sizes.gap,
                        vec![
                            El::icon("alert").ink(Ink::OnErrorContainer),
                            El::text(error, Type::Body)
                                .ink(Ink::OnErrorContainer)
                                .width(Size::Fill(1.0)),
                        ],
                    )
                    .align(Align::Start),
                ],
            )
            .padding(Edges::all(sizes.pad))
            .width(Size::Fill(1.0))
            .key("banner"),
        )
    }

    /// A setting: its name and a line on it, its control at the end. Changed
    /// here, a dot before its name and a way back to the config's.
    fn setting(&self, key: Key, name: &str, about: &str, control: El<Msg>) -> El<Msg> {
        self.setting_at(key, name, about, control, self.stacked)
    }

    /// A setting whose control is too wide to go beside its name: below it.
    fn setting_below(&self, key: Key, name: &str, about: &str, control: El<Msg>) -> El<Msg> {
        self.setting_at(key, name, about, control, true)
    }

    fn setting_at(&self, key: Key, name: &str, about: &str, control: El<Msg>, below: bool) -> El<Msg> {
        self.setting_of(key, &[key], name, about, control, below)
    }

    /// A setting of several keys, `key` naming it: changed if any is, all
    /// back at once.
    fn setting_of(&self, key: Key, keys: &[Key], name: &str, about: &str, control: El<Msg>, below: bool) -> El<Msg> {
        let about = crate::lang::help(about);
        let sizes = &self.theme.sizes;
        if let Some(page) = self.indexing.get() {
            self.index.borrow_mut().push(Found {
                page,
                key,
                name: name.to_owned(),
                about: about.to_owned(),
            });
        }
        let changed = keys.iter().any(|key| self.store.changed(key));
        let dot = if changed {
            El::block(Ink::Primary, 3.0)
        } else {
            El::spacer()
        }
        .width(Size::Fixed(6.0))
        .height(Size::Fixed(6.0));
        let mut row = vec![
            dot,
            El::column(
                2.0,
                vec![
                    El::text(name, Type::Body).weight(500.0),
                    El::text(about, Type::Small)
                        .ink(Ink::OnSurfaceVariant)
                        .width(Size::Fill(1.0)),
                ],
            )
            .align(Align::Start)
            .width(Size::Fill(1.0)),
        ];
        if changed {
            row.push(
                El::press(
                    0.0,
                    vec![El::icon("reset").ink(Ink::OnSurfaceVariant)],
                    Some(Msg::ResetKeys(keys.to_vec())),
                )
                .padding(Edges::all(8.0))
                .tooltip("Back to the config's")
                .key(("reset", key.join("."))),
            );
        }
        let control = control.key(("control", key.join(".")));
        let setting = if below {
            El::column(
                sizes.gap / 2.0,
                vec![
                    El::row(sizes.gap, row),
                    El::row(sizes.gap, vec![El::spacer().width(Size::Fixed(6.0)), control]).width(Size::Fill(1.0)),
                ],
            )
            .align(Align::Start)
        } else {
            row.push(control);
            El::row(sizes.gap, row)
        };
        // Gone to from a search: marked, as chosen things are.
        let setting = if self.marked == Some(key) {
            El::press(0.0, vec![setting.width(Size::Fill(1.0))], None)
                .selected(true)
                .padding(Edges::xy(sizes.gap / 2.0, sizes.gap / 2.0))
                .width(Size::Fill(1.0))
        } else {
            setting
        };
        setting.key(("setting", key.join(".")))
    }

    /// A card of settings under a title.
    fn group(&self, title: &str, settings: Vec<El<Msg>>) -> El<Msg> {
        let sizes = &self.theme.sizes;
        El::card(CardStyle::Filled, Some(title), sizes.gap, settings)
            .padding(Edges::all(sizes.pad))
            .width(Size::Fill(1.0))
    }

    /// A choice of a few words the config takes, shown by their names.
    fn choice(&self, key: Key, options: &'static [(&'static str, &'static str)], now: &str) -> El<Msg> {
        El::menu(
            options.iter().map(|(_, name)| (*name).to_owned()).collect(),
            options.iter().position(|(word, _)| *word == now),
            "",
            Some(move |at: usize| Msg::Set(key, toml::Value::String(options[at].0.into()))),
        )
        .width(Size::Fixed(180.0))
    }

    fn look(&self) -> Vec<El<Msg>> {
        let sizes = &self.theme.sizes;
        let config = &self.store.config;
        let scheme = self.theme.palette.base16;
        let shown = hex(self.theme.palette.seed);
        // With a scheme, its accents by slot; else a few to pick at once.
        let offered: Vec<(String, String, Color)> = match scheme {
            Some(base) => (0x8..=0xF)
                .map(|slot| {
                    let word = crate::config::Accent::Slot(slot).word();
                    (word.clone(), word, base[slot])
                })
                .collect(),
            None => ACCENTS
                .iter()
                .map(|(name, seed)| {
                    (
                        (*name).to_owned(),
                        (*seed).to_owned(),
                        Color::hex(seed).unwrap_or(Color::WHITE),
                    )
                })
                .collect(),
        };
        let chosen = config.look.accent.map(|accent| accent.word());
        let swatches: Vec<El<Msg>> = offered
            .into_iter()
            .map(|(name, word, color)| {
                let on = match &chosen {
                    Some(chosen) => *chosen == word,
                    None => hex(color) == shown,
                };
                El::press(
                    0.0,
                    vec![
                        El::block(Ink::Own(color), 11.0)
                            .width(Size::Fixed(22.0))
                            .height(Size::Fixed(22.0)),
                    ],
                    Some(Msg::Set(ACCENT, toml::Value::String(word.clone()))),
                )
                .selected(on)
                .padding(Edges::all(5.0))
                .tooltip(name)
                .key(("swatch", word))
            })
            .collect();
        let typed = self.accent.clone().or(chosen).unwrap_or(shown);
        let typed_ok = crate::config::Accent::parse(&typed).is_some();
        // A color or slot of its own, typed: under the swatches, as there
        // may be eight of them.
        let field = El::field(typed, "#rrggbb or base09", Some(Msg::Accent))
            .invalid(!typed_ok)
            .width(Size::Fixed(180.0))
            .key("accent-field");
        vec![
            self.group(
                "Look",
                vec![
                    self.setting(
                        PALETTE,
                        "Colors",
                        match (config.look.palette, scheme) {
                            (crate::config::Source::Material, _) => "Material's, made from the accent.",
                            (crate::config::Source::Wallpaper, _) => {
                                "Material 3 scheme extracted automatically from the current wallpaper."
                            }
                            (_, Some(_)) => "Stylix's scheme, as the rest of the desktop has it.",
                            (_, None) => "No stylix scheme found: Material's, made from the accent.",
                        },
                        self.choice(
                            PALETTE,
                            &[
                                ("auto", "Stylix's, if any"),
                                ("stylix", "Stylix"),
                                ("material", "Material"),
                                ("wallpaper", "From wallpaper"),
                            ],
                            &word(&config.look.palette),
                        ),
                    ),
                    self.setting(
                        LANG,
                        crate::lang::t(crate::lang::Phrase::Language),
                        crate::lang::t(crate::lang::Phrase::LanguageHelp),
                        self.choice(
                            LANG,
                            &[("auto", "System"), ("en", "English"), ("ru", "Русский")],
                            &config.look.lang,
                        ),
                    ),
                    self.setting(
                        THEME,
                        "Theme",
                        "Dark or light, everywhere.",
                        if scheme.is_some() {
                            El::text("As the scheme is", Type::Body).ink(Ink::OnSurfaceVariant)
                        } else {
                            self.choice(
                                THEME,
                                &[("dark", "Dark"), ("light", "Light")],
                                &word(&config.look.theme),
                            )
                        },
                    ),
                    self.setting(
                        DENSITY,
                        "Density",
                        "How tightly controls and padding are spaced.",
                        self.choice(
                            DENSITY,
                            &[
                                ("compact", "Compact"),
                                ("normal", "Normal"),
                                ("comfortable", "Comfortable"),
                            ],
                            &word(&config.look.density),
                        ),
                    ),
                    self.setting_below(
                        LOOK_FONT,
                        "Font",
                        "Font family name; empty uses the system sans-serif.",
                        self.font_control(),
                    ),
                    self.setting(
                        LOOK_FONT_SIZE,
                        "Font size",
                        "Base text size in logical pixels (default 14).",
                        El::slider(
                            config.look.font_size,
                            10.0,
                            22.0,
                            1.0,
                            Some(|value: f32| Msg::Set(LOOK_FONT_SIZE, toml::Value::Integer(value.round() as i64))),
                        )
                        .show_value()
                        .width(Size::Fixed(220.0)),
                    ),
                    self.setting(
                        LOOK_SCALE,
                        "UI scale",
                        "Global sizing multiplier for controls, icons, and text (percent).",
                        El::slider(
                            (config.look.scale * 100.0).round(),
                            75.0,
                            150.0,
                            5.0,
                            Some(|value: f32| Msg::Set(LOOK_SCALE, toml::Value::Float((value.round() / 100.0).into()))),
                        )
                        .show_value()
                        .width(Size::Fixed(220.0)),
                    ),
                    self.setting(
                        LOOK_RADIUS,
                        "Corner radius",
                        "Logical pixels for bars, panels, and toasts.",
                        El::slider(
                            config.look.radius,
                            0.0,
                            24.0,
                            1.0,
                            Some(|value: f32| Msg::Set(LOOK_RADIUS, toml::Value::Integer(value.round() as i64))),
                        )
                        .show_value()
                        .width(Size::Fixed(220.0)),
                    ),
                    self.setting_below(
                        ACCENT,
                        "Accent",
                        "The color every tone is made from.",
                        El::column(6.0, vec![El::row(4.0, swatches), field]).align(Align::Start),
                    ),
                ],
            ),
            self.group(
                "Glass",
                vec![
                    self.setting(
                        LOOK_BLUR,
                        "Blur behind panels",
                        "Control center, calendar, launcher, and OSD.",
                        El::toggle(
                            config.look.blur,
                            false,
                            Some(Msg::Set(LOOK_BLUR, toml::Value::Boolean(!config.look.blur))),
                        ),
                    ),
                    self.setting(
                        LOOK_TOAST_BLUR,
                        "Blur behind notifications",
                        "Pop-up notification toasts.",
                        El::toggle(
                            config.look.toast_blur,
                            false,
                            Some(Msg::Set(LOOK_TOAST_BLUR, toml::Value::Boolean(!config.look.toast_blur))),
                        ),
                    ),
                    self.setting(
                        LOOK_BAR_BLUR,
                        "Blur behind the bar",
                        "The bar strip. With live windows on, what is under the bar shows through.",
                        El::toggle(
                            config.look.bar_blur,
                            false,
                            Some(Msg::Set(LOOK_BAR_BLUR, toml::Value::Boolean(!config.look.bar_blur))),
                        ),
                    ),
                    self.setting(
                        LOOK_SETTINGS_BLUR,
                        "Blur behind settings",
                        "Make this settings window translucent with compositor blur.",
                        El::toggle(
                            config.look.settings_blur,
                            false,
                            Some(Msg::Set(
                                LOOK_SETTINGS_BLUR,
                                toml::Value::Boolean(!config.look.settings_blur),
                            )),
                        ),
                    ),
                    self.setting(
                        LOOK_REAL_BLUR,
                        "Windows in the blur too",
                        "Bar, panels, toasts, OSD, and this window sample live windows. Writes xray false to niri.kdl.",
                        El::toggle(
                            config.look.real_blur,
                            false,
                            Some(Msg::Set(LOOK_REAL_BLUR, toml::Value::Boolean(!config.look.real_blur))),
                        ),
                    ),
                    self.setting(
                        LOOK_OPACITY,
                        "Surface opacity",
                        "How solid blurred surfaces stay (percent).",
                        El::slider(
                            (self.theme.opacity * 100.0).round(),
                            30.0,
                            if config.look.blur
                                || config.look.toast_blur
                                || config.look.bar_blur
                                || config.look.settings_blur
                            {
                                98.0
                            } else {
                                100.0
                            },
                            2.0,
                            Some(|value: f32| {
                                Msg::Set(LOOK_OPACITY, toml::Value::Float((value.round() / 100.0).into()))
                            }),
                        )
                        .show_value()
                        .width(Size::Fixed(220.0)),
                    ),
                ],
            ),
            self.group(
                "Sync",
                vec![
                    self.setting(
                        LOOK_SYNC_NIRI,
                        "Sync niri border colors",
                        "Write active, inactive, and urgent focus-ring and border colors into niri.kdl.",
                        El::toggle(
                            config.look.sync_niri_colors,
                            false,
                            Some(Msg::Set(
                                LOOK_SYNC_NIRI,
                                toml::Value::Boolean(!config.look.sync_niri_colors),
                            )),
                        ),
                    ),
                    self.setting_below(
                        LOOK_PALETTE_HOOK,
                        "Palette change hook",
                        "Shell command run after writing $XDG_STATE_HOME/yokoso/palette.{json,css}.",
                        self.typed_field(
                            LOOK_PALETTE_HOOK,
                            None,
                            "e.g. ~/.local/bin/apply-theme",
                            Size::Fill(1.0),
                        ),
                    ),
                ],
            ),
            self.group(
                "Motion",
                vec![
                    self.setting(
                        PRESET,
                        "Spring",
                        "How things move: with a bounce, or calm.",
                        self.choice(
                            PRESET,
                            &[
                                ("expressive", "Expressive"),
                                ("bouncy", "Bouncy"),
                                ("snappy", "Snappy"),
                                ("calm", "Calm"),
                                ("gentle", "Gentle"),
                            ],
                            &word(&config.motion.preset),
                        ),
                    ),
                    self.setting(
                        SPEED,
                        "Speed",
                        "Times as fast as the spring is.",
                        El::slider(
                            config.motion.speed,
                            0.25,
                            4.0,
                            0.05,
                            Some(|speed: f32| {
                                Msg::Set(SPEED, toml::Value::Float((f64::from(speed) * 100.0).round() / 100.0))
                            }),
                        )
                        .show_value()
                        .width(Size::Fixed(220.0)),
                    ),
                    self.setting(
                        MODE,
                        "Motion",
                        "Less of it: no bounces, or none at all.",
                        self.choice(
                            MODE,
                            &[("normal", "Normal"), ("reduced", "Reduced"), ("off", "Off")],
                            &word(&config.motion.mode),
                        ),
                    ),
                ],
            ),
            self.group(
                "Sounds",
                vec![
                    self.setting(
                        SOUNDS_ENABLED,
                        "UI sounds",
                        "Play feedback sounds via pw-play on notifications, screenshots, and timer completion.",
                        El::toggle(
                            config.sounds.enabled,
                            false,
                            Some(Msg::Set(SOUNDS_ENABLED, toml::Value::Boolean(!config.sounds.enabled))),
                        ),
                    ),
                    self.setting(
                        SOUNDS_VOLUME,
                        "Volume",
                        "Feedback sound volume in percent.",
                        El::slider(
                            (config.sounds.volume * 100.0).round(),
                            0.0,
                            100.0,
                            5.0,
                            Some(|value: f32| {
                                Msg::Set(SOUNDS_VOLUME, toml::Value::Float((value.round() / 100.0).into()))
                            }),
                        )
                        .show_value()
                        .width(Size::Fixed(220.0)),
                    ),
                    El::row(
                        sizes.gap,
                        vec![El::button("Test sound", ButtonStyle::Tonal, Some(Msg::TrySound)).key("try-sound")],
                    ),
                ],
            ),
            self.group(
                "Quick presets",
                vec![
                    El::text(
                        "One-click bar and surface style combinations written into overrides.toml.",
                        Type::Small,
                    )
                    .ink(Ink::OnSurfaceVariant)
                    .width(Size::Fill(1.0)),
                    El::row(
                        sizes.gap / 2.0,
                        vec![
                            El::button("Clean bar", ButtonStyle::Tonal, Some(Msg::LookPreset("clean")))
                                .key("preset-clean"),
                            El::button("Floating islands", ButtonStyle::Tonal, Some(Msg::LookPreset("islands")))
                                .key("preset-islands"),
                        ],
                    ),
                    El::row(
                        sizes.gap / 2.0,
                        vec![
                            El::button("Frosted glass", ButtonStyle::Tonal, Some(Msg::LookPreset("glass")))
                                .key("preset-glass"),
                            El::button("Compact", ButtonStyle::Tonal, Some(Msg::LookPreset("compact")))
                                .key("preset-compact"),
                        ],
                    ),
                ],
            ),
        ]
    }

    fn apply_look_preset(&mut self, name: &str) {
        let pairs: Vec<(Key, toml::Value)> = match name {
            "clean" => vec![
                (bar_page::LOOK, toml::Value::String("whole".into())),
                (bar_page::HEIGHT, toml::Value::Float(40.0)),
                (bar_page::MARGIN, toml::Value::Float(8.0)),
                (DENSITY, toml::Value::String("normal".into())),
                (LOOK_RADIUS, toml::Value::Float(8.0)),
                (LOOK_OPACITY, toml::Value::Float(1.0)),
                (LOOK_BLUR, toml::Value::Boolean(false)),
                (LOOK_TOAST_BLUR, toml::Value::Boolean(false)),
                (LOOK_BAR_BLUR, toml::Value::Boolean(false)),
                (LOOK_SETTINGS_BLUR, toml::Value::Boolean(false)),
                (LOOK_REAL_BLUR, toml::Value::Boolean(false)),
            ],
            "islands" => vec![
                (bar_page::LOOK, toml::Value::String("islands".into())),
                (bar_page::HEIGHT, toml::Value::Float(40.0)),
                (bar_page::MARGIN, toml::Value::Float(10.0)),
                (DENSITY, toml::Value::String("normal".into())),
                (LOOK_RADIUS, toml::Value::Float(14.0)),
                (LOOK_OPACITY, toml::Value::Float(0.92)),
                (LOOK_BLUR, toml::Value::Boolean(false)),
                (LOOK_TOAST_BLUR, toml::Value::Boolean(false)),
                (LOOK_BAR_BLUR, toml::Value::Boolean(false)),
                (LOOK_SETTINGS_BLUR, toml::Value::Boolean(false)),
                (LOOK_REAL_BLUR, toml::Value::Boolean(false)),
            ],
            "glass" => vec![
                (bar_page::LOOK, toml::Value::String("islands".into())),
                (bar_page::HEIGHT, toml::Value::Float(40.0)),
                (bar_page::MARGIN, toml::Value::Float(10.0)),
                (DENSITY, toml::Value::String("normal".into())),
                (LOOK_RADIUS, toml::Value::Float(16.0)),
                (LOOK_OPACITY, toml::Value::Float(0.78)),
                (LOOK_BLUR, toml::Value::Boolean(true)),
                (LOOK_TOAST_BLUR, toml::Value::Boolean(true)),
                (LOOK_BAR_BLUR, toml::Value::Boolean(true)),
                (LOOK_SETTINGS_BLUR, toml::Value::Boolean(true)),
                (LOOK_REAL_BLUR, toml::Value::Boolean(false)),
            ],
            "compact" => vec![
                (bar_page::LOOK, toml::Value::String("whole".into())),
                (bar_page::HEIGHT, toml::Value::Float(32.0)),
                (bar_page::MARGIN, toml::Value::Float(4.0)),
                (DENSITY, toml::Value::String("compact".into())),
                (LOOK_RADIUS, toml::Value::Float(6.0)),
                (LOOK_OPACITY, toml::Value::Float(1.0)),
                (LOOK_BLUR, toml::Value::Boolean(false)),
                (LOOK_TOAST_BLUR, toml::Value::Boolean(false)),
                (LOOK_BAR_BLUR, toml::Value::Boolean(false)),
                (LOOK_SETTINGS_BLUR, toml::Value::Boolean(false)),
                (LOOK_REAL_BLUR, toml::Value::Boolean(false)),
            ],
            _ => return,
        };
        for (key, value) in pairs {
            if let Err(error) = self.store.set(key, value) {
                self.problem = Some(error);
                return;
            }
        }
        self.problem = None;
    }

    fn font_control(&self) -> El<Msg> {
        let sizes = &self.theme.sizes;
        let top = El::row(
            sizes.gap / 2.0,
            vec![
                self.typed_field(LOOK_FONT, None, "System sans-serif", Size::Fill(1.0)),
                El::button(
                    if self.font_picker { "Hide" } else { "Browse" },
                    ButtonStyle::Tonal,
                    Some(Msg::FontPicker),
                )
                .key("font-picker"),
            ],
        )
        .align(Align::Center)
        .width(Size::Fill(1.0));
        if !self.font_picker {
            return top;
        }
        let current = self.store.config.look.font.trim();
        let needle = self
            .typed
            .get(&(LOOK_FONT, None))
            .map(String::as_str)
            .unwrap_or("")
            .trim()
            .to_lowercase();
        let mut rows = Vec::new();
        if needle.is_empty() || "system sans-serif".contains(&needle) {
            rows.push(
                El::press(
                    0.0,
                    vec![
                        El::text("System sans-serif", Type::Body)
                            .ink(if current.is_empty() {
                                Ink::Primary
                            } else {
                                Ink::OnSurface
                            })
                            .width(Size::Fill(1.0)),
                    ],
                    Some(Msg::PickFont(String::new())),
                )
                .selected(current.is_empty())
                .padding(Edges::xy(10.0, 6.0))
                .width(Size::Fill(1.0))
                .key("font-default"),
            );
        }
        for family in installed_fonts() {
            if !needle.is_empty() && !family.to_lowercase().contains(&needle) {
                continue;
            }
            let active = family.eq_ignore_ascii_case(current);
            rows.push(
                El::press(
                    0.0,
                    vec![
                        El::text(family.clone(), Type::Body)
                            .ink(if active { Ink::Primary } else { Ink::OnSurface })
                            .ellipsis()
                            .width(Size::Fill(1.0)),
                    ],
                    Some(Msg::PickFont(family.clone())),
                )
                .selected(active)
                .padding(Edges::xy(10.0, 6.0))
                .width(Size::Fill(1.0))
                .key(("font-item", family.clone())),
            );
        }
        if rows.is_empty() {
            rows.push(
                El::text("No installed fonts match", Type::Small)
                    .ink(Ink::OnSurfaceVariant)
                    .padding(Edges::xy(10.0, 8.0)),
            );
        }
        let picker = El::card(
            CardStyle::Outlined,
            None,
            0.0,
            vec![
                El::scroll(El::column(2.0, rows).width(Size::Fill(1.0)))
                    .width(Size::Fill(1.0))
                    .height(Size::Fixed(180.0))
                    .key("font-scroll"),
            ],
        )
        .padding(Edges::all(4.0))
        .width(Size::Fill(1.0));
        El::column(sizes.gap / 2.0, vec![top, picker]).width(Size::Fill(1.0))
    }

    fn osd(&self) -> Vec<El<Msg>> {
        let sizes = &self.theme.sizes;
        let osd = &self.store.config.osd;
        let kinds = OSD_KINDS
            .iter()
            .map(|(word, name)| {
                let shown = !osd.hidden.iter().any(|hidden| hidden == word);
                El::row(
                    sizes.gap,
                    vec![
                        El::text(*name, Type::Body).width(Size::Fill(1.0)),
                        El::toggle(shown, false, Some(Msg::Show(word, !shown))).key(("show", *word)),
                    ],
                )
            })
            .collect();
        vec![
            self.group(
                "Pill",
                vec![
                    self.setting(
                        OSD_POSITION,
                        "Position",
                        "At the bottom of the screen, or at the top.",
                        self.choice(
                            OSD_POSITION,
                            &[("bottom", "Bottom"), ("top", "Top")],
                            &word(&osd.position),
                        ),
                    ),
                    self.setting(
                        OSD_DURATION,
                        "Shows for",
                        "Seconds after the last change.",
                        El::slider(
                            osd.duration,
                            0.5,
                            5.0,
                            0.1,
                            Some(|seconds: f32| {
                                Msg::Set(
                                    OSD_DURATION,
                                    toml::Value::Float((f64::from(seconds) * 10.0).round() / 10.0),
                                )
                            }),
                        )
                        .show_value()
                        .width(Size::Fixed(220.0)),
                    ),
                    self.setting_below(
                        OSD_HIDDEN,
                        "Shows",
                        "Volume, microphone, output, brightness, layout: what it shows a change of.",
                        El::column(sizes.gap / 2.0, kinds).width(Size::Fill(1.0)),
                    ),
                ],
            ),
            El::button("Show a pill", ButtonStyle::Tonal, Some(Msg::TryOsd)).key("try-osd"),
        ]
    }

    /// A whole number of something by a slider, as the config writes it.
    fn count_slider(&self, key: Key, now: f32, min: f32, max: f32, step: f32) -> El<Msg> {
        El::slider(
            now,
            min,
            max,
            step,
            Some(move |value: f32| Msg::Set(key, toml::Value::Integer(value.round() as i64))),
        )
        .show_value()
        .width(Size::Fixed(220.0))
    }

    /// Quiet hours from `from` to `until`, both written; empty, none.
    fn set_quiet(&mut self, from: &str, until: &str) {
        for (key, time) in [(QUIET_FROM, from), (QUIET_UNTIL, until)] {
            if let Err(error) = self.store.set(key, toml::Value::String(time.into())) {
                self.problem = Some(error);
                return;
            }
        }
        self.problem = None;
    }

    /// Quiet hours: on or off, and while on, their stretch of the day on a
    /// bar of its hours, each end dragged.
    fn quiet_hours(&self) -> Vec<El<Msg>> {
        let n = &self.store.config.notifications;
        let minutes = |time: &str| {
            use chrono::Timelike;
            chrono::NaiveTime::parse_from_str(time, "%H:%M")
                .ok()
                .map(|at| at.hour() * 60 + at.minute())
        };
        let stretch = minutes(&n.quiet_from).zip(minutes(&n.quiet_until));
        let on = stretch.is_some();
        let mut rows = vec![self.setting_of(
            QUIET_FROM,
            &[QUIET_FROM, QUIET_UNTIL],
            "Quiet hours",
            "Each day at these hours, toasts are kept and not shown.",
            El::toggle(on, false, Some(Msg::Quiet(!on))),
            self.stacked,
        )];
        if let Some((from, until)) = stretch {
            rows.push(
                El::day(from, until, Some(Msg::QuietDay))
                    .width(Size::Fill(1.0))
                    .key("quiet-day"),
            );
        }
        rows
    }

    fn notifications(&self) -> Vec<El<Msg>> {
        let sizes = &self.theme.sizes;
        let n = &self.store.config.notifications;
        let toggle = |key: Key, on: bool| El::toggle(on, false, Some(Msg::Set(key, toml::Value::Boolean(!on))));
        let mut rules: Vec<El<Msg>> = n
            .rules
            .iter()
            .enumerate()
            .map(|(at, rule)| self.rule(at, rule))
            .collect();
        rules.push(El::row(
            sizes.gap,
            vec![
                El::button("Add a rule", ButtonStyle::Tonal, Some(Msg::RuleAdd)).key("rule-add"),
                El::button("Send a test notification", ButtonStyle::Text, Some(Msg::TryNote(None))).key("try-note"),
            ],
        ));
        vec![
            self.group(
                "Toasts",
                vec![
                    self.setting(
                        NOTIFICATIONS_POSITION,
                        "Position",
                        "Corner of the screen where toasts appear.",
                        self.choice(
                            NOTIFICATIONS_POSITION,
                            &[
                                ("top-right", "Top right"),
                                ("top-left", "Top left"),
                                ("bottom-right", "Bottom right"),
                                ("bottom-left", "Bottom left"),
                            ],
                            &word(&n.position),
                        ),
                    ),
                    self.setting(
                        VISIBLE,
                        "At once",
                        "How many show; more wait their turn.",
                        self.count_slider(VISIBLE, n.visible as f32, 1.0, 6.0, 1.0),
                    ),
                    self.setting(
                        TIMEOUT,
                        "Shows for",
                        "Seconds; 0 keeps it until it is closed.",
                        self.count_slider(TIMEOUT, n.timeout, 0.0, 30.0, 1.0),
                    ),
                    self.setting(
                        TIMEOUT_LOW,
                        "Low ones for",
                        "Seconds, for what matters little.",
                        self.count_slider(TIMEOUT_LOW, n.timeout_low, 0.0, 30.0, 1.0),
                    ),
                    self.setting(
                        TIMEOUT_CRITICAL,
                        "Critical ones for",
                        "Seconds; 0 keeps them until closed.",
                        self.count_slider(TIMEOUT_CRITICAL, n.timeout_critical, 0.0, 60.0, 1.0),
                    ),
                    self.setting(
                        FULLSCREEN,
                        "Critical over full screen",
                        "Over a full-screen window too.",
                        toggle(FULLSCREEN, n.over_fullscreen),
                    ),
                    self.setting(
                        HISTORY,
                        "History keeps",
                        "The newest ones; older go.",
                        self.count_slider(HISTORY, n.history as f32, 10.0, 500.0, 10.0),
                    ),
                ],
            ),
            self.group(
                "Quiet",
                self.quiet_hours()
                    .into_iter()
                    .chain([
                        self.setting(
                            QUIET_SHARING,
                            "Quiet while sharing",
                            "While the screen is shared or recorded.",
                            toggle(QUIET_SHARING, n.quiet_sharing),
                        ),
                        self.setting(
                            LOW_BATTERY,
                            "Low battery warning",
                            "Percent at which to warn (0 disables; 5% is critical).",
                            El::slider(
                                f32::from(n.low_battery),
                                0.0,
                                40.0,
                                5.0,
                                Some(|v: f32| Msg::Set(LOW_BATTERY, toml::Value::Integer(v.round() as i64))),
                            )
                            .width(Size::Fixed(180.0)),
                        ),
                    ])
                    .collect(),
            ),
            self.group(
                "Rules",
                vec![self.setting_below(
                    RULES,
                    "Rules",
                    "The first that fits a notification decides what comes of it.",
                    El::column(sizes.gap, rules).stagger().width(Size::Fill(1.0)),
                )],
            ),
        ]
    }

    /// A rule: whose and which words, what it does, and its place.
    fn rule(&self, at: usize, rule: &crate::config::Rule) -> El<Msg> {
        let sizes = &self.theme.sizes;
        let now = word(&rule.action);
        let act = ACTS.iter().position(|(name, _)| *name == now);
        let mut how = vec![
            El::menu(
                ACTS.iter().map(|(_, name)| (*name).to_owned()).collect(),
                act,
                "",
                Some(move |pick: usize| Msg::RuleAct(at, pick)),
            )
            .width(Size::Fixed(200.0))
            .key(("rule-act", at)),
        ];
        if rule.action == crate::config::Act::Run {
            let typed = self
                .typed
                .get(&(RULES, Some(at)))
                .cloned()
                .unwrap_or_else(|| rule.run.join(" "));
            how.push(
                El::field(
                    typed.clone(),
                    "a command",
                    Some(move |text| Msg::Typed(RULES, Some(at), text)),
                )
                .invalid(typed.split_whitespace().next().is_none())
                .width(Size::Fill(1.0))
                .key(("rule-run", at)),
            );
        }
        let button = |icon: &'static str, tip: &str, message: Option<Msg>, key: &'static str| {
            El::press(0.0, vec![El::icon(icon).ink(Ink::OnSurfaceVariant)], message)
                .padding(Edges::all(8.0))
                .tooltip(tip)
                .key((key, at))
        };
        let last = self.store.config.notifications.rules.len().saturating_sub(1);
        El::card(
            CardStyle::Outlined,
            None,
            sizes.gap / 2.0,
            vec![
                El::row(
                    sizes.gap,
                    vec![
                        El::field(
                            rule.app.clone(),
                            "From the app",
                            Some(move |text| Msg::RuleApp(at, text)),
                        )
                        .width(Size::Fill(1.0))
                        .key(("rule-app", at)),
                        El::field(
                            rule.text.clone(),
                            "With the words",
                            Some(move |text| Msg::RuleText(at, text)),
                        )
                        .width(Size::Fill(1.0))
                        .key(("rule-text", at)),
                    ],
                ),
                El::row(sizes.gap, how),
                El::row(
                    0.0,
                    vec![
                        button(
                            "chevron-up",
                            "Before",
                            (at > 0).then_some(Msg::RuleMove(at, -1)),
                            "rule-up",
                        ),
                        button(
                            "chevron-down",
                            "After",
                            (at < last).then_some(Msg::RuleMove(at, 1)),
                            "rule-down",
                        ),
                        button("trash", "Remove", Some(Msg::RuleDelete(at)), "rule-delete"),
                        El::spacer().width(Size::Fill(1.0)),
                        El::button("Try it", ButtonStyle::Text, Some(Msg::TryNote(Some(at)))).key(("rule-try", at)),
                    ],
                ),
            ],
        )
        .padding(Edges::all(sizes.gap))
        .width(Size::Fill(1.0))
        .key(("rule", at))
    }
    fn about(&self) -> Vec<El<Msg>> {
        let sizes = &self.theme.sizes;
        let line = |name: &str, value: String| {
            El::row(
                sizes.gap,
                vec![
                    El::text(name, Type::Body).width(Size::Fixed(160.0)),
                    El::text(value, Type::Body)
                        .ink(Ink::OnSurfaceVariant)
                        .width(Size::Fill(1.0)),
                ],
            )
        };
        let dir = self.store.dir();
        let count = self.store.count();
        let changed = match count {
            0 => "Nothing".to_owned(),
            1 => "1 setting".to_owned(),
            n => format!("{n} settings"),
        };
        let reset = if self.confirming {
            El::button(
                format!("Reset {}? Press again", changed.to_lowercase()),
                ButtonStyle::Filled,
                Some(Msg::ResetAll),
            )
        } else {
            El::button(
                "Reset all to the config",
                ButtonStyle::Outlined,
                (count > 0).then_some(Msg::ResetAll),
            )
        };
        let mut cards = Vec::new();

        // Live Nix / TOML export card for overrides.toml.
        let mut export_rows = vec![
            El::text(
                "Changes apply live in overrides.toml without touching config.toml. On NixOS, preview tweaks here and copy the Nix snippet into programs.yokoso.settings (or keep overrides.toml as local overrides); on other distros, overrides.toml persists your settings directly.",
                Type::Small,
            )
            .ink(Ink::OnSurfaceVariant)
            .width(Size::Fill(1.0)),
            El::row(
                sizes.gap,
                vec![
                    El::button(
                        "Copy as Nix",
                        ButtonStyle::Tonal,
                        (count > 0).then_some(Msg::Copy(true)),
                    )
                    .key("copy-nix"),
                    El::button(
                        "Copy as TOML",
                        ButtonStyle::Text,
                        (count > 0).then_some(Msg::Copy(false)),
                    )
                    .key("copy-toml"),
                ],
            ),
            El::row(0.0, vec![reset.key("reset-all")]),
        ];
        if let Some(as_nix) = self.copied {
            export_rows.push(
                El::text(
                    if as_nix {
                        "Copied Nix attribute set: paste into programs.yokoso.settings, rebuild, then reset all."
                    } else {
                        "Copied TOML: paste into config.toml, then reset all."
                    },
                    Type::Small,
                )
                .ink(Ink::Primary)
                .width(Size::Fill(1.0)),
            );
        }
        if count > 0 {
            let over = self.store.over();
            let snippet = if self.preview_nix {
                export::nix(over)
            } else {
                export::toml(over)
            };
            export_rows.push(
                El::row(
                    sizes.gap / 2.0,
                    vec![
                        El::press(
                            0.0,
                            vec![El::text("Nix preview", Type::Label)],
                            Some(Msg::PreviewNix(true)),
                        )
                        .selected(self.preview_nix)
                        .padding(Edges::xy(10.0, 6.0))
                        .key("preview-nix"),
                        El::press(
                            0.0,
                            vec![El::text("TOML preview", Type::Label)],
                            Some(Msg::PreviewNix(false)),
                        )
                        .selected(!self.preview_nix)
                        .padding(Edges::xy(10.0, 6.0))
                        .key("preview-toml"),
                    ],
                )
                .align(Align::Center),
            );
            export_rows.push(
                El::card(
                    CardStyle::Outlined,
                    None,
                    0.0,
                    vec![
                        El::text(snippet.trim_end().to_owned(), Type::Small)
                            .ink(Ink::OnSurfaceVariant)
                            .width(Size::Fill(1.0)),
                    ],
                )
                .padding(Edges::all(sizes.gap))
                .width(Size::Fill(1.0))
                .key("export-preview"),
            );
        }
        cards.push(
            El::card(
                CardStyle::Filled,
                Some(&format!("Overrides ({changed})")),
                sizes.gap,
                export_rows,
            )
            .padding(Edges::all(sizes.pad))
            .width(Size::Fill(1.0)),
        );

        cards.push(
            El::card(
                CardStyle::Filled,
                Some("About"),
                sizes.gap,
                vec![
                    line("Version", env!("CARGO_PKG_VERSION").into()),
                    line("Config", dir.join(config::FILES[0]).display().to_string()),
                    line("Overrides", dir.join(config::FILES[1]).display().to_string()),
                    line(
                        "State",
                        crate::notes::Store::path()
                            .parent()
                            .map_or_else(String::new, |dir| dir.display().to_string()),
                    ),
                ],
            )
            .padding(Edges::all(sizes.pad))
            .width(Size::Fill(1.0)),
        );
        cards
    }
}

impl Shell for Settings {
    type Key = ();
    type Message = ();

    fn surfaces(&self, outputs: &[Output]) -> Vec<((), Spec)> {
        if *self.outputs.borrow() != outputs {
            *self.outputs.borrow_mut() = outputs.to_vec();
            self.outputs_new.set(true);
        }
        let spec = WindowSpec {
            title: "yokoso settings".into(),
            app_id: APP_ID.into(),
            size: self.kept.size,
        };
        vec![((), Spec::Window(spec))]
    }

    fn message(&mut self, ui: &mut Ui<Self>, (): ()) {
        self.reload(ui);
    }

    fn input(&mut self, ui: &mut Ui<Self>, key: (), input: &Input) {
        let response = self.tree.input(input);
        // Escape clears a search first, and then closes.
        if response.escaped && !self.query.is_empty() {
            self.query.clear();
            self.stale = true;
            ui.dirty(key);
            return;
        }
        if response.escaped {
            self.closed(ui, key);
            return;
        }
        for message in response.messages {
            self.apply(message);
        }
        if response.redraw || self.stale {
            ui.dirty(key);
        }
        if let Some(wake) = response.wake {
            ui.wake_after(key, wake);
        }
        if let Some(text) = response.copy.or_else(|| self.copy.take()) {
            ui.copy(text);
        }
        if response.paste {
            ui.paste(key);
        }
    }

    fn wake(&self, _: ()) -> Option<std::time::Duration> {
        if self.revealing {
            return Some(std::time::Duration::ZERO);
        }
        self.tree.wake()
    }

    fn update(&mut self, _: (), time: &FrameTime) -> bool {
        self.revealing = false;
        self.tree.update(time.dt as f32, time.now, &self.theme)
    }

    fn layout(&mut self, _: (), view: &View, text: &mut Text) {
        self.kept.size = (view.width.round() as u32, view.height.round() as u32);
        if self.outputs_new.take() {
            self.stale = true;
        }
        if (view.width < NARROW, view.width < STACKED) != (self.narrow, self.stacked) {
            (self.narrow, self.stacked) = (view.width < NARROW, view.width < STACKED);
            self.stale = true;
        }
        if self.stale {
            self.tree.set(self.view());
            self.stale = false;
        }
        if self.tree.needs_layout(view) {
            self.tree.layout(view, text, &self.theme);
        }
        if let Some(key) = self.reveal.take() {
            self.tree.bring_into_view(("setting", key.join(".")));
            // It glides there from the next frame: one is asked for.
            self.revealing = true;
        }
        if let Some(group) = self.reveal_group.take() {
            self.tree.bring_into_view(group);
            self.revealing = true;
        }
    }

    fn render(&self, _: (), frame: &mut Frame) {
        let view = frame.view();
        let alpha = if self.store.config.look.settings_blur {
            self.theme.opacity
        } else {
            1.0
        };
        frame.fill(
            Rect::new(0.0, 0.0, view.width, view.height),
            0.0,
            self.theme.colors.surface_container.alpha(alpha),
        );
        self.tree.paint(frame, &self.theme);
    }

    fn opaque_region(&self, _: ()) -> Option<Vec<Rect>> {
        if self.store.config.look.settings_blur && self.theme.opacity < 0.999 {
            return None;
        }
        let (w, h) = self.kept.size;
        (w > 0 && h > 0).then(|| vec![Rect::new(0.0, 0.0, w as f32, h as f32)])
    }

    fn blur_region(&self, _: ()) -> Blur {
        if !self.store.config.look.settings_blur || self.theme.opacity >= 0.999 {
            return Blur::Rule;
        }
        let (w, h) = self.kept.size;
        if w > 0 && h > 0 {
            Blur::Region(vec![(Rect::new(0.0, 0.0, w as f32, h as f32), 0.0)])
        } else {
            Blur::Rule
        }
    }

    fn closed(&mut self, ui: &mut Ui<Self>, _: ()) {
        self.kept.write();
        ui.quit();
    }
}

impl Settings {
    /// Where the things a test presses are.
    fn rects(&self) -> serde_json::Map<String, Value> {
        let at_rect = |r: Option<Rect>| r.map(|r| [r.x, r.y, r.w, r.h]);
        let mut rects = serde_json::Map::new();
        let keys = [
            PALETTE,
            THEME,
            DENSITY,
            LOOK_FONT_SIZE,
            LOOK_SCALE,
            LOOK_RADIUS,
            LOOK_OPACITY,
            LOOK_BLUR,
            LOOK_TOAST_BLUR,
            LOOK_BAR_BLUR,
            LOOK_SETTINGS_BLUR,
            LOOK_REAL_BLUR,
            LOOK_SYNC_NIRI,
            LOOK_PALETTE_HOOK,
            ACCENT,
            PRESET,
            SPEED,
            MODE,
            SOUNDS_ENABLED,
            SOUNDS_VOLUME,
            OSD_POSITION,
            OSD_DURATION,
            OSD_HIDDEN,
            NOTIFICATIONS_POSITION,
            VISIBLE,
            TIMEOUT,
            TIMEOUT_LOW,
            TIMEOUT_CRITICAL,
            FULLSCREEN,
            HISTORY,
            QUIET_FROM,
            QUIET_UNTIL,
            QUIET_SHARING,
            RULES,
            session_page::CONFIRM,
            session_page::CONFIRM_SECONDS,
            session_page::ACTIONS,
            session_page::POLKIT,
            session_page::HELPER,
            launcher_page::TERMINAL,
            launcher_page::WEB,
            launcher_page::CURRENCY,
            launcher_page::PINNED,
            launcher_page::HIDDEN,
            clipboard_page::ENABLED,
            clipboard_page::SIZE,
            clipboard_page::MAX_BYTES,
            clipboard_page::KEEP,
            wallpaper_page::PATH,
            wallpaper_page::FIT,
            wallpaper_page::COLOR,
            wallpaper_page::BACKDROP,
            wallpaper_page::OUTPUTS,
            bar_page::TRAY_PINNED,
            bar_page::TRAY_HIDDEN,
            bar_page::SCRIPTS,
            launcher_page::MODES,
            control_page::CUSTOM,
            greeter_page::USER,
            greeter_page::SESSION,
            greeter_page::SHOW_USERS,
            greeter_page::REMEMBER,
            greeter_page::SESSION_DIRS,
            greeter_page::OUTPUT,
            greeter_page::IDLE,
            greeter_page::FIRMWARE,
            greeter_page::BOOT_ENTRIES,
            greeter_page::SCALE,
            shot_page::NOTIFY,
            shot_page::FOLDER,
            shot_page::VIDEOS,
            shot_page::RECORDER,
            shot_page::DELAY,
            shot_page::RECORD_BACKEND,
            shot_page::RECORD_CODEC,
            shot_page::RECORD_FPS,
            shot_page::RECORD_QUALITY,
            shot_page::RECORD_AUDIO,
            shot_page::RECORD_CURSOR,
            shot_page::RECORD_FORMAT,
            shot_page::RECORD_DEVICE,
            control_page::TILES,
            control_page::WIDTH,
            control_page::SIZE,
            control_page::GAME_FULLSCREEN,
            control_page::GAME_BLUR,
            control_page::GAME_ANIMATIONS,
            control_page::GAME_QUIET,
            control_page::GAME_AWAKE,
            control_page::TEMPERATURE,
            control_page::MODE,
            control_page::FROM,
            control_page::UNTIL,
            control_page::FADE,
            lock_page::DIM,
            lock_page::LOCK,
            lock_page::SCREENS,
            lock_page::SUSPEND,
            lock_page::FADE,
            lock_page::OPACITY,
            lock_page::BEFORE_SLEEP,
            lock_page::CLOCK,
            lock_page::DATE,
            lock_page::BATTERY,
            lock_page::MEDIA,
            lock_page::FINGERPRINT,
            lock_page::PAM,
        ];
        for key in keys {
            let name = key.join(".");
            rects.insert(
                name.clone(),
                json!(at_rect(self.tree.rect_of(("control", name.clone())))),
            );
            rects.insert(
                format!("{name}.reset"),
                json!(at_rect(self.tree.rect_of(("reset", name)))),
            );
        }
        for name in [
            "banner",
            "reset-all",
            "accent-field",
            "try-osd",
            "rule-add",
            "try-note",
            "scroll",
            "copy-nix",
            "copy-toml",
            "lock-now",
            "lock-advanced",
            "lock-advanced-open",
            "try-night",
            "tile-add",
            "tiles-zone",
            "night-day",
        ] {
            rects.insert(name.into(), json!(at_rect(self.tree.rect_of(name))));
        }
        for at in 0..self.store.config.notifications.rules.len() {
            for name in [
                "rule-app",
                "rule-text",
                "rule-act",
                "rule-run",
                "rule-up",
                "rule-down",
                "rule-delete",
                "rule-try",
            ] {
                rects.insert(format!("{name}.{at}"), json!(at_rect(self.tree.rect_of((name, at)))));
            }
        }
        rects.insert("quiet-day".into(), json!(at_rect(self.tree.rect_of("quiet-day"))));
        for (word, _) in OSD_KINDS {
            rects.insert(
                format!("show.{word}"),
                json!(at_rect(self.tree.rect_of(("show", word)))),
            );
        }
        self.bar_rects(&mut rects);
        self.control_rects(&mut rects);
        for at in 0..20usize {
            rects.insert(format!("found.{at}"), json!(at_rect(self.tree.rect_of(("found", at)))));
        }
        rects.insert("search".into(), json!(at_rect(self.tree.rect_of("search"))));
        for slot in 0x8..=0xF {
            let word = crate::config::Accent::Slot(slot).word();
            rects.insert(word.clone(), json!(at_rect(self.tree.rect_of(("swatch", word)))));
        }
        for (name, seed) in ACCENTS {
            rects.insert(name.to_lowercase(), json!(at_rect(self.tree.rect_of(("swatch", seed)))));
        }
        rects
    }
}

impl crate::ipc::Answer for Settings {
    fn answer(&mut self, ui: &mut Ui<Self>, words: &[String]) -> Result<Value, String> {
        match words.first().map(String::as_str) {
            Some("ping") => Ok(json!("pong")),
            // A second `yokoso settings [page]`: this page, and in front.
            Some("show") => {
                if let Some(word) = words.get(1) {
                    let page = Page::named(word).ok_or_else(|| format!("no page {word}"))?;
                    self.apply(Msg::Page(page));
                    ui.dirty_all();
                }
                // A setting on it to go to: brought into view and marked.
                if let Some(key) = words.get(2) {
                    self.goto(key);
                    ui.dirty_all();
                }
                crate::niri::focus_own(APP_ID);
                Ok(json!(null))
            }
            Some("stats") => {
                let stats = ui.stats();
                Ok(
                    json!({ "wakeups": stats.wakeups, "frames": stats.frames, "last_frame_ms": stats.last_frame * 1000.0 }),
                )
            }
            Some("dump") => Ok(json!({
                "page": self.kept.page.word(),
                "query": self.query,
                "marked": self.marked.map(|key| key.join(".")),
                "found": if self.query.trim().is_empty() { Vec::new() } else { self.found().iter().map(|found| found.key.join(".")).collect() },
                "size": self.kept.size,
                "dark": self.theme.palette.dark,
                "narrow": self.narrow,
                "scroll": self.tree.state_of("scroll").map(|state| [state.scroll.value, state.max_scroll]),
                "error": self.store.error,
                "problem": self.problem,
                "popover": self.tree.open_highlight(),
                "typed": self.typed.iter().map(|((key, place), text)| (format!("{}{}", key.join("."), place.map(|at| format!(".{at}")).unwrap_or_default()), Value::String(text.clone()))).collect::<serde_json::Map<String, Value>>(),
                "changed": self.store.count(),
                "confirming": self.confirming,
                "theme": word(&self.store.config.look.theme),
                "accent": hex(self.theme.palette.seed),
                "palette": word(&self.store.config.look.palette),
                "base16": self.theme.palette.base16.is_some(),
                "speed": self.store.config.motion.speed,
                "osd": { "duration": self.store.config.osd.duration, "hidden": self.store.config.osd.hidden },
                "notifications": self.store.config.notifications,
                "bar": self.store.config.bar,
                "wallpaper": self.store.config.wallpaper,
                "shot": self.store.config.shot,
                "control": self.store.config.control,
                "night": self.store.config.night,
                "idle": self.store.config.idle,
                "lock": self.store.config.lock,
                "outputs": self.outputs.borrow().iter().map(|o| [o.name.clone(), o.description.clone()]).collect::<Vec<_>>(),
                "rects": self.rects(),
                "pages": Page::ALL.iter().map(|page| {
                    (page.word().to_owned(), self.tree.rect_of(("page", page.word())).map(|r| json!([r.x, r.y, r.w, r.h])).unwrap_or(Value::Null))
                }).collect::<serde_json::Map<_, _>>(),
            })),
            Some(other) => Err(format!("no such command: {other}")),
            None => Err("no command".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_named_by_its_word_or_the_start_of_it() {
        assert_eq!(Page::named("notif"), Some(Page::Notifications));
        assert_eq!(Page::named("OSD"), Some(Page::Osd));
        assert_eq!(Page::named("look"), Some(Page::Look));
        assert_eq!(Page::named(""), None);
        assert_eq!(Page::named("sound"), None);
    }

    #[test]
    fn what_is_kept_reads_back_and_a_broken_file_is_the_defaults() {
        let kept = Kept {
            page: Page::Osd,
            size: (700, 500),
        };
        let text = serde_json::to_string(&kept).unwrap();
        assert_eq!(serde_json::from_str::<Kept>(&text).unwrap(), kept);
        assert_eq!(
            serde_json::from_str::<Kept>("{\"page\":\"osd\"}").unwrap().size,
            Kept::default().size
        );
        assert!(serde_json::from_str::<Kept>("{\"page\":\"nope\"}").is_err());
    }
}
