//! The launcher: in the middle of a screen, growing out of its search
//! line. Its tabs are its modes, each also reached by a prefix typed:
//! applications (with matching windows under them), windows; `>` runs what
//! follows, `?` searches the web for it, a lone `/` lists the modes. After
//! its own modes come those the config makes of scripts, each listing its
//! rows by a command. Return or a click uses the row chosen and closes it.
//! The arrows, pages, Tab, Ctrl+digit, Return and Escape are its own; the
//! rest goes to the search.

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

/// Its width, a row's height, the rows in sight, the search line, the tabs.
const WIDTH: f32 = 600.0;
const ROW: f32 = 48.0;
const ROWS: usize = 8;
const SEARCH: f32 = 56.0;
const TABS: f32 = 36.0;
const PAD: f32 = 8.0;
/// The line over the clipboard's rows, saying how its history is.
const SAID: f32 = 18.0;
/// Icons are drawn this many pixels across.
const ICON: u32 = 32;
/// Windows under the applications, at most.
const WINDOWS_UNDER: usize = 4;
/// Settings under them, at most.
const SETTINGS_UNDER: usize = 3;

/// What the launcher looks in: its tabs, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    Apps,
    Windows,
    Calc,
    Emoji,
    Files,
    Settings,
    Capture,
    Clipboard,
    Wallpaper,
    /// One made of scripts, by its place among those the config has.
    Custom(usize),
}

impl Mode {
    /// The launcher's own.
    pub const ALL: [Mode; 9] = [
        Mode::Apps,
        Mode::Windows,
        Mode::Calc,
        Mode::Emoji,
        Mode::Files,
        Mode::Settings,
        Mode::Capture,
        Mode::Clipboard,
        Mode::Wallpaper,
    ];

    /// Its own, then those made of scripts, `custom`.
    fn all(custom: &[Custom]) -> Vec<Mode> {
        Mode::ALL
            .into_iter()
            .chain((0..custom.len()).map(Mode::Custom))
            .collect()
    }

    /// One of `custom` is named as the config names it, its first letter a
    /// capital as the others' are.
    pub fn name(self, custom: &[Custom]) -> String {
        match self {
            Mode::Apps => "Apps".into(),
            Mode::Windows => "Windows".into(),
            Mode::Calc => "Calc".into(),
            Mode::Emoji => "Emoji".into(),
            Mode::Files => "Files".into(),
            Mode::Settings => "Settings".into(),
            Mode::Capture => "Capture".into(),
            Mode::Clipboard => "Clipboard".into(),
            Mode::Wallpaper => "Wallpaper".into(),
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

    /// What typed first goes to it: `/win `.
    pub fn prefix(self, custom: &[Custom]) -> String {
        match self {
            Mode::Apps => "/apps".into(),
            Mode::Windows => "/win".into(),
            Mode::Calc => "/calc".into(),
            Mode::Emoji => "/emoji".into(),
            Mode::Files => "/file".into(),
            Mode::Settings => "/set".into(),
            Mode::Capture => "/shot".into(),
            Mode::Clipboard => "/clip".into(),
            Mode::Wallpaper => "/wall".into(),
            Mode::Custom(at) => format!("/{}", custom.get(at).map_or("", |mode| mode.name.as_str())),
        }
    }

    fn icon(self, custom: &[Custom]) -> &'static str {
        match self {
            Mode::Apps => "apps",
            Mode::Windows => "screen",
            Mode::Calc => "calc",
            Mode::Emoji => "emoji",
            Mode::Files => "folder",
            Mode::Settings => "tune",
            Mode::Capture => "area",
            Mode::Clipboard => "clipboard",
            Mode::Wallpaper => "image",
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
    /// A lone `/`: the modes.
    Mode(Mode),
    /// A sum and what it comes to.
    Calc(String, String),
    Emoji(&'static emojis::Emoji),
    /// A file listed, by its place in the list.
    File(usize),
    /// One of the shell's own settings, by its place among them.
    Setting(usize),
    /// A line given to choose from, by its place.
    Line(usize),
    /// A screenshot or the recording, by its place among what is offered.
    Capture(usize),
    /// A line the mode of scripts shown listed, by its place.
    Listed(usize),
    /// A text copied, by its id in the history.
    Clip(u64),
    /// Something done to the history itself.
    ClipDo(ClipDo),
    /// A wallpaper file from `self.wallpapers`.
    Wallpaper(usize),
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
    Tab(Mode),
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
    /// The files under the folder set, listed once each time it opens:
    /// the last list is used till the next is there.
    files: std::sync::Arc<Vec<std::path::PathBuf>>,
    files_fresh: bool,
    ask_files: bool,
    /// A list being made now: not asked for again till it is there.
    files_listing: bool,
    /// The folder files are found in, as the config has it.
    pub files_root: String,
    /// A script's lines being chosen from, while they are.
    pub dmenu: Option<Dmenu>,
    /// The shell's own settings, read once each time it opens.
    settings: Option<Vec<crate::settings::Setting>>,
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

impl Launcher {
    /// Where it opens on a screen `width` by `height`: its search line,
    /// and all of it, a little above the middle.
    pub(super) fn rects(width: f32, height: f32) -> (Rect, Rect) {
        let tall = SEARCH + TABS + ROWS as f32 * ROW + 2.0 * PAD;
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
        self.files_fresh = false;
        self.settings = None;
        self.stop_listing();
        self.listed.clear();
        self.view = size;
        self.windows = windows;
        self.launches = Launches::load();
        self.mode = None;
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
                self.find();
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
    }

    /// The tab of the mode it is in: applications where none is chosen.
    fn tab(&self) -> Mode {
        self.mode.unwrap_or(Mode::Apps)
    }

    /// What is typed now: a prefix of a mode with a space after it goes to
    /// that mode, the rest kept as typed.
    fn typed(&mut self, text: String) {
        // A script's lines know no modes: all typed is looked for.
        if self.dmenu.is_some() {
            self.query = text;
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
            self.query = text[prefix + 1..].to_owned();
            // The search shows what is left: it is described anew.
            self.stale = true;
            // Its search is a new one, to type on in.
            self.focus_search = true;
        } else {
            self.query = text;
        }
        self.find();
    }

    /// The rows for what is typed now, in the mode it is in, the first
    /// chosen.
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
        self.rows = match self.tab() {
            Mode::Apps if query == "/" || (query.starts_with('/') && !query.contains(' ')) => Mode::all(&self.custom)
                .into_iter()
                .filter(|mode| mode.prefix(&self.custom).starts_with(&query))
                .map(Row::Mode)
                .collect(),
            Mode::Apps if query.starts_with('>') => vec![Row::Command(query[1..].trim().to_owned())],
            Mode::Apps if query.starts_with('?') => vec![Row::Web(query[1..].trim().to_owned())],
            Mode::Apps => {
                let mut rows: Vec<Row> = self.sum(&query).into_iter().collect();
                rows.extend(
                    search::search(self.apps.now(), &query, &self.launches, &[], &[], now())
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
                    // And the shell's own settings, once more than a letter is typed.
                    if query.chars().count() >= 2 {
                        rows.extend(
                            self.settings_found(&query)
                                .into_iter()
                                .take(SETTINGS_UNDER)
                                .map(Row::Setting),
                        );
                    }
                }
                rows
            }
            Mode::Windows => self.windows_found(&query).into_iter().map(Row::Window).collect(),
            Mode::Calc => self.sum(&query).into_iter().collect(),
            Mode::Emoji => self.emoji_found(&query).into_iter().map(Row::Emoji).collect(),
            Mode::Settings => self.settings_found(&query).into_iter().map(Row::Setting).collect(),
            Mode::Capture => {
                let lowered = query.to_lowercase();
                self.capture
                    .rows()
                    .iter()
                    .enumerate()
                    .filter(|(_, entry)| lowered.is_empty() || fit(&entry.name.to_lowercase(), &lowered) > 0)
                    .map(|(at, _)| Row::Capture(at))
                    .collect()
            }
            Mode::Clipboard => {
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
            Mode::Wallpaper => {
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
            Mode::Files => {
                if !self.files_fresh && !self.files_listing {
                    self.ask_files = true;
                    self.files_listing = true;
                }
                let files = self.files.clone();
                crate::files::found(&files, &query)
                    .into_iter()
                    .filter_map(|path| files.iter().position(|known| known == path))
                    .map(Row::File)
                    .collect()
            }
            Mode::Custom(at) => self.listed_found(at, &query),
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
        if self.tab() == Mode::Custom(at) {
            self.find();
            self.stale = true;
        }
    }

    /// Whether the list of the mode of scripts shown is being made now.
    fn waiting(&self) -> bool {
        matches!((self.tab(), &self.listing), (Mode::Custom(at), Some((whose, ..))) if at == *whose)
    }

    /// The line `at` of those the mode of scripts shown listed.
    fn line(&self, at: usize) -> Option<&modes::Line> {
        match self.tab() {
            Mode::Custom(mode) => self.listed.get(&mode)?.1.get(at),
            _ => None,
        }
    }

    /// The sum `query` is, worked out here, or by `qalc` as it answered;
    /// asked of `qalc` where this can't read it and it may.
    fn sum(&mut self, query: &str) -> Option<Row> {
        if let Some(value) = crate::calc::eval(query) {
            return Some(Row::Calc(query.to_owned(), crate::calc::show(value)));
        }
        if let Some((asked, answer)) = &self.qalc
            && asked == query
        {
            return Some(Row::Calc(query.to_owned(), answer.clone()));
        }
        if crate::calc::qalc_may(query) {
            self.ask_qalc = Some(query.to_owned());
        }
        None
    }

    /// Whether the files are to be listed now: once.
    pub fn take_files(&mut self) -> bool {
        std::mem::take(&mut self.ask_files)
    }

    /// The files listed: found among from now on.
    pub fn files_listed(&mut self, files: std::sync::Arc<Vec<std::path::PathBuf>>) {
        self.files = files;
        self.files_fresh = true;
        self.files_listing = false;
        if self.tab() == Mode::Files {
            self.find();
            self.stale = true;
        }
    }

    /// The clipboard's history changed: its rows are found again where
    /// they show, the choice staying where it was.
    pub fn clips_changed(&mut self) {
        if self.panel.open && self.dmenu.is_none() && self.tab() == Mode::Clipboard {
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

    /// The shell's own settings `query` finds, each of its words in their
    /// name, line, key or page; the best named first. Read once a time it
    /// opens.
    fn settings_found(&mut self, query: &str) -> Vec<usize> {
        let all = self
            .settings
            .get_or_insert_with(|| crate::settings::all(crate::config::dir()));
        let query = query.trim().to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        let mut found: Vec<(usize, u8)> = all
            .iter()
            .enumerate()
            .filter_map(|(at, setting)| {
                let text = format!(
                    "{} {} {} {}",
                    setting.name, setting.about, setting.key, setting.page_name
                )
                .to_lowercase();
                words
                    .iter()
                    .all(|word| text.contains(word))
                    .then(|| (at, fit(&setting.name.to_lowercase(), &query)))
            })
            .collect();
        found.sort_by_key(|found| std::cmp::Reverse(found.1));
        found.into_iter().map(|(at, _)| at).collect()
    }

    /// The emoji `query` fits by name or shortcode, best first; with
    /// nothing typed, the ones picked lately first, then all.
    fn emoji_found(&self, query: &str) -> Vec<&'static emojis::Emoji> {
        let query = query.to_lowercase();
        if query.is_empty() {
            let recent = self.launches.emoji.iter().filter_map(|known| emojis::get(known));
            let rest = emojis::iter().filter(|emoji| !self.launches.emoji.iter().any(|known| known == emoji.as_str()));
            return recent.chain(rest).collect();
        }
        let mut found: Vec<(&'static emojis::Emoji, u8)> = emojis::iter()
            .filter_map(|emoji| {
                let level = std::iter::once(emoji.name())
                    .chain(emoji.shortcodes())
                    .map(|field| fit(&field.to_lowercase(), &query))
                    .max()
                    .unwrap_or(0);
                (level >= 2).then_some((emoji, level))
            })
            .collect();
        found.sort_by_key(|found| std::cmp::Reverse(found.1));
        found.into_iter().map(|(emoji, _)| emoji).collect()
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

    /// Uses the row `at`: starts it, goes to it, or turns to its mode.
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
            Row::Calc(_, result) => Done::Copy(result),
            Row::Capture(at) => match self.capture.rows().into_iter().nth(at) {
                Some(entry) => Done::Shot(entry.ask),
                None => Done::Close,
            },
            Row::Listed(at) => {
                let (Mode::Custom(mode), Some(line)) = (self.tab(), self.line(at)) else {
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
            Row::Setting(at) => {
                let key = self
                    .settings
                    .as_ref()
                    .and_then(|all| all.get(at))
                    .map(|setting| setting.key.clone());
                match (key, std::env::current_exe()) {
                    (Some(key), Ok(me)) => Done::Start(Start::boxed(
                        "settings",
                        vec![me.to_string_lossy().into_owned(), "settings".into(), key],
                    )),
                    _ => Done::Close,
                }
            }
            Row::File(at) => match self.files.get(at) {
                Some(path) => Done::Start(Start::boxed(
                    "open",
                    vec!["xdg-open".into(), path.to_string_lossy().into_owned()],
                )),
                None => Done::Close,
            },
            Row::Emoji(emoji) => {
                self.launches.picked(emoji.as_str());
                self.launches.save();
                Done::Type(emoji.as_str().to_owned())
            }
            Row::Clip(id) => Done::Clip(ClipDo::Use(id)),
            Row::ClipDo(what) => Done::Clip(what),
            Row::Wallpaper(at) => match self.wallpapers.get(at) {
                Some(path) => Done::Wallpaper(path.clone()),
                None => Done::Close,
            },
        }
    }

    /// To the mode `mode`, what is typed kept.
    fn turn(&mut self, mode: Mode) {
        self.mode = Some(mode);
        // Its search is a new one, to type on in.
        self.focus_search = true;
        if self.query.starts_with('/') {
            self.query.clear();
        }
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
        if self.tab() != Mode::Wallpaper {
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
        if self.tab() == Mode::Wallpaper {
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
            Row::Emoji(_) | Row::Clip(_) | Row::Wallpaper(_) => unreachable!("shown above"),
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
                (None, self.tab().icon(&self.custom), line.text, sub)
            }
            Row::Setting(at) => {
                let setting =
                    self.settings
                        .as_ref()
                        .map(|all| all[at].clone())
                        .unwrap_or_else(|| crate::settings::Setting {
                            page: "",
                            page_name: "",
                            key: String::new(),
                            name: String::new(),
                            about: String::new(),
                        });
                let sub = format!("{} · {}", setting.page_name, setting.about);
                (None, "tune", setting.name, Some(sub))
            }
            Row::File(at) => {
                let path = &self.files[at];
                let own = if path.is_dir() { "folder" } else { "file" };
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let place = path.parent().map(crate::files::said);
                (None, own, name, place)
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
            Row::Command(command) => (None, "tune", format!("Run {command}"), Some("A command".into())),
            Row::Web(words) => (None, "search", format!("Search the web for {words}"), None),
            Row::Calc(sum, result) => (
                None,
                "calc",
                format!("= {result}"),
                Some(format!("{sum} · Return copies it")),
            ),
            Row::Mode(mode) => (
                None,
                mode.icon(&self.custom),
                mode.name(&self.custom),
                Some(format!("{} ", mode.prefix(&self.custom))),
            ),
        };
        let face = match icon.and_then(|icon| self.icon(&icon)) {
            Some(picture) => Face::Picture(picture),
            None => Face::Own(own),
        };
        (face, name, sub)
    }

    /// Its content: the search, the tabs, and a row for each found.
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
        let said = (self.dmenu.is_none() && self.tab() == Mode::Clipboard).then(|| self.clips_said());
        let rows_tall = ROWS as f32 * ROW - if said.is_some() { SAID + PAD } else { 0.0 };
        // A list still being made is not yet nothing.
        let empty = if self.waiting() {
            "Looking…"
        } else {
            match &said {
                Some(_) if self.query.trim().is_empty() => "Nothing copied yet",
                _ => "Nothing found",
            }
        };
        let tab = self.tab();
        let list = El::list(self.rows.len(), ROW, row)
            .choosing(Some(self.chosen), Msg::Pick, Msg::Pick)
            .empty(empty)
            .width(Size::Fill(1.0))
            .height(Size::Fixed(rows_tall))
            .key(("hits", tab));
        let prompt = self.dmenu.as_ref().map_or("Search", |dmenu| dmenu.prompt.as_str());
        let mut search = El::field(self.query.clone(), prompt, Some(Msg::Typed))
            .width(Size::Fill(1.0))
            .key(("search", self.mode));
        if self.dmenu.as_ref().is_some_and(|dmenu| dmenu.password) {
            search = search.password();
        }
        // With modes of scripts too, or more of its own than seven, all
        // named would not fit: the one chosen is named, the others show
        // their icons, named on a rest.
        let few = self.custom.is_empty() && Mode::ALL.len() <= 7;
        let tabs = El::row(
            2.0,
            Mode::all(&self.custom)
                .into_iter()
                .map(|mode| {
                    let name = mode.name(&self.custom);
                    let named = few || mode == tab;
                    let mut face = vec![El::icon(mode.icon(&self.custom)).ink(Ink::OnSurfaceVariant)];
                    if named {
                        face.push(El::text(name.clone(), Type::Label));
                    }
                    El::press(6.0, face, Some(Msg::Tab(mode)))
                        .selected(mode == tab)
                        .padding(Edges::xy(7.0, 6.0))
                        .key(("tab", mode))
                        .glide()
                        .tooltip(name)
                })
                .collect(),
        )
        .height(Size::Fixed(TABS - PAD));
        // A script's lines: no tabs, no other modes.
        let parts = if self.dmenu.is_some() {
            vec![search, list]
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
                .key(("body", tab));
            vec![search, tabs, body]
        };
        El::column(PAD, parts)
            .padding(Edges::all(PAD))
            .width(Size::Fill(1.0))
            .height(Size::Fill(1.0))
    }

    /// Input on its surface. The arrows and pages move the choice, Tab and
    /// Ctrl+digit the tab, Return uses the row chosen, Escape and a press
    /// off it close it; the rest is typed.
    pub fn input(&mut self, input: &Input) -> Done {
        if let Input::Key(key) = input
            && key.state != KeyState::Released
        {
            let last = self.rows.len().saturating_sub(1);
            let tabs = Mode::all(&self.custom);
            let tab = tabs.iter().position(|mode| *mode == self.tab()).unwrap_or(0);
            let count = tabs.len();
            let digit = match key.keysym {
                Keysym::_1 => Some(0),
                Keysym::_2 => Some(1),
                Keysym::_3 => Some(2),
                Keysym::_4 => Some(3),
                Keysym::_5 => Some(4),
                Keysym::_6 => Some(5),
                Keysym::_7 => Some(6),
                Keysym::_8 => Some(7),
                Keysym::_9 => Some(8),
                _ => None,
            };
            if key.mods.ctrl
                && self.dmenu.is_none()
                && let Some(mode) = digit.and_then(|at| tabs.get(at))
            {
                self.turn(*mode);
                return Done::Redraw;
            }
            let to = match key.keysym {
                Keysym::Down => Some((self.chosen + 1).min(last)),
                Keysym::Up => Some(self.chosen.saturating_sub(1)),
                Keysym::Page_Down => Some((self.chosen + ROWS).min(last)),
                Keysym::Page_Up => Some(self.chosen.saturating_sub(ROWS)),
                Keysym::Tab | Keysym::ISO_Left_Tab if self.dmenu.is_some() => return Done::Nothing,
                Keysym::Tab | Keysym::ISO_Left_Tab => {
                    let back = key.keysym == Keysym::ISO_Left_Tab || key.mods.shift;
                    let next = if back {
                        (tab + count - 1) % count
                    } else {
                        (tab + 1) % count
                    };
                    self.turn(tabs[next]);
                    return Done::Redraw;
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
                self.chosen = to;
                self.panel.tree.reveal_row(("hits", self.tab()), to);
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
                    self.panel.tree.reveal_row(("hits", self.tab()), 0);
                    self.stale = true;
                    done = Done::Redraw;
                }
                Msg::Pick(at) => return self.use_row(at),
                Msg::Tab(mode) => {
                    self.turn(mode);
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
        self.panel.render_with_opacity(frame, theme, opacity);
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
                Row::Calc(_, result) => format!("calc:{result}"),
                Row::Capture(at) => format!(
                    "shot:{}",
                    self.capture
                        .rows()
                        .get(*at)
                        .map_or_else(String::new, |entry| entry.ask.join(" "))
                ),
                Row::Emoji(emoji) => format!("emoji:{}", emoji.as_str()),
                Row::File(at) => format!("file:{}", self.files[*at].display()),
                Row::Line(at) => format!(
                    "line:{}",
                    self.dmenu.as_ref().map_or("", |dmenu| dmenu.lines[*at].as_str())
                ),
                Row::Setting(at) => format!(
                    "setting:{}",
                    self.settings.as_ref().map_or("", |all| all[*at].key.as_str())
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
            })
            .collect();
        let shape = self.panel.shape();
        serde_json::json!({
            "open": self.panel.open,
            "query": self.query,
            "mode": self.tab().name(&self.custom),
            "chosen": self.chosen,
            "hits": rows,
            "listing": self.listing.is_some(),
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
}
