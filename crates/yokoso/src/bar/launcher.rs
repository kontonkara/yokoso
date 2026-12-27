//! The launcher: in the middle of a screen, growing out of its search
//! line. Default search combines applications, inline math/conversions, and
//! matching open windows; `>` runs a shell command, `?` searches the web, and
//! `/` lists specialized modes (`/win`, `/calc`, `/emoji`, `/shot`, `/clip`,
//! `/wall`, plus custom script modes). Return or a click uses the chosen row;
//! Backspace on an empty query exits an active mode back to default search.

use std::{collections::HashMap, time::Duration};

use yokoso_ui::{
    Rect,
    app::{Frame, View},
    el::{Align, Edges, El, Ink, Size, Type},
    input::{Input, KeyState, Keysym},
    picture::Picture,
    text::Text,
    theme::Theme,
};

use crate::{
    apps::{self, App},
    config::Custom,
    icon_theme::Lookup,
    launch, modes,
    panel::Panel,
    search::{self, Hit, Launches, fit},
};

/// Its width, a row's height, the rows in sight, the search line.
const WIDTH: f32 = 600.0;
const ROW: f32 = 48.0;
const ROWS: usize = 8;
const SEARCH: f32 = 56.0;
const PAD: f32 = 8.0;
/// The line over the clipboard's rows, saying how its history is.
const SAID: f32 = 18.0;
/// Icons are drawn this many pixels across.
const ICON: u32 = 32;
/// Matching open windows shown under applications, at most.
const WINDOWS_UNDER: usize = 4;

/// Specialized slash-modes reached via `/prefix ` or launcher IPC.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    Windows,
    Calc,
    Emoji,
    Capture,
    Clipboard,
    Wallpaper,
    Processes,
    Color,
    Keys,
    Files,
    /// One made of scripts, by its place among those the config has.
    Custom(usize),
}

impl Mode {
    /// Built-in slash-modes.
    pub const ALL: [Mode; 10] = [
        Mode::Windows,
        Mode::Calc,
        Mode::Emoji,
        Mode::Capture,
        Mode::Clipboard,
        Mode::Wallpaper,
        Mode::Processes,
        Mode::Color,
        Mode::Keys,
        Mode::Files,
    ];

    /// Built-in modes, followed by script-backed custom modes.
    fn all(custom: &[Custom]) -> Vec<Mode> {
        Mode::ALL
            .into_iter()
            .chain((0..custom.len()).map(Mode::Custom))
            .collect()
    }

    /// Display name for the mode badge and `/` list.
    pub fn name(self, custom: &[Custom]) -> String {
        match self {
            Mode::Windows => "Windows".into(),
            Mode::Calc => "Calc".into(),
            Mode::Emoji => "Emoji".into(),
            Mode::Capture => "Capture".into(),
            Mode::Clipboard => "Clipboard".into(),
            Mode::Wallpaper => "Wallpaper".into(),
            Mode::Processes => "Processes".into(),
            Mode::Color => "Color".into(),
            Mode::Keys => "Keys".into(),
            Mode::Files => "Files".into(),
            Mode::Custom(at) => {
                let name = custom.get(at).map_or("", |mode| mode.name.as_str());
                let mut letters = name.chars();
                letters
                    .next()
                    .map(|first| first.to_uppercase().chain(letters).collect())
                    .unwrap_or_default()
            }
        }
    }

    /// Slash prefix that activates this mode (e.g. `/win`).
    pub fn prefix(self, custom: &[Custom]) -> String {
        match self {
            Mode::Windows => "/win".into(),
            Mode::Calc => "/calc".into(),
            Mode::Emoji => "/emoji".into(),
            Mode::Capture => "/shot".into(),
            Mode::Clipboard => "/clip".into(),
            Mode::Wallpaper => "/wall".into(),
            Mode::Processes => "/ps".into(),
            Mode::Color => "/color".into(),
            Mode::Keys => "/keys".into(),
            Mode::Files => "/files".into(),
            Mode::Custom(at) => format!("/{}", custom.get(at).map_or("", |mode| mode.name.as_str())),
        }
    }

    /// Short description shown in the `/` mode list.
    fn about(self, custom: &[Custom]) -> String {
        match self {
            Mode::Windows => "/win · Switch to an open window (Shift+Return closes)".into(),
            Mode::Calc => "/calc · Math and currency conversion".into(),
            Mode::Emoji => "/emoji · Search emoji, symbols, or u+codepoint (Shift+Return copies)".into(),
            Mode::Capture => "/shot · Screenshots and screen recording".into(),
            Mode::Clipboard => "/clip · Clipboard history (text and images)".into(),
            Mode::Wallpaper => "/wall · Browse and apply wallpapers".into(),
            Mode::Processes => "/ps · Inspect and terminate running user processes".into(),
            Mode::Color => "/color · Pick a pixel color from the screen".into(),
            Mode::Keys => "/keys · Browse niri keybindings (Return copies combo)".into(),
            Mode::Files => "/files · Search files in home (Shift+Return copies path, Ctrl+Return opens folder)".into(),
            Mode::Custom(_) => format!("{} · Custom mode", self.prefix(custom)),
        }
    }

    /// Placeholder text in the search field when this mode is active.
    fn prompt(self, custom: &[Custom]) -> String {
        match self {
            Mode::Windows => "Switch to window…".into(),
            Mode::Calc => "Math or currency (e.g. 100 usd to eur)…".into(),
            Mode::Emoji => "Search emoji, symbols, or u+hex…".into(),
            Mode::Capture => "Capture screen…".into(),
            Mode::Clipboard => "Search clipboard…".into(),
            Mode::Wallpaper => "Search wallpapers…".into(),
            Mode::Processes => "Filter processes by name or PID…".into(),
            Mode::Color => "Pick color or filter recent…".into(),
            Mode::Keys => "Filter keybindings by key, section, or action…".into(),
            Mode::Files => "Search files in home…".into(),
            Mode::Custom(_) => format!("Search {}…", self.name(custom)),
        }
    }

    fn icon(self, custom: &[Custom]) -> &'static str {
        match self {
            Mode::Windows => "screen",
            Mode::Calc => "calc",
            Mode::Emoji => "emoji",
            Mode::Capture => "area",
            Mode::Clipboard => "clipboard",
            Mode::Wallpaper => "image",
            Mode::Processes => "cpu",
            Mode::Color => "palette",
            Mode::Keys => "keyboard",
            Mode::Files => "folder",
            Mode::Custom(at) => custom
                .get(at)
                .and_then(|mode| modes::icon(&mode.icon))
                .unwrap_or("play"),
        }
    }
}

/// Lines to choose from, as a script asks with `yokoso dmenu`: where the
/// answer goes, what it says, and how it answers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dmenu {
    pub reply: std::path::PathBuf,
    pub lines: Vec<String>,
    pub prompt: String,
    /// Dots for what is typed, and no lines shown.
    pub password: bool,
    /// The line's number answered, not the line.
    pub index: bool,
    /// Only a line of them: what is typed alone is no answer.
    pub only_match: bool,
    /// The line chosen at first.
    pub select: Option<String>,
}

/// A window as niri has it, to find and go to.
#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    pub id: u64,
    pub title: String,
    pub app_id: String,
}

/// One row found.
#[derive(Clone, Debug, PartialEq)]
enum Row {
    App(Hit),
    Window(usize),
    /// `>` and what follows: run as a command.
    Command(String),
    /// `?` and what follows: looked up on the web.
    Web(String),
    /// A `/` prefix query: available slash-modes.
    Mode(Mode),
    /// A calculation or conversion: display title, subtext, value to copy.
    Calc {
        shown: String,
        about: String,
        copy: String,
    },
    Emoji(&'static emojis::Emoji),
    /// A Unicode symbol or explicit `u+XXXX` codepoint in `/emoji` mode.
    Symbol {
        glyph: String,
        name: String,
        code: String,
    },
    /// A line given to choose from, by its place.
    Line(usize),
    /// A screenshot or the recording, by its place among what is offered.
    Capture(usize),
    /// A line the mode of scripts shown listed, by its place.
    Listed(usize),
    /// A clipboard entry, by its id in the history.
    Clip(u64),
    /// Something done to the history itself.
    ClipDo(ClipDo),
    /// A wallpaper file from `self.wallpapers`.
    Wallpaper(usize),
    /// A running user process from `self.procs`.
    Proc(usize),
    /// Launch interactive screen color picker via niri IPC.
    ColorPick,
    /// A recently picked RGB color (Return copies `#rrggbb`, Shift+Return copies `rgb(...)`).
    ColorRecent([u8; 3]),
    /// A niri keybinding from `self.keys`.
    Key(usize),
    /// A file or directory match from `self.file_hits`.
    File(usize),
}

/// Snapshot of a running user process for `/ps` mode.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ProcInfo {
    pid: u32,
    name: String,
    cmdline: String,
    rss_mb: u64,
}

/// What is done to the clipboard's history from its rows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ClipDo {
    /// The entry of this id copied again, then closed.
    Use(u64),
    /// The entry of this id copied, launcher closed, and pasted into the focused window.
    Paste(u64),
    /// The entry of this id pinned or unpinned.
    Pin(u64),
    /// The entry of this id forgotten.
    Drop(u64),
    /// All of it forgotten.
    Clear,
    /// Paused, or going on.
    Pause,
}

/// What a row shows at its start.
#[derive(Clone)]
enum Face {
    Picture(Picture),
    Own(&'static str),
    Glyph(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Typed(String),
    Pick(usize),
    ClearMode,
}

/// What the launcher starts, kept until the compositor has said what
/// token its window may take the focus by.
#[derive(Debug, PartialEq)]
pub struct Start {
    app: App,
    action: Option<usize>,
    terminal: Vec<String>,
    /// What was typed for it, where the launch is kept: an application's.
    typed: Option<String>,
}

impl Start {
    /// `words` run as an application named `id` would be.
    fn boxed(id: &str, words: Vec<String>) -> Box<Self> {
        Box::new(Self {
            app: App {
                id: id.to_owned(),
                exec: words,
                ..App::default()
            },
            action: None,
            terminal: Vec::new(),
            typed: None,
        })
    }
}

/// What an input came to.
#[derive(Debug, PartialEq)]
pub enum Done {
    Nothing,
    Redraw,
    Close,
    /// Started once its activation token is there, and closed now.
    Start(Box<Start>),
    /// To niri: a window to go to, then closed.
    Focus(u64),
    /// To niri: close this window, keeping the launcher open.
    CloseWindow(u64),
    /// To the clipboard, then closed.
    Copy(String),
    /// To the clipboard and typed where the keys go next, then closed.
    Type(String),
    /// The answer to a script's lines, or none, then closed.
    Answer(Option<String>),
    /// Closed, then a screenshot or the recording, as `yokoso msg shot`
    /// takes it.
    Shot(Vec<String>),
    /// To the clipboard's history: done by the shell, which keeps it.
    Clip(ClipDo),
    /// Set a wallpaper path, then close.
    Wallpaper(std::path::PathBuf),
    /// Close the launcher and invoke niri's interactive `PickColor`.
    PickColor,
}

#[derive(Default)]
pub struct Launcher {
    pub panel: Panel<Msg>,
    apps: apps::Apps,
    icon_theme: Option<Lookup>,
    icons: HashMap<String, Option<Picture>>,
    launches: Launches,
    pub query: String,
    pub mode: Option<Mode>,
    pub wallpapers: Vec<std::path::PathBuf>,
    wall_thumbs: HashMap<std::path::PathBuf, Option<Picture>>,
    rows: Vec<Row>,
    pub chosen: usize,
    windows: Vec<Window>,
    /// What `qalc` made of what was typed, and what is to be asked of it.
    qalc: Option<(String, String)>,
    ask_qalc: Option<String>,
    /// Cached exchange rates for built-in currency conversion, loaded lazily.
    rates: Option<crate::currency::Rates>,
    rates_loaded: bool,
    rates_fetching: bool,
    rates_failed_at: Option<u64>,
    ask_rates: bool,
    /// Optional target currency code for single-currency shorthand (e.g. `"EUR"`).
    pub default_currency: String,
    /// Pinned and hidden desktop entry IDs from `[launcher]`.
    pub pinned: Vec<String>,
    pub hidden: Vec<String>,
    /// Running user processes populated when entering `/ps` mode.
    procs: Vec<ProcInfo>,
    /// Armed process kill confirmation `(pid, force_sigkill)`.
    confirm_kill: Option<(u32, bool)>,
    /// Recently picked screen colors (newest first) for `/color`.
    pub recent_colors: Vec<[u8; 3]>,
    /// Niri keybindings loaded on demand when entering `/keys` mode.
    keys: Vec<crate::keys::Bind>,
    /// Asynchronous file search state for `/files` mode.
    file_hits: Option<(String, Vec<crate::files::Hit>)>,
    file_searching: Option<(u64, String)>,
    file_searcher: crate::files::Searcher,
    ask_files: Option<crate::files::Ask>,
    /// A script's lines being chosen from, while they are.
    pub dmenu: Option<Dmenu>,
    /// The modes made of scripts, as the config has them.
    pub custom: Vec<Custom>,
    /// What the list of each said last, by its place, and what was typed as
    /// it was asked: none till it is there, each time it opens.
    listed: HashMap<usize, (String, Vec<modes::Line>)>,
    /// The list being made now: whose, its number, and what was typed.
    listing: Option<(usize, u64, String)>,
    lister: modes::Lister,
    ask_list: Option<modes::Ask>,
    /// The clipboard's history, the shell's own: read here, changed there.
    pub clips: std::rc::Rc<std::cell::RefCell<crate::clip::History>>,
    /// Whether the config has it remembering at all.
    pub clips_on: bool,
    stale: bool,
    /// The search takes the keys once it is laid out.
    focus_search: bool,
    /// What the search cut or copied, for the clipboard; and whether it
    /// asked to paste: taken by the shell after each input.
    pub clip: Option<String>,
    pub paste: bool,
    /// The screen's size it was last laid out for.
    view: (f32, f32),
    /// What runs a terminal application, and the web search's address with
    /// `%s` for the words, as the config has them.
    pub terminal: String,
    pub web: String,
    /// What may be captured now: the recording going on or not, a recorder
    /// there or not.
    pub capture: crate::shot::Offer,
}

/// Lists running user-space processes owned by the current effective UID,
/// sorted by resident memory descending.
fn list_user_processes() -> Vec<ProcInfo> {
    let my_pid = std::process::id();
    let my_uid = std::fs::read_to_string("/proc/self/status").ok().and_then(|text| {
        text.lines()
            .find(|l| l.starts_with("Uid:"))
            .and_then(|l| l.split_whitespace().nth(2).or_else(|| l.split_whitespace().nth(1)))
            .and_then(|s| s.parse::<u32>().ok())
    });
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        if pid == my_pid {
            continue;
        }
        let dir = entry.path();
        let Ok(raw_cmd) = std::fs::read(dir.join("cmdline")) else {
            continue;
        };
        if raw_cmd.is_empty() {
            continue;
        }
        let Ok(status) = std::fs::read_to_string(dir.join("status")) else {
            continue;
        };
        let mut name = String::new();
        let mut uid = None;
        let mut rss_kb = 0u64;
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("Name:") {
                name = rest.trim().to_owned();
            } else if let Some(rest) = line.strip_prefix("Uid:") {
                uid = rest
                    .split_whitespace()
                    .nth(1)
                    .or_else(|| rest.split_whitespace().next())
                    .and_then(|s| s.parse::<u32>().ok());
            } else if let Some(rest) = line.strip_prefix("VmRSS:") {
                rss_kb = rest
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(0);
            }
        }
        if my_uid.is_some() && uid != my_uid {
            continue;
        }
        let cmdline: String = raw_cmd
            .split(|&b| b == 0)
            .filter(|part| !part.is_empty())
            .map(|part| String::from_utf8_lossy(part))
            .collect::<Vec<_>>()
            .join(" ");
        if name.is_empty() {
            continue;
        }
        out.push(ProcInfo {
            pid,
            name,
            cmdline,
            rss_mb: rss_kb / 1024,
        });
    }
    out.sort_by(|a, b| b.rss_mb.cmp(&a.rss_mb).then_with(|| a.pid.cmp(&b.pid)));
    out
}

/// Formats `[r, g, b]` as `#rrggbb`, `rgb(r, g, b)`, and `hsl(h, s%, l%)`.
pub fn format_color([r, g, b]: [u8; 3]) -> (String, String, String) {
    let hex = format!("#{r:02x}{g:02x}{b:02x}");
    let rgb = format!("rgb({r}, {g}, {b})");
    let rf = f32::from(r) / 255.0;
    let gf = f32::from(g) / 255.0;
    let bf = f32::from(b) / 255.0;
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let l = (max + min) * 0.5;
    let d = max - min;
    let (h, s) = if d.abs() < 1e-6 {
        (0.0, 0.0)
    } else {
        let s = d / (1.0 - (2.0 * l - 1.0).abs());
        let mut h = if (max - rf).abs() < 1e-6 {
            ((gf - bf) / d) % 6.0
        } else if (max - gf).abs() < 1e-6 {
            (bf - rf) / d + 2.0
        } else {
            (rf - gf) / d + 4.0
        } * 60.0;
        if h < 0.0 {
            h += 360.0;
        }
        (h, s)
    };
    let hsl = format!(
        "hsl({:.0}, {:.0}%, {:.0}%)",
        h.round(),
        (s * 100.0).round(),
        (l * 100.0).round()
    );
    (hex, rgb, hsl)
}

/// Seconds since the epoch.
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Words as they go into an address: letters, digits and `-_.~` as they
/// are, a space as `+`, the rest by its bytes.
fn url_words(words: &str) -> String {
    let mut out = String::new();
    for byte in words.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Built-in typographic, math, arrow, currency, Greek, and keycap symbols
/// searchable alongside emoji in `/emoji` mode.
const SYMBOLS: &[(&str, &str, &str)] = &[
    ("\u{2014}", "Em dash", "dash long typography"),
    ("\u{2013}", "En dash", "dash range typography"),
    ("\u{2026}", "Horizontal ellipsis", "dots three"),
    ("\u{00b7}", "Middle dot", "interpunct dot separator"),
    ("\u{2022}", "Bullet", "dot list item"),
    ("\u{00ab}", "Left guillemet", "angle quote russian french"),
    ("\u{00bb}", "Right guillemet", "angle quote russian french"),
    ("\u{201c}", "Left double quotation mark", "smart quote open"),
    ("\u{201d}", "Right double quotation mark", "smart quote close"),
    ("\u{2018}", "Left single quotation mark", "smart apostrophe"),
    ("\u{2019}", "Right single quotation mark", "smart apostrophe"),
    ("\u{2192}", "Rightwards arrow", "arrow right ->"),
    ("\u{2190}", "Leftwards arrow", "arrow left <-"),
    ("\u{2191}", "Upwards arrow", "arrow up"),
    ("\u{2193}", "Downwards arrow", "arrow down"),
    ("\u{2194}", "Left right arrow", "arrow both <->"),
    ("\u{2197}", "North east arrow", "arrow diagonal up right"),
    ("\u{2198}", "South east arrow", "arrow diagonal down right"),
    ("\u{21d2}", "Rightwards double arrow", "implies => arrow"),
    ("\u{21d0}", "Leftwards double arrow", "implied by <= arrow"),
    ("\u{21d4}", "Left right double arrow", "iff <=> arrow"),
    ("\u{00b1}", "Plus-minus sign", "plus minus math +-"),
    ("\u{00d7}", "Multiplication sign", "times multiply cross math"),
    ("\u{00f7}", "Division sign", "divide math"),
    ("\u{2260}", "Not equal to", "neq != math"),
    ("\u{2248}", "Almost equal to", "approx ~= math"),
    ("\u{2264}", "Less-than or equal to", "leq <= math"),
    ("\u{2265}", "Greater-than or equal to", "geq >= math"),
    ("\u{221e}", "Infinity", "inf forever math"),
    ("\u{221a}", "Square root", "sqrt radical math"),
    ("\u{2211}", "N-ary summation", "sum sigma math"),
    ("\u{220f}", "N-ary product", "prod pi math"),
    ("\u{222b}", "Integral", "calculus math"),
    ("\u{2202}", "Partial differential", "partial derivative math"),
    ("\u{2207}", "Nabla", "gradient del math"),
    ("\u{2208}", "Element of", "in set member math"),
    ("\u{2209}", "Not an element of", "not in set math"),
    ("\u{2282}", "Subset of", "subset set math"),
    ("\u{222a}", "Union", "set union math"),
    ("\u{2229}", "Intersection", "set intersect math"),
    ("\u{2205}", "Empty set", "null void math"),
    ("\u{2200}", "For all", "universal quantifier logic math"),
    ("\u{2203}", "There exists", "existential quantifier logic math"),
    ("\u{00ac}", "Not sign", "negation logic math"),
    ("\u{2227}", "Logical and", "conjunction logic math"),
    ("\u{2228}", "Logical or", "disjunction logic math"),
    ("\u{00b0}", "Degree sign", "degrees temperature angle"),
    ("\u{2032}", "Prime", "feet minutes derivative"),
    ("\u{2033}", "Double prime", "inches seconds"),
    ("\u{2030}", "Per mille sign", "permille percent"),
    ("\u{00a0}", "No-break space", "nbsp whitespace"),
    ("\u{20ac}", "Euro sign", "currency eur"),
    ("\u{00a3}", "Pound sign", "currency gbp"),
    ("\u{00a5}", "Yen sign", "currency jpy cny"),
    ("\u{20bd}", "Ruble sign", "currency rub rouble"),
    ("\u{20b4}", "Hryvnia sign", "currency uah"),
    ("\u{20b9}", "Indian rupee sign", "currency inr"),
    ("\u{20bf}", "Bitcoin sign", "currency btc crypto"),
    ("\u{00a2}", "Cent sign", "currency cent"),
    ("\u{00a9}", "Copyright sign", "legal copy"),
    ("\u{00ae}", "Registered sign", "legal reg"),
    ("\u{2122}", "Trade mark sign", "legal tm"),
    ("\u{00a7}", "Section sign", "paragraph legal"),
    ("\u{00b6}", "Pilcrow sign", "paragraph"),
    ("\u{2020}", "Dagger", "footnote"),
    ("\u{2021}", "Double dagger", "footnote"),
    ("\u{2116}", "Numero sign", "number no"),
    ("\u{2713}", "Check mark", "tick done ok yes"),
    ("\u{2717}", "Ballot X", "cross fail no"),
    ("\u{2605}", "Black star", "star filled"),
    ("\u{2606}", "White star", "star outline"),
    ("\u{2318}", "Command key", "super meta macos"),
    ("\u{2325}", "Option key", "alt modifier"),
    ("\u{21e7}", "Shift key", "modifier"),
    ("\u{2303}", "Control key", "ctrl modifier"),
    ("\u{23ce}", "Return symbol", "enter key"),
    ("\u{232b}", "Erase to the left", "backspace key"),
    ("\u{238b}", "Broken circle arrow", "escape esc key"),
    ("\u{21e5}", "Rightwards tab arrow", "tab key"),
    ("\u{03b1}", "Greek small letter alpha", "alpha greek math"),
    ("\u{03b2}", "Greek small letter beta", "beta greek math"),
    ("\u{03b3}", "Greek small letter gamma", "gamma greek math"),
    ("\u{03b4}", "Greek small letter delta", "delta greek math"),
    ("\u{03b5}", "Greek small letter epsilon", "epsilon greek math"),
    ("\u{03b8}", "Greek small letter theta", "theta greek math"),
    ("\u{03bb}", "Greek small letter lambda", "lambda greek math"),
    ("\u{03bc}", "Greek small letter mu", "micro mu greek math"),
    ("\u{03c0}", "Greek small letter pi", "pi greek math"),
    ("\u{03c3}", "Greek small letter sigma", "sigma greek math"),
    ("\u{03c4}", "Greek small letter tau", "tau greek math"),
    ("\u{03c6}", "Greek small letter phi", "phi greek math"),
    ("\u{03c9}", "Greek small letter omega", "omega greek math"),
    ("\u{0394}", "Greek capital letter Delta", "delta greek math"),
    ("\u{03a9}", "Greek capital letter Omega", "ohm omega greek math"),
];

/// Parses an explicit Unicode codepoint query (`u+2014`, `U+1F680`, `0x2192`)
/// into a printable scalar character.
fn parse_codepoint(query: &str) -> Option<(char, String)> {
    let hex = query
        .strip_prefix("u+")
        .or_else(|| query.strip_prefix("U+"))
        .or_else(|| query.strip_prefix("0x"))
        .or_else(|| query.strip_prefix("0X"))?;
    if hex.is_empty() || hex.len() > 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(hex, 16).ok()?;
    let ch = char::from_u32(value)?;
    if ch.is_control() {
        return None;
    }
    Some((ch, format!("U+{value:04X}")))
}

/// Formats the `U+XXXX` codepoint tag for a single-character glyph.
fn codepoint_label(glyph: &str) -> String {
    glyph
        .chars()
        .next()
        .map(|ch| format!("U+{:04X}", ch as u32))
        .unwrap_or_default()
}

impl Launcher {
    /// Where it opens on a screen `width` by `height`: its search line,
    /// and all of it, a little above the middle.
    pub(super) fn rects(width: f32, height: f32) -> (Rect, Rect) {
        let tall = SEARCH + ROWS as f32 * ROW + 2.0 * PAD;
        let x = ((width - WIDTH) / 2.0).max(0.0);
        let y = ((height - tall) * 0.4).max(0.0);
        (
            Rect::new(x, y, WIDTH.min(width), SEARCH),
            Rect::new(x, y, WIDTH.min(width), tall),
        )
    }

    /// Opens with `text` typed, on a screen `size` across and down, the
    /// windows there are as `windows`.
    pub fn open(&mut self, size: (f32, f32), text: &str, windows: Vec<Window>) {
        self.dmenu = None;
        self.stop_listing();
        self.listed.clear();
        self.view = size;
        self.windows = windows;
        self.launches = Launches::load();
        self.mode = None;
        self.confirm_kill = None;
        self.procs.clear();
        self.keys.clear();
        self.file_hits = None;
        self.query = String::new();
        self.typed(text.to_owned());
        self.focus_search = true;
        if !self.panel.open {
            let (button, to) = Self::rects(size.0, size.1);
            self.panel.toggle(button, to);
        }
        self.stale = true;
    }

    /// Opens to choose among a script's lines, on a screen `size` across.
    pub fn open_dmenu(&mut self, size: (f32, f32), dmenu: Dmenu) {
        self.stop_listing();
        self.view = size;
        self.mode = None;
        self.confirm_kill = None;
        self.procs.clear();
        self.keys.clear();
        self.file_hits = None;
        self.query = String::new();
        let chosen = dmenu
            .select
            .as_ref()
            .and_then(|select| dmenu.lines.iter().position(|line| line == select));
        self.dmenu = Some(dmenu);
        self.find();
        self.chosen = chosen.unwrap_or(0);
        self.focus_search = true;
        if !self.panel.open {
            let (button, to) = Self::rects(size.0, size.1);
            self.panel.toggle(button, to);
        }
        self.stale = true;
    }

    /// Where the script's lines are to be answered, if any are waiting:
    /// taken, as they go unchosen or are answered.
    pub fn take_dmenu(&mut self) -> Option<std::path::PathBuf> {
        self.dmenu.take().map(|dmenu| dmenu.reply)
    }

    /// The windows as niri has them now: found again where it shows them.
    pub fn set_windows(&mut self, windows: Vec<Window>) {
        if windows != self.windows {
            self.windows = windows;
            if self.panel.open {
                let chosen = self.chosen;
                self.find();
                self.chosen = chosen.min(self.rows.len().saturating_sub(1));
                self.stale = true;
            }
        }
    }

    /// Closes back into its search line.
    pub fn close(&mut self) {
        self.stop_listing();
        if self.panel.open {
            let (button, to) = Self::rects(self.view.0, self.view.1);
            self.panel.toggle(button, to);
        }
    }

    /// No list is waited on any more: the one being made is stopped.
    fn stop_listing(&mut self) {
        self.lister.stop();
        self.listing = None;
        self.ask_list = None;
        self.file_searcher.stop();
        self.file_searching = None;
        self.ask_files = None;
    }

    /// What is typed now: a prefix of a mode with a space after it enters
    /// that mode, keeping the rest as the query.
    fn typed(&mut self, text: String) {
        // A script's lines know no modes: all typed is looked for.
        if self.dmenu.is_some() {
            self.query = text;
            self.find();
            return;
        }
        if let Some(rest) = text.strip_prefix("/apps ") {
            self.mode = None;
            self.query = rest.to_owned();
            self.stale = true;
            self.focus_search = true;
            self.find();
            return;
        }
        let mode = Mode::all(&self.custom).into_iter().find_map(|mode| {
            let prefix = mode.prefix(&self.custom);
            text.strip_prefix(prefix.as_str())
                .is_some_and(|rest| rest.starts_with(' '))
                .then_some((mode, prefix.len()))
        });
        if let Some((mode, prefix)) = mode {
            self.mode = Some(mode);
            self.confirm_kill = None;
            if mode == Mode::Processes {
                self.procs = list_user_processes();
            } else if mode == Mode::Keys {
                self.keys = crate::keys::load();
            }
            self.query = text[prefix + 1..].to_owned();
            // The search shows what is left: it is described anew.
            self.stale = true;
            // Its search is a new one, to type on in.
            self.focus_search = true;
        } else {
            self.confirm_kill = None;
            self.query = text;
        }
        self.find();
    }

    /// The rows for what is typed now, in the active mode (or default search),
    /// with the first row chosen.
    fn find(&mut self) {
        let query = self.query.trim().to_owned();
        if let Some(dmenu) = &self.dmenu {
            let lowered = query.to_lowercase();
            self.rows = if dmenu.password {
                Vec::new()
            } else {
                dmenu
                    .lines
                    .iter()
                    .enumerate()
                    .filter(|(_, line)| lowered.is_empty() || fit(&line.to_lowercase(), &lowered) > 0)
                    .map(|(at, _)| Row::Line(at))
                    .collect()
            };
            self.chosen = 0;
            return;
        }
        self.rows = match self.mode {
            None if query == "/" || (query.starts_with('/') && !query.contains(' ')) => Mode::all(&self.custom)
                .into_iter()
                .filter(|mode| mode.prefix(&self.custom).starts_with(&query))
                .map(Row::Mode)
                .collect(),
            None if query.starts_with('>') => vec![Row::Command(query[1..].trim().to_owned())],
            None if query.starts_with('?') => vec![Row::Web(query[1..].trim().to_owned())],
            None => {
                let mut rows: Vec<Row> = self.sum(&query).into_iter().collect();
                rows.extend(
                    search::search(
                        self.apps.now(),
                        &query,
                        &self.launches,
                        &self.pinned,
                        &self.hidden,
                        now(),
                    )
                    .into_iter()
                    .map(Row::App),
                );
                if !query.is_empty() {
                    rows.extend(
                        self.windows_found(&query)
                            .into_iter()
                            .take(WINDOWS_UNDER)
                            .map(Row::Window),
                    );
                }
                rows
            }
            Some(Mode::Windows) => self.windows_found(&query).into_iter().map(Row::Window).collect(),
            Some(Mode::Calc) => self.sum(&query).into_iter().collect(),
            Some(Mode::Emoji) => self.emoji_and_symbol_rows(&query),
            Some(Mode::Capture) => {
                let lowered = query.to_lowercase();
                self.capture
                    .rows()
                    .iter()
                    .enumerate()
                    .filter(|(_, entry)| lowered.is_empty() || fit(&entry.name.to_lowercase(), &lowered) > 0)
                    .map(|(at, _)| Row::Capture(at))
                    .collect()
            }
            Some(Mode::Clipboard) => {
                let history = self.clips.borrow();
                let mut rows: Vec<Row> = history
                    .found(&query)
                    .into_iter()
                    .map(|at| Row::Clip(history.list[at].id))
                    .collect();
                // With nothing typed, what is done to all of it, after it.
                if query.is_empty() && self.clips_on {
                    rows.push(Row::ClipDo(ClipDo::Pause));
                    if !history.list.is_empty() {
                        rows.push(Row::ClipDo(ClipDo::Clear));
                    }
                }
                rows
            }
            Some(Mode::Wallpaper) => {
                let lowered = query.to_lowercase();
                self.wallpapers
                    .iter()
                    .enumerate()
                    .filter(|(_, path)| {
                        lowered.is_empty()
                            || path
                                .file_name()
                                .and_then(|n| n.to_str())
                                .is_some_and(|name| fit(&name.to_lowercase(), &lowered) > 0)
                    })
                    .map(|(at, _)| Row::Wallpaper(at))
                    .collect()
            }
            Some(Mode::Processes) => {
                let lowered = query.to_lowercase();
                self.procs
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| {
                        lowered.is_empty()
                            || p.pid.to_string().contains(&lowered)
                            || fit(&p.name.to_lowercase(), &lowered) > 0
                            || fit(&p.cmdline.to_lowercase(), &lowered) > 0
                    })
                    .map(|(at, _)| Row::Proc(at))
                    .collect()
            }
            Some(Mode::Color) => {
                let lowered = query.to_lowercase();
                let mut rows = Vec::new();
                if lowered.is_empty() || "pick color from screen".contains(&lowered) {
                    rows.push(Row::ColorPick);
                }
                for &rgb in &self.recent_colors {
                    let (hex, rgb_s, hsl_s) = format_color(rgb);
                    if lowered.is_empty()
                        || hex.contains(&lowered)
                        || rgb_s.contains(&lowered)
                        || hsl_s.contains(&lowered)
                    {
                        rows.push(Row::ColorRecent(rgb));
                    }
                }
                rows
            }
            Some(Mode::Keys) => {
                let lowered = query.to_lowercase();
                if lowered.is_empty() {
                    (0..self.keys.len()).map(Row::Key).collect()
                } else {
                    let mut scored: Vec<(usize, u8)> = self
                        .keys
                        .iter()
                        .enumerate()
                        .filter_map(|(at, bind)| {
                            let score = fit(&bind.combo.to_lowercase(), &lowered)
                                .max(fit(&bind.title.to_lowercase(), &lowered))
                                .max(fit(&bind.action.to_lowercase(), &lowered))
                                .max(fit(&bind.section.to_lowercase(), &lowered));
                            (score > 0).then_some((at, score))
                        })
                        .collect();
                    scored.sort_by_key(|(_, score)| std::cmp::Reverse(*score));
                    scored.into_iter().map(|(at, _)| Row::Key(at)).collect()
                }
            }
            Some(Mode::Files) => self.files_found(&query),
            Some(Mode::Custom(at)) => self.listed_found(at, &query),
        };
        self.chosen = 0;
    }

    /// The rows of the mode of scripts `at` for `query`. A live one's list
    /// is asked with what is typed, anew as that changes, and its lines are
    /// the rows, the last ones till the next are there; another's is asked
    /// once each time it opens, and `query` finds among its lines.
    fn listed_found(&mut self, at: usize, query: &str) -> Vec<Row> {
        let Some(mode) = self.custom.get(at) else {
            return Vec::new();
        };
        let live = mode.live;
        let wanted = if live { query } else { "" };
        // Whether what it said, and what is on its way, is for these words.
        let have = self.listed.get(&at).map(|(typed, _)| typed == wanted);
        let coming = self
            .listing
            .as_ref()
            .filter(|(whose, ..)| *whose == at)
            .map(|(.., typed)| typed == wanted);
        match (have, coming) {
            (_, Some(true)) | (Some(true), None) => {}
            // Typed back to what it said: what is on its way is for other
            // words, and not to come over it.
            (Some(true), Some(false)) => self.stop_listing(),
            _ => {
                // Its first at once, the next a moment after the last key.
                let wait = if have.is_none() && coming.is_none() {
                    Duration::ZERO
                } else {
                    modes::SETTLE
                };
                let keep = if live { modes::MOST } else { modes::KEPT };
                let ask = self.lister.ask(&mode.name, &mode.list, wanted, wait, keep);
                self.listing = Some((at, ask.number(), wanted.to_owned()));
                self.ask_list = Some(ask);
            }
        }
        match self.listed.get(&at) {
            Some((_, lines)) if live => (0..lines.len().min(modes::MOST)).map(Row::Listed).collect(),
            Some((_, lines)) => modes::found(lines, query).into_iter().map(Row::Listed).collect(),
            None => Vec::new(),
        }
    }

    /// A list to make now, if one is asked for: once.
    pub fn take_list(&mut self) -> Option<modes::Ask> {
        self.ask_list.take()
    }

    /// A list made: its mode's rows from now on, if it is the one waited
    /// on still.
    pub fn listed(&mut self, listed: modes::Listed) {
        let Some((at, _, typed)) = self.listing.take_if(|(_, number, _)| *number == listed.number) else {
            return;
        };
        self.listed.insert(at, (typed, listed.lines));
        if self.mode == Some(Mode::Custom(at)) {
            self.find();
            self.stale = true;
        }
    }

    /// Asynchronous file search rows for `/files` mode.
    fn files_found(&mut self, query: &str) -> Vec<Row> {
        let have = self.file_hits.as_ref().map(|(typed, _)| typed == query);
        let coming = self.file_searching.as_ref().map(|(_, typed)| typed == query);
        match (have, coming) {
            (_, Some(true)) | (Some(true), None) => {}
            (Some(true), Some(false)) => {
                self.file_searcher.stop();
                self.file_searching = None;
                self.ask_files = None;
            }
            _ => {
                let wait = if have.is_none() && coming.is_none() {
                    Duration::ZERO
                } else {
                    crate::files::SETTLE
                };
                let ask = self.file_searcher.ask(query, wait);
                self.file_searching = Some((ask.number(), query.to_owned()));
                self.ask_files = Some(ask);
            }
        }
        match &self.file_hits {
            Some((_, hits)) => (0..hits.len()).map(Row::File).collect(),
            None => Vec::new(),
        }
    }

    /// Pending file search to spawn on a worker thread: once.
    pub fn take_files(&mut self) -> Option<crate::files::Ask> {
        self.ask_files.take()
    }

    /// Applies completed file search results if still awaited.
    pub fn files_loaded(&mut self, found: crate::files::Found) {
        let Some(_) = self.file_searching.take_if(|(number, _)| *number == found.number) else {
            return;
        };
        self.file_hits = Some((found.query, found.hits));
        if self.mode == Some(Mode::Files) {
            self.find();
            self.stale = true;
        }
    }

    /// Whether the list of the mode shown is being made now.
    fn waiting(&self) -> bool {
        matches!((self.mode, &self.listing), (Some(Mode::Custom(at)), Some((whose, ..))) if at == *whose)
            || (self.mode == Some(Mode::Files) && self.file_searching.is_some())
    }

    /// The line `at` of those the mode of scripts shown listed.
    fn line(&self, at: usize) -> Option<&modes::Line> {
        match self.mode {
            Some(Mode::Custom(mode)) => self.listed.get(&mode)?.1.get(at),
            _ => None,
        }
    }

    /// Evaluates arithmetic, built-in currency conversions, or falls back to
    /// `qalc` (units) where installed.
    fn sum(&mut self, query: &str) -> Option<Row> {
        if let Some(value) = crate::calc::eval(query) {
            let result = crate::calc::show(value);
            return Some(Row::Calc {
                shown: format!("= {result}"),
                about: format!("{query} · Return copies"),
                copy: result,
            });
        }
        if let Some(row) = self.currency_sum(query) {
            return Some(row);
        }
        if let Some((asked, answer)) = &self.qalc
            && asked == query
        {
            return Some(Row::Calc {
                shown: format!("= {answer}"),
                about: format!("{query} · Return copies"),
                copy: answer.clone(),
            });
        }
        if crate::calc::qalc_may(query) {
            self.ask_qalc = Some(query.to_owned());
        }
        None
    }

    /// Evaluates a currency conversion using cached exchange rates, requesting
    /// a lazy background refresh when the cache is missing or stale.
    fn currency_sum(&mut self, query: &str) -> Option<Row> {
        let mut req = crate::currency::parse(query, &self.default_currency, self.rates.as_ref());
        if !self.rates_loaded && req.is_some() {
            self.rates = crate::currency::Rates::load();
            self.rates_loaded = true;
            req = crate::currency::parse(query, &self.default_currency, self.rates.as_ref());
        }
        let req = req?;
        let ts = now();
        let needs_fetch = self.rates.as_ref().is_none_or(|r| r.is_stale(ts));
        let cooled_down = self.rates_failed_at.is_none_or(|at| ts.saturating_sub(at) >= 60);
        if needs_fetch && !self.rates_fetching && cooled_down {
            self.ask_rates = true;
            self.rates_fetching = true;
        }
        if let Some(rates) = &self.rates
            && let Some(conv) = crate::currency::convert(&req, rates)
        {
            return Some(Row::Calc {
                shown: conv.shown,
                about: conv.about,
                copy: conv.copy,
            });
        }
        if self.rates_fetching {
            return Some(Row::Calc {
                shown: "Fetching exchange rates…".into(),
                about: format!("{} \u{2192} {}", req.from, req.to),
                copy: String::new(),
            });
        }
        None
    }

    /// Whether a background exchange-rate fetch should be spawned now: once.
    pub fn take_rates(&mut self) -> bool {
        std::mem::take(&mut self.ask_rates)
    }

    /// Applies the result of a background exchange-rate fetch.
    pub fn set_rates(&mut self, rates: Option<crate::currency::Rates>) {
        self.rates_fetching = false;
        if let Some(rates) = rates {
            self.rates = Some(rates);
            self.rates_loaded = true;
            self.rates_failed_at = None;
            if self.panel.open {
                self.find();
                self.stale = true;
            }
        } else {
            self.rates_failed_at = Some(now());
            if self.panel.open {
                self.find();
                self.stale = true;
            }
        }
    }

    /// The clipboard's history changed: its rows are found again where
    /// they show, the choice staying where it was.
    pub fn clips_changed(&mut self) {
        if self.panel.open && self.dmenu.is_none() && self.mode == Some(Mode::Clipboard) {
            let chosen = self.chosen;
            self.find();
            self.chosen = chosen.min(self.rows.len().saturating_sub(1));
            self.stale = true;
        }
    }

    /// What is to be asked of `qalc` now, if anything: once.
    pub fn take_qalc(&mut self) -> Option<String> {
        self.ask_qalc.take()
    }

    /// `qalc`'s answer to `asked`: shown, if that is still what is typed.
    pub fn qalc_answered(&mut self, asked: String, answer: Option<String>) {
        if let Some(answer) = answer
            && self.query.trim() == asked
        {
            self.qalc = Some((asked, answer));
            self.find();
            self.stale = true;
        }
    }

    /// Emoji, built-in typographic/math symbols, and explicit `u+XXXX` codepoints.
    fn emoji_and_symbol_rows(&self, query: &str) -> Vec<Row> {
        let trimmed = query.trim();
        let lowered = trimmed.to_lowercase();
        if lowered.is_empty() {
            let mut rows = Vec::new();
            for known in &self.launches.emoji {
                if let Some(emoji) = emojis::get(known) {
                    rows.push(Row::Emoji(emoji));
                } else if let Some((glyph, name, _)) = SYMBOLS.iter().find(|(g, ..)| g == known) {
                    rows.push(Row::Symbol {
                        glyph: (*glyph).into(),
                        name: (*name).into(),
                        code: codepoint_label(glyph),
                    });
                } else if known.chars().count() == 1 {
                    rows.push(Row::Symbol {
                        glyph: known.clone(),
                        name: "Unicode character".into(),
                        code: codepoint_label(known),
                    });
                }
            }
            rows.extend(
                emojis::iter()
                    .filter(|emoji| !self.launches.emoji.iter().any(|known| known == emoji.as_str()))
                    .map(Row::Emoji),
            );
            return rows;
        }
        let mut rows = Vec::new();
        let mut exact_glyph = None;
        if let Some((ch, code)) = parse_codepoint(trimmed) {
            let glyph = ch.to_string();
            exact_glyph = Some(glyph.clone());
            let name = emojis::get(&glyph)
                .map(|e| e.name().to_owned())
                .or_else(|| SYMBOLS.iter().find(|(g, ..)| *g == glyph).map(|(_, n, _)| (*n).into()))
                .unwrap_or_else(|| "Unicode character".into());
            rows.push(Row::Symbol { glyph, name, code });
        }
        let mut symbols: Vec<(&'static str, &'static str, u8)> = SYMBOLS
            .iter()
            .filter(|(glyph, ..)| exact_glyph.as_deref() != Some(*glyph))
            .filter_map(|(glyph, name, tags)| {
                let code = codepoint_label(glyph).to_lowercase();
                let level = fit(&name.to_lowercase(), &lowered)
                    .max(fit(tags, &lowered))
                    .max(fit(&code, &lowered));
                (level >= 2).then_some((*glyph, *name, level))
            })
            .collect();
        symbols.sort_by_key(|s| std::cmp::Reverse(s.2));
        let mut emojis_hit: Vec<(&'static emojis::Emoji, u8)> = emojis::iter()
            .filter(|emoji| exact_glyph.as_deref() != Some(emoji.as_str()))
            .filter_map(|emoji| {
                let level = std::iter::once(emoji.name())
                    .chain(emoji.shortcodes())
                    .map(|field| fit(&field.to_lowercase(), &lowered))
                    .max()
                    .unwrap_or(0);
                (level >= 2).then_some((emoji, level))
            })
            .collect();
        emojis_hit.sort_by_key(|e| std::cmp::Reverse(e.1));
        // Interleave symbols and emoji by match score, prioritizing exact hits.
        let mut si = 0;
        let mut ei = 0;
        while si < symbols.len() || ei < emojis_hit.len() {
            let take_sym = match (symbols.get(si), emojis_hit.get(ei)) {
                (Some(s), Some(e)) => s.2 >= e.1,
                (Some(_), None) => true,
                _ => false,
            };
            if take_sym {
                let (glyph, name, _) = symbols[si];
                si += 1;
                rows.push(Row::Symbol {
                    glyph: glyph.into(),
                    name: name.into(),
                    code: codepoint_label(glyph),
                });
            } else {
                rows.push(Row::Emoji(emojis_hit[ei].0));
                ei += 1;
            }
        }
        rows
    }

    /// The windows `query` fits, best first; all of them for nothing typed.
    fn windows_found(&self, query: &str) -> Vec<usize> {
        let query = query.to_lowercase();
        let mut found: Vec<(usize, u8)> = self
            .windows
            .iter()
            .enumerate()
            .filter_map(|(at, window)| {
                if query.is_empty() {
                    return Some((at, 0));
                }
                let level = fit(&window.title.to_lowercase(), &query).max(fit(&window.app_id.to_lowercase(), &query));
                (level > 0).then_some((at, level))
            })
            .collect();
        found.sort_by_key(|found| std::cmp::Reverse(found.1));
        found.into_iter().map(|(at, _)| at).collect()
    }

    /// How the clipboard's history is, in a line over its rows.
    fn clips_said(&self) -> String {
        let history = self.clips.borrow();
        let kept = match history.list.len() {
            1 => "1 item kept".to_owned(),
            count => format!("{count} items kept"),
        };
        if !self.clips_on {
            "Off in the settings: nothing copied is kept".into()
        } else if history.paused {
            format!("Paused: nothing copied is kept · {kept}")
        } else {
            format!("{kept} · Return copies, Ctrl+Return pastes, Shift+Return forgets")
        }
    }

    /// The application of a hit, and its action if any.
    fn app_of(&self, hit: Hit) -> Option<(&App, Option<usize>)> {
        let apps = self.apps.last();
        match hit {
            Hit::App(app) => Some((apps.get(app)?, None)),
            Hit::Action(app, action) => Some((apps.get(app)?, Some(action))),
        }
    }

    /// The application a window is of, by its app id.
    fn app_of_window(&self, window: &Window) -> Option<&App> {
        let id = window.app_id.to_lowercase();
        self.apps.last().iter().find(|app| {
            app.id.to_lowercase() == id
                || app
                    .id
                    .rsplit('.')
                    .next()
                    .is_some_and(|short| short.to_lowercase() == id)
        })
    }

    /// Starts what a row chosen was to start, in a scope of its own,
    /// `token` given to its window; an application's launch is kept.
    pub fn start(&mut self, start: &Start, token: Option<&str>) {
        match launch::start(&start.app, start.action, &start.terminal, token) {
            Ok(()) => {
                if let Some(typed) = &start.typed {
                    self.launches.launched(&start.app.id, typed, now());
                    self.launches.save();
                }
            }
            Err(error) => tracing::warn!(%error, "not started"),
        }
    }

    /// Uses the row `at`: starts it, goes to it, or enters its mode.
    fn use_row(&mut self, at: usize) -> Done {
        let Some(row) = self.rows.get(at).cloned() else {
            return Done::Close;
        };
        match row {
            Row::App(hit) => {
                let Some((app, action)) = self.app_of(hit) else {
                    return Done::Close;
                };
                Done::Start(Box::new(Start {
                    app: app.clone(),
                    action,
                    terminal: launch::terminal(&self.terminal, self.apps.last()),
                    typed: Some(self.query.clone()),
                }))
            }
            Row::Window(window) => match self.windows.get(window) {
                Some(window) => Done::Focus(window.id),
                None => Done::Close,
            },
            Row::Command(command) if command.is_empty() => Done::Close,
            Row::Command(command) => Done::Start(Start::boxed("command", vec!["sh".into(), "-c".into(), command])),
            Row::Web(words) if words.is_empty() => Done::Close,
            Row::Web(words) => {
                let address = self.web.replace("%s", &url_words(&words));
                Done::Start(Start::boxed("web", vec!["xdg-open".into(), address]))
            }
            Row::Mode(mode) => {
                self.turn(mode);
                Done::Redraw
            }
            Row::Calc { copy, .. } if copy.is_empty() => Done::Nothing,
            Row::Calc { copy, .. } => Done::Copy(copy),
            Row::Capture(at) => match self.capture.rows().into_iter().nth(at) {
                Some(entry) => Done::Shot(entry.ask),
                None => Done::Close,
            },
            Row::Listed(at) => {
                let (Some(Mode::Custom(mode)), Some(line)) = (self.mode, self.line(at)) else {
                    return Done::Close;
                };
                match self.custom.get(mode) {
                    // With no command of its own, the row's value is copied.
                    Some(mode) if mode.run.trim().is_empty() => Done::Copy(line.value.clone()),
                    Some(mode) => {
                        modes::run(mode, &line.value, self.query.trim());
                        Done::Close
                    }
                    None => Done::Close,
                }
            }
            Row::Line(at) => {
                let answer = self.dmenu.as_ref().and_then(|dmenu| {
                    let line = dmenu.lines.get(at)?;
                    Some(if dmenu.index { at.to_string() } else { line.clone() })
                });
                Done::Answer(answer)
            }
            Row::Emoji(emoji) => {
                self.launches.picked(emoji.as_str());
                self.launches.save();
                Done::Type(emoji.as_str().to_owned())
            }
            Row::Symbol { glyph, .. } => {
                self.launches.picked(&glyph);
                self.launches.save();
                Done::Type(glyph)
            }
            Row::Clip(id) => Done::Clip(ClipDo::Use(id)),
            Row::ClipDo(what) => Done::Clip(what),
            Row::Wallpaper(at) => match self.wallpapers.get(at) {
                Some(path) => Done::Wallpaper(path.clone()),
                None => Done::Close,
            },
            Row::Proc(at) => self.signal_proc(at, false),
            Row::ColorPick => Done::PickColor,
            Row::ColorRecent(rgb) => Done::Copy(format_color(rgb).0),
            Row::Key(at) => match self.keys.get(at) {
                Some(bind) => Done::Copy(bind.combo.clone()),
                None => Done::Close,
            },
            Row::File(at) => match self.file_hits.as_ref().and_then(|(_, hits)| hits.get(at)) {
                Some(hit) => Done::Start(Start::boxed(
                    "files",
                    vec!["xdg-open".into(), hit.path.to_string_lossy().into_owned()],
                )),
                None => Done::Close,
            },
        }
    }

    /// Two-step confirmation to signal a process in `/ps` mode.
    fn signal_proc(&mut self, at: usize, force: bool) -> Done {
        let Some(proc) = self.procs.get(at) else {
            return Done::Nothing;
        };
        let pid = proc.pid;
        if self.confirm_kill == Some((pid, force)) {
            self.confirm_kill = None;
            let sig = if force { "-KILL" } else { "-TERM" };
            let _ = std::process::Command::new("kill")
                .args([sig, &pid.to_string()])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
            self.procs.retain(|p| p.pid != pid);
            let chosen = self.chosen;
            self.find();
            self.chosen = chosen.min(self.rows.len().saturating_sub(1));
            self.stale = true;
            return Done::Redraw;
        }
        self.confirm_kill = Some((pid, force));
        self.stale = true;
        Done::Redraw
    }

    /// Enters `mode`, clearing any `/` prefix typed so far.
    fn turn(&mut self, mode: Mode) {
        self.mode = Some(mode);
        self.confirm_kill = None;
        if mode == Mode::Processes {
            self.procs = list_user_processes();
        } else if mode == Mode::Keys {
            self.keys = crate::keys::load();
        }
        self.focus_search = true;
        if self.query.starts_with('/') {
            self.query.clear();
        }
        self.find();
        self.stale = true;
    }

    /// Exits an active mode back to default unified search.
    fn clear_mode(&mut self) {
        self.mode = None;
        self.stop_listing();
        self.focus_search = true;
        self.find();
        self.stale = true;
    }

    /// An icon by name or path, read once.
    fn icon(&mut self, name: &str) -> Option<Picture> {
        if let Some(known) = self.icons.get(name) {
            return known.clone();
        }
        let path = if name.starts_with('/') {
            Some(std::path::PathBuf::from(name))
        } else {
            self.icon_theme
                .get_or_insert_with(Lookup::desktop)
                .find(name, ICON, None)
        };
        let picture = path.and_then(|path| Picture::load(&path, ICON * 2));
        self.icons.insert(name.to_owned(), picture.clone());
        picture
    }

    pub fn take_wall_thumbs(&mut self) -> Vec<std::path::PathBuf> {
        if self.mode != Some(Mode::Wallpaper) {
            return Vec::new();
        }
        let mut missing = Vec::new();
        for path in &self.wallpapers {
            if !self.wall_thumbs.contains_key(path) {
                self.wall_thumbs.insert(path.clone(), None);
                missing.push(path.clone());
            }
        }
        missing
    }

    pub fn set_wall_thumb(&mut self, path: std::path::PathBuf, thumb: Option<Picture>) {
        self.wall_thumbs.insert(path, thumb);
        if self.mode == Some(Mode::Wallpaper) {
            self.stale = true;
        }
    }

    /// How the row `at` shows: its face, what it is, and a word under it.
    fn shows(&mut self, at: usize) -> (Face, String, Option<String>) {
        let Some(row) = self.rows.get(at).cloned() else {
            return (Face::Own("apps"), String::new(), None);
        };
        if let Row::Emoji(emoji) = row {
            let codes: Vec<&str> = emoji.shortcodes().collect();
            let sub = (!codes.is_empty()).then(|| format!(":{}:", codes.join(": :")));
            return (Face::Glyph(emoji.as_str().to_owned()), emoji.name().to_owned(), sub);
        }
        if let Row::Symbol { glyph, name, code } = row {
            return (Face::Glyph(glyph), name, Some(code));
        }
        if let Row::Clip(id) = row {
            let history = self.clips.borrow();
            let entry = history.list.iter().find(|entry| entry.id == id);
            let (face, name, sub) = entry.map_or_else(
                || (Face::Own("clipboard"), String::new(), String::new()),
                |entry| {
                    let about = crate::clip::about_entry(entry, now());
                    let sub = if entry.pinned {
                        format!("Pinned \u{b7} {about}")
                    } else {
                        about
                    };
                    let face = match &entry.thumb {
                        Some(pic) => Face::Picture(pic.clone()),
                        None => Face::Own("clipboard"),
                    };
                    (face, crate::clip::line(&entry.text), sub)
                },
            );
            return (face, name, Some(sub));
        }
        if let Row::Wallpaper(at) = row {
            let path = self.wallpapers.get(at);
            let name = path
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_owned();
            let sub = path.and_then(|p| p.parent()).map(|p| p.display().to_string());
            let face = path
                .and_then(|p| self.wall_thumbs.get(p))
                .and_then(|thumb| thumb.as_ref())
                .map_or(Face::Own("image"), |pic| Face::Picture(pic.clone()));
            return (face, name, sub);
        }
        let (icon, own, name, sub) = match row {
            Row::Emoji(_) | Row::Symbol { .. } | Row::Clip(_) | Row::Wallpaper(_) => unreachable!("shown above"),
            Row::ClipDo(what) => {
                let history = self.clips.borrow();
                match what {
                    ClipDo::Pause if history.paused => (
                        None,
                        "play",
                        "Resume".into(),
                        Some("What is copied is kept again".into()),
                    ),
                    ClipDo::Pause => (
                        None,
                        "pause",
                        "Pause".into(),
                        Some("Nothing copied is kept till it goes on".into()),
                    ),
                    _ => (
                        None,
                        "trash",
                        "Clear history".into(),
                        Some(format!("Forgets all {} kept", history.list.len())),
                    ),
                }
            }
            Row::Line(at) => {
                let line = self
                    .dmenu
                    .as_ref()
                    .and_then(|dmenu| dmenu.lines.get(at))
                    .cloned()
                    .unwrap_or_default();
                (None, "chevron-right", line, None)
            }
            Row::Listed(at) => {
                let line = self.line(at).cloned().unwrap_or_default();
                let sub = (!line.sub.is_empty()).then_some(line.sub);
                let icon = self.mode.map_or("play", |mode| mode.icon(&self.custom));
                (None, icon, line.text, sub)
            }
            Row::App(hit) => match self.app_of(hit) {
                Some((app, Some(number))) => {
                    let action = &app.actions[number];
                    (action.icon.clone(), "apps", action.name.clone(), Some(app.name.clone()))
                }
                Some((app, None)) => (
                    app.icon.clone(),
                    "apps",
                    app.name.clone(),
                    app.generic.clone().or_else(|| app.comment.clone()),
                ),
                None => (None, "apps", String::new(), None),
            },
            Row::Window(window) => {
                let window = self.windows[window].clone();
                let app = self.app_of_window(&window);
                let icon = app
                    .and_then(|app| app.icon.clone())
                    .or_else(|| Some(window.app_id.clone()));
                let sub = app.map_or_else(|| window.app_id.clone(), |app| app.name.clone());
                (icon, "screen", window.title.clone(), Some(format!("{sub} · window")))
            }
            Row::Capture(at) => match self.capture.rows().into_iter().nth(at) {
                Some(entry) => (None, entry.icon, entry.name, Some(entry.about)),
                None => (None, "area", String::new(), None),
            },
            Row::Command(command) => (None, "tune", format!("Run {command}"), Some("Shell command".into())),
            Row::Web(words) => (None, "search", format!("Search the web for {words}"), None),
            Row::Calc { shown, about, .. } => (None, "calc", shown, Some(about)),
            Row::Mode(mode) => (
                None,
                mode.icon(&self.custom),
                mode.name(&self.custom),
                Some(mode.about(&self.custom)),
            ),
            Row::Proc(at) => match self.procs.get(at) {
                Some(proc) => {
                    let sub = match self.confirm_kill {
                        Some((pid, false)) if pid == proc.pid => {
                            "Press Return again to terminate (SIGTERM) · Shift+Return to force kill".into()
                        }
                        Some((pid, true)) if pid == proc.pid => {
                            "Press Shift+Return again to force kill (SIGKILL)".into()
                        }
                        _ => format!("PID {} \u{b7} {} MiB \u{b7} {}", proc.pid, proc.rss_mb, proc.cmdline),
                    };
                    (None, "cpu", proc.name.clone(), Some(sub))
                }
                None => (None, "cpu", String::new(), None),
            },
            Row::ColorPick => (
                None,
                "palette",
                "Pick color from screen".into(),
                Some("Click any pixel on screen to copy #rrggbb".into()),
            ),
            Row::ColorRecent(rgb) => {
                let (hex, rgb_s, hsl_s) = format_color(rgb);
                (
                    None,
                    "palette",
                    hex,
                    Some(format!("{rgb_s} \u{b7} {hsl_s} \u{b7} Shift+Return copies RGB")),
                )
            }
            Row::Key(at) => match self.keys.get(at) {
                Some(bind) => {
                    let title = format!("{} \u{2014} {}", bind.combo, bind.title);
                    let mut sub_parts = Vec::new();
                    if !bind.section.is_empty() {
                        sub_parts.push(bind.section.as_str());
                    }
                    if !bind.action.is_empty() {
                        sub_parts.push(bind.action.as_str());
                    }
                    sub_parts.push("Return copies combo");
                    (None, "keyboard", title, Some(sub_parts.join(" \u{b7} ")))
                }
                None => (None, "keyboard", String::new(), None),
            },
            Row::File(at) => match self.file_hits.as_ref().and_then(|(_, hits)| hits.get(at)) {
                Some(hit) => (
                    None,
                    if hit.is_dir { "folder" } else { "file" },
                    hit.name.clone(),
                    Some(hit.parent.clone()),
                ),
                None => (None, "file", String::new(), None),
            },
        };
        let face = match icon.and_then(|icon| self.icon(&icon)) {
            Some(picture) => Face::Picture(picture),
            None => Face::Own(own),
        };
        (face, name, sub)
    }

    /// Its content: the search bar (with active mode chip if any) and results list.
    fn view(&mut self) -> El<Msg> {
        let rows: Vec<_> = (0..self.rows.len()).map(|at| self.shows(at)).collect();
        let rows = std::rc::Rc::new(rows);
        let icon_size = ICON as f32;
        let row = move |at: usize| {
            let (face, name, sub) = &rows[at];
            let icon = match face {
                Face::Picture(picture) => El::picture(picture.clone()),
                Face::Own(own) => El::icon(own).ink(Ink::OnSurfaceVariant),
                Face::Glyph(glyph) => El::text(glyph, Type::Headline),
            }
            .width(Size::Fixed(icon_size))
            .height(Size::Fixed(icon_size));
            let mut words = vec![El::text(name, Type::Body).ellipsis().width(Size::Fill(1.0))];
            if let Some(sub) = sub {
                words.push(
                    El::text(sub, Type::Small)
                        .ink(Ink::OnSurfaceVariant)
                        .ellipsis()
                        .width(Size::Fill(1.0)),
                );
            }
            El::row(12.0, vec![icon, El::column(2.0, words).width(Size::Fill(1.0))])
                .align(Align::Center)
                .padding(Edges::xy(12.0, 0.0))
                .width(Size::Fill(1.0))
        };
        // The clipboard's history says how it is above its rows.
        let said = (self.dmenu.is_none() && self.mode == Some(Mode::Clipboard)).then(|| self.clips_said());
        let rows_tall = ROWS as f32 * ROW - if said.is_some() { SAID + PAD } else { 0.0 };
        let empty = if self.waiting() {
            "Looking…"
        } else if self.mode == Some(Mode::Calc) && self.query.trim().is_empty() {
            "Type math or currency (e.g. 100 usd to eur)"
        } else if self.mode == Some(Mode::Keys) && self.keys.is_empty() {
            "No niri keybindings found"
        } else {
            match &said {
                Some(_) if self.query.trim().is_empty() => "Nothing copied yet",
                _ => "Nothing found",
            }
        };
        let list = El::list(self.rows.len(), ROW, row)
            .choosing(Some(self.chosen), Msg::Pick, Msg::Pick)
            .empty(empty)
            .width(Size::Fill(1.0))
            .height(Size::Fixed(rows_tall))
            .key(("hits", self.mode));
        let prompt = if let Some(dmenu) = &self.dmenu {
            dmenu.prompt.clone()
        } else if let Some(mode) = self.mode {
            mode.prompt(&self.custom)
        } else {
            "Search apps, math, or / for modes".into()
        };
        let mut search = El::field(self.query.clone(), prompt, Some(Msg::Typed))
            .width(Size::Fill(1.0))
            .key(("search", self.mode));
        if self.dmenu.as_ref().is_some_and(|dmenu| dmenu.password) {
            search = search.password();
        }
        let header = if self.dmenu.is_none()
            && let Some(mode) = self.mode
        {
            let badge = El::press(
                6.0,
                vec![
                    El::icon(mode.icon(&self.custom)).ink(Ink::OnSurface),
                    El::text(mode.name(&self.custom), Type::Label),
                ],
                Some(Msg::ClearMode),
            )
            .selected(true)
            .padding(Edges::xy(10.0, 6.0))
            .tooltip("Back to apps (Backspace)")
            .key(("mode-chip", mode));
            El::row(8.0, vec![badge, search])
                .align(Align::Center)
                .width(Size::Fill(1.0))
        } else {
            search
        };
        let parts = if self.dmenu.is_some() {
            vec![header, list]
        } else {
            let mut body_parts = Vec::new();
            if let Some(said) = said {
                body_parts.push(
                    El::text(&said, Type::Small)
                        .ink(Ink::OnSurfaceVariant)
                        .ellipsis()
                        .width(Size::Fill(1.0))
                        .height(Size::Fixed(SAID))
                        .key("clips-said"),
                );
            }
            body_parts.push(list);
            let body = El::column(PAD, body_parts)
                .stagger()
                .width(Size::Fill(1.0))
                .key(("body", self.mode));
            vec![header, body]
        };
        El::column(PAD, parts)
            .padding(Edges::all(PAD))
            .width(Size::Fill(1.0))
            .height(Size::Fill(1.0))
    }

    /// Input on its surface. Arrows/pages/Tab navigate rows (Tab enters a
    /// highlighted `/mode`), Backspace on an empty query exits an active mode,
    /// Return uses the chosen row, Escape or clicking outside closes.
    pub fn input(&mut self, input: &Input) -> Done {
        if let Input::Key(key) = input
            && key.state != KeyState::Released
        {
            let last = self.rows.len().saturating_sub(1);
            let to = match key.keysym {
                Keysym::BackSpace if self.dmenu.is_none() && self.mode.is_some() && self.query.is_empty() => {
                    self.clear_mode();
                    return Done::Redraw;
                }
                Keysym::Down => Some((self.chosen + 1).min(last)),
                Keysym::Up => Some(self.chosen.saturating_sub(1)),
                Keysym::Page_Down => Some((self.chosen + ROWS).min(last)),
                Keysym::Page_Up => Some(self.chosen.saturating_sub(ROWS)),
                Keysym::Tab | Keysym::ISO_Left_Tab if self.dmenu.is_some() => return Done::Nothing,
                Keysym::Tab | Keysym::ISO_Left_Tab => {
                    let back = key.keysym == Keysym::ISO_Left_Tab || key.mods.shift;
                    if !back && matches!(self.rows.get(self.chosen), Some(Row::Mode(_))) {
                        return self.use_row(self.chosen);
                    }
                    if self.rows.is_empty() {
                        return Done::Nothing;
                    }
                    Some(if back {
                        self.chosen.checked_sub(1).unwrap_or(last)
                    } else if self.chosen >= last {
                        0
                    } else {
                        self.chosen + 1
                    })
                }
                Keysym::p | Keysym::P if key.mods.ctrl && matches!(self.rows.get(self.chosen), Some(Row::Clip(_))) => {
                    let Some(Row::Clip(id)) = self.rows.get(self.chosen) else {
                        return Done::Nothing;
                    };
                    return Done::Clip(ClipDo::Pin(*id));
                }
                Keysym::Return | Keysym::KP_Enter
                    if key.mods.ctrl && matches!(self.rows.get(self.chosen), Some(Row::Clip(_))) =>
                {
                    let Some(Row::Clip(id)) = self.rows.get(self.chosen) else {
                        return Done::Nothing;
                    };
                    return Done::Clip(ClipDo::Paste(*id));
                }
                Keysym::Return | Keysym::KP_Enter
                    if key.mods.shift && matches!(self.rows.get(self.chosen), Some(Row::Clip(_))) =>
                {
                    let Some(Row::Clip(id)) = self.rows.get(self.chosen) else {
                        return Done::Nothing;
                    };
                    return Done::Clip(ClipDo::Drop(*id));
                }
                Keysym::Return | Keysym::KP_Enter
                    if key.mods.shift && matches!(self.rows.get(self.chosen), Some(Row::Window(_))) =>
                {
                    let Some(Row::Window(at)) = self.rows.get(self.chosen) else {
                        return Done::Nothing;
                    };
                    return match self.windows.get(*at) {
                        Some(window) => Done::CloseWindow(window.id),
                        None => Done::Nothing,
                    };
                }
                Keysym::Return | Keysym::KP_Enter
                    if key.mods.shift
                        && matches!(self.rows.get(self.chosen), Some(Row::Emoji(_) | Row::Symbol { .. })) =>
                {
                    let glyph = match self.rows.get(self.chosen) {
                        Some(Row::Emoji(emoji)) => emoji.as_str().to_owned(),
                        Some(Row::Symbol { glyph, .. }) => glyph.clone(),
                        _ => return Done::Nothing,
                    };
                    self.launches.picked(&glyph);
                    self.launches.save();
                    return Done::Copy(glyph);
                }
                Keysym::Return | Keysym::KP_Enter
                    if key.mods.shift && matches!(self.rows.get(self.chosen), Some(Row::Proc(_))) =>
                {
                    let Some(Row::Proc(at)) = self.rows.get(self.chosen) else {
                        return Done::Nothing;
                    };
                    return self.signal_proc(*at, true);
                }
                Keysym::Return | Keysym::KP_Enter
                    if key.mods.shift && matches!(self.rows.get(self.chosen), Some(Row::ColorRecent(_))) =>
                {
                    let Some(Row::ColorRecent(rgb)) = self.rows.get(self.chosen) else {
                        return Done::Nothing;
                    };
                    return Done::Copy(format_color(*rgb).1);
                }
                Keysym::Return | Keysym::KP_Enter
                    if key.mods.shift && matches!(self.rows.get(self.chosen), Some(Row::Key(_))) =>
                {
                    let Some(Row::Key(at)) = self.rows.get(self.chosen) else {
                        return Done::Nothing;
                    };
                    return match self.keys.get(*at) {
                        Some(bind) => Done::Copy(bind.action.clone()),
                        None => Done::Nothing,
                    };
                }
                Keysym::Return | Keysym::KP_Enter
                    if key.mods.shift && matches!(self.rows.get(self.chosen), Some(Row::File(_))) =>
                {
                    let Some(Row::File(at)) = self.rows.get(self.chosen) else {
                        return Done::Nothing;
                    };
                    return match self.file_hits.as_ref().and_then(|(_, hits)| hits.get(*at)) {
                        Some(hit) => Done::Copy(hit.path.to_string_lossy().into_owned()),
                        None => Done::Nothing,
                    };
                }
                Keysym::Return | Keysym::KP_Enter
                    if key.mods.ctrl && matches!(self.rows.get(self.chosen), Some(Row::File(_))) =>
                {
                    let Some(Row::File(at)) = self.rows.get(self.chosen) else {
                        return Done::Nothing;
                    };
                    return match self.file_hits.as_ref().and_then(|(_, hits)| hits.get(*at)) {
                        Some(hit) => {
                            let target = hit.path.parent().unwrap_or(&hit.path);
                            Done::Start(Start::boxed(
                                "files",
                                vec!["xdg-open".into(), target.to_string_lossy().into_owned()],
                            ))
                        }
                        None => Done::Nothing,
                    };
                }
                Keysym::Return | Keysym::KP_Enter => {
                    // Lines none fits, or a password: what is typed is the
                    // answer, where it may be.
                    if let Some(dmenu) = &self.dmenu
                        && (self.rows.is_empty() || dmenu.password)
                    {
                        let typed = (!dmenu.only_match || dmenu.password).then(|| self.query.clone());
                        return Done::Answer(typed.filter(|typed| !typed.is_empty() || dmenu.password));
                    }
                    return self.use_row(self.chosen);
                }
                Keysym::Escape => return Done::Close,
                _ => None,
            };
            if let Some(to) = to {
                if to != self.chosen {
                    self.confirm_kill = None;
                }
                self.chosen = to;
                self.panel.tree.reveal_row(("hits", self.mode), to);
                self.stale = true;
                return Done::Redraw;
            }
        }
        if let Input::Press { x, y, .. } = input
            && !self.panel.shape().contains(*x, *y)
        {
            return Done::Close;
        }
        let response = self.panel.tree.input(input);
        let mut done = if response.redraw { Done::Redraw } else { Done::Nothing };
        self.clip = response.copy;
        self.paste = response.paste;
        for message in response.messages {
            match message {
                Msg::Typed(text) => {
                    self.typed(text);
                    self.panel.tree.reveal_row(("hits", self.mode), 0);
                    self.stale = true;
                    done = Done::Redraw;
                }
                Msg::Pick(at) => return self.use_row(at),
                Msg::ClearMode => {
                    self.clear_mode();
                    done = Done::Redraw;
                }
            }
        }
        // A press on it took the keys off the search: they go back.
        let search = ("search", self.mode);
        if let Input::Release { .. } = input
            && self.panel.tree.state_of(search).is_none_or(|state| !state.editing)
        {
            self.focus_search = true;
            done = Done::Redraw;
        }
        done
    }

    pub fn update(&mut self, dt: f32, now: f64, theme: &Theme) -> bool {
        self.panel.update(dt, now, theme)
    }

    pub fn wake(&self) -> Option<std::time::Duration> {
        self.panel.wake()
    }

    pub fn layout(&mut self, view: &View, text: &mut Text, theme: &Theme) {
        self.view = (view.width, view.height);
        let search = ("search", self.mode);
        if self.stale {
            let content = self.view();
            self.panel.set(content);
            self.stale = false;
        }
        self.panel.layout(view, text, theme);
        if self.focus_search && self.panel.tree.rect_of(search).is_some() {
            self.panel.tree.focus_key(search);
            self.focus_search = false;
        }
    }

    pub fn render(&self, frame: &mut Frame, theme: &Theme, opacity: f32) {
        if self.panel.resting() {
            self.panel.render_card(frame, theme, opacity);
        } else {
            self.panel.render_with_opacity(frame, theme, opacity);
        }
    }

    /// What `msg dump` says of it.
    pub fn dump(&self) -> serde_json::Value {
        let rows: Vec<String> = self
            .rows
            .iter()
            .map(|row| match row {
                Row::App(hit) => match self.app_of(*hit) {
                    Some((app, Some(number))) => format!("{}/{}", app.id, app.actions[number].id),
                    Some((app, None)) => app.id.clone(),
                    None => String::new(),
                },
                Row::Window(at) => format!("window:{}", self.windows[*at].id),
                Row::Command(command) => format!("run:{command}"),
                Row::Web(words) => format!("web:{words}"),
                Row::Mode(mode) => format!("mode:{}", mode.name(&self.custom)),
                Row::Calc { copy, .. } => format!("calc:{copy}"),
                Row::Capture(at) => format!(
                    "shot:{}",
                    self.capture
                        .rows()
                        .get(*at)
                        .map_or_else(String::new, |entry| entry.ask.join(" "))
                ),
                Row::Emoji(emoji) => format!("emoji:{}", emoji.as_str()),
                Row::Symbol { glyph, .. } => format!("emoji:{glyph}"),
                Row::Line(at) => format!(
                    "line:{}",
                    self.dmenu.as_ref().map_or("", |dmenu| dmenu.lines[*at].as_str())
                ),
                Row::Listed(at) => format!("row:{}", self.line(*at).map_or("", |line| line.text.as_str())),
                Row::Clip(id) => {
                    let history = self.clips.borrow();
                    let entry = history.list.iter().find(|entry| entry.id == *id);
                    format!(
                        "clip:{}",
                        entry.map_or_else(String::new, |entry| crate::clip::line(&entry.text))
                    )
                }
                Row::ClipDo(ClipDo::Pause) => "do:pause".into(),
                Row::ClipDo(_) => "do:clear".into(),
                Row::Wallpaper(at) => format!(
                    "wall:{}",
                    self.wallpapers
                        .get(*at)
                        .and_then(|p| p.file_name())
                        .and_then(|n| n.to_str())
                        .unwrap_or("")
                ),
                Row::Proc(at) => self
                    .procs
                    .get(*at)
                    .map_or_else(String::new, |p| format!("ps:{}:{}", p.pid, p.name)),
                Row::ColorPick => "color:pick".into(),
                Row::ColorRecent(rgb) => format!("color:{}", format_color(*rgb).0),
                Row::Key(at) => self
                    .keys
                    .get(*at)
                    .map_or_else(String::new, |bind| format!("key:{}", bind.combo)),
                Row::File(at) => self
                    .file_hits
                    .as_ref()
                    .and_then(|(_, hits)| hits.get(*at))
                    .map_or_else(String::new, |hit| format!("file:{}", hit.name)),
            })
            .collect();
        let shape = self.panel.shape();
        let mode = self.mode.map_or_else(|| "Apps".into(), |mode| mode.name(&self.custom));
        serde_json::json!({
            "open": self.panel.open,
            "query": self.query,
            "mode": mode,
            "chosen": self.chosen,
            "hits": rows,
            "listing": self.listing.is_some() || self.file_searching.is_some(),
            "shape": [shape.x, shape.y, shape.w, shape.h],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn todo() -> Launcher {
        Launcher {
            custom: vec![
                Custom {
                    name: "todo".into(),
                    list: "true".into(),
                    ..Custom::default()
                },
                Custom {
                    name: "window".into(),
                    list: "true".into(),
                    icon: "file".into(),
                    ..Custom::default()
                },
            ],
            ..Launcher::default()
        }
    }

    fn lines(texts: &[&str]) -> Vec<modes::Line> {
        texts
            .iter()
            .map(|text| modes::Line {
                text: (*text).into(),
                sub: String::new(),
                value: format!("value of {text}"),
            })
            .collect()
    }

    #[test]
    fn the_words_of_its_own_modes_are_taken() {
        for mode in Mode::ALL {
            let word = mode.prefix(&[]);
            assert!(modes::TAKEN.contains(&word.trim_start_matches('/')), "{word}");
            let name = mode.name(&[]).to_lowercase();
            assert!(modes::TAKEN.contains(&name.as_str()), "{name}");
        }
    }

    #[test]
    fn modes_of_scripts_come_after_its_own_each_by_its_prefix() {
        let mut launcher = todo();
        let all = Mode::all(&launcher.custom);
        assert_eq!(all[..Mode::ALL.len()], Mode::ALL);
        assert_eq!(all[Mode::ALL.len()..], [Mode::Custom(0), Mode::Custom(1)]);
        assert_eq!(Mode::Custom(0).name(&launcher.custom), "Todo");
        assert_eq!(Mode::Custom(0).prefix(&launcher.custom), "/todo");
        assert_eq!(Mode::Custom(0).icon(&launcher.custom), "play");
        assert_eq!(Mode::Custom(1).icon(&launcher.custom), "file");
        // One whose name starts as one of its own does: told apart.
        launcher.typed("/window left".into());
        assert_eq!(
            (launcher.mode, launcher.query.as_str()),
            (Some(Mode::Custom(1)), "left")
        );
        launcher.typed("/todo ".into());
        assert_eq!((launcher.mode, launcher.query.as_str()), (Some(Mode::Custom(0)), ""));
        launcher.typed("/apps foo".into());
        assert_eq!((launcher.mode, launcher.query.as_str()), (None, "foo"));
    }

    #[test]
    fn a_mode_of_scripts_is_listed_once_and_what_is_typed_finds_among_its_lines() {
        let mut launcher = todo();
        launcher.typed("/todo ".into());
        let ask = launcher.take_list().expect("its list is asked for");
        assert!(launcher.rows.is_empty());
        launcher.listed(modes::Listed {
            number: ask.number(),
            lines: lines(&["Buy milk", "Call home", "Buy bread"]),
        });
        assert_eq!(launcher.rows, [Row::Listed(0), Row::Listed(1), Row::Listed(2)]);
        launcher.typed("buy".into());
        assert_eq!(launcher.rows, [Row::Listed(0), Row::Listed(2)]);
        assert!(launcher.take_list().is_none(), "asked again");
        assert_eq!(launcher.use_row(1), Done::Copy("value of Buy bread".into()));
    }

    #[test]
    fn a_list_no_longer_waited_on_is_not_taken() {
        let mut launcher = todo();
        launcher.typed("/todo ".into());
        let first = launcher.take_list().unwrap().number();
        // Another mode's asked for meanwhile: the first one's is old.
        launcher.typed("/window ".into());
        let second = launcher.take_list().unwrap().number();
        launcher.listed(modes::Listed {
            number: first,
            lines: lines(&["Buy milk"]),
        });
        assert!(launcher.rows.is_empty());
        launcher.listed(modes::Listed {
            number: second,
            lines: lines(&["Left"]),
        });
        assert_eq!(launcher.rows, [Row::Listed(0)]);
        // Back in the first, it is asked for again.
        launcher.turn(Mode::Custom(0));
        assert!(launcher.take_list().is_some());
    }

    #[test]
    fn a_live_mode_is_listed_anew_as_what_is_typed_changes() {
        let mut launcher = todo();
        launcher.custom[0].live = true;
        let texts = |launcher: &Launcher| -> Vec<String> {
            (0..launcher.rows.len())
                .filter_map(|at| launcher.line(at))
                .map(|line| line.text.clone())
                .collect()
        };
        launcher.typed("/todo ".into());
        // Its first at once, with what is typed: nothing yet.
        let first = launcher.take_list().unwrap();
        assert_eq!(first.asked(), ("", Duration::ZERO, modes::MOST));
        launcher.listed(modes::Listed {
            number: first.number(),
            lines: lines(&["Buy milk", "Call home"]),
        });
        assert_eq!(texts(&launcher), ["Buy milk", "Call home"]);
        // More typed: asked anew after a moment, the rows it has kept
        // till then, whatever is typed.
        launcher.typed("zy".into());
        let second = launcher.take_list().expect("asked anew");
        assert_eq!(second.asked(), ("zy", modes::SETTLE, modes::MOST));
        assert_eq!(texts(&launcher), ["Buy milk", "Call home"]);
        launcher.listed(modes::Listed {
            number: second.number(),
            lines: lines(&["Zyxw"]),
        });
        assert_eq!(texts(&launcher), ["Zyxw"]);
        // On, and back to what it has: the one on its way never comes
        // over it, and none is asked.
        launcher.typed("zyx".into());
        let third = launcher.take_list().unwrap();
        launcher.typed("zy".into());
        assert!(launcher.take_list().is_none());
        launcher.listed(modes::Listed {
            number: third.number(),
            lines: lines(&["Late"]),
        });
        assert_eq!(texts(&launcher), ["Zyxw"]);
        // One not live is asked with nothing, and all its lines kept.
        launcher.typed("/window le".into());
        assert_eq!(launcher.take_list().unwrap().asked(), ("", Duration::ZERO, modes::KEPT));
    }

    #[test]
    fn words_go_into_an_address_as_it_takes_them() {
        assert_eq!(url_words("rust & niri"), "rust+%26+niri");
        assert_eq!(url_words("ёж"), "%D1%91%D0%B6");
    }

    #[test]
    fn keys_mode_filters_and_copies_combo() {
        let mut launcher = Launcher {
            mode: Some(Mode::Keys),
            keys: vec![
                crate::keys::Bind {
                    combo: "Mod+T".into(),
                    title: "Open Terminal".into(),
                    action: "spawn kitty".into(),
                    section: "Apps".into(),
                },
                crate::keys::Bind {
                    combo: "Mod+Q".into(),
                    title: "Close window".into(),
                    action: "close-window".into(),
                    section: "Windows".into(),
                },
            ],
            ..Launcher::default()
        };
        launcher.typed("kitty".into());
        assert_eq!(launcher.rows, [Row::Key(0)]);
        assert_eq!(launcher.use_row(0), Done::Copy("Mod+T".into()));
    }

    #[test]
    fn emoji_mode_finds_unicode_codepoints_and_symbols() {
        assert_eq!(parse_codepoint("u+2014"), Some(('\u{2014}', "U+2014".into())));
        assert_eq!(parse_codepoint("U+1f680"), Some(('\u{1f680}', "U+1F680".into())));
        assert_eq!(parse_codepoint("0x2192"), Some(('\u{2192}', "U+2192".into())));
        assert_eq!(parse_codepoint("u+0000"), None, "control characters are skipped");
        assert_eq!(parse_codepoint("u+zzzz"), None);

        let mut launcher = Launcher {
            mode: Some(Mode::Emoji),
            ..Launcher::default()
        };
        launcher.typed("u+2014".into());
        assert_eq!(
            launcher.rows.first(),
            Some(&Row::Symbol {
                glyph: "\u{2014}".into(),
                name: "Em dash".into(),
                code: "U+2014".into(),
            })
        );
        launcher.typed("infinity".into());
        assert!(launcher.rows.iter().any(|row| matches!(
            row,
            Row::Symbol { glyph, .. } if glyph == "\u{221e}"
        )));
    }
}
