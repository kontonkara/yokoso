//! The settings window: a process of its own, `yokoso settings [page]`, that
//! changes the shell through `overrides.toml` only. A second call finds the
//! first on its socket: it turns to the page asked for and is raised.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use yokoso_ui::{
    Rect,
    app::{Frame, FrameTime, Output, Shell, Spec, Ui, View, WindowSpec},
    el::{Align, CardStyle, Edges, El, Ink, Size, Type, tree::Tree},
    input::Input,
    text::Text,
    theme::Theme,
};

use crate::config::{self, Config};

/// The app id it goes by, and finds itself by in niri.
pub const APP_ID: &str = "yokoso-settings";
/// Its socket's name, beside the shell's.
pub const SOCKET: &str = "yokoso-settings";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Page {
    #[default]
    Bar,
    Notifications,
    Osd,
    Look,
    About,
}

impl Page {
    pub const ALL: [Page; 5] = [Page::Bar, Page::Notifications, Page::Osd, Page::Look, Page::About];

    fn name(self) -> &'static str {
        match self {
            Page::Bar => "Bar",
            Page::Notifications => "Notifications",
            Page::Osd => "OSD",
            Page::Look => "Look & motion",
            Page::About => "About",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Page::Bar => "bar",
            Page::Notifications => "bell",
            Page::Osd => "volume",
            Page::Look => "palette",
            Page::About => "info",
        }
    }

    /// What it holds, a line under its name.
    fn about(self) -> &'static str {
        match self {
            Page::Bar => "Where the bar is, what is on it, and how its panels open.",
            Page::Notifications => "How long they show, quiet times, history and rules.",
            Page::Osd => "The pill that shows a change of volume, brightness or layout.",
            Page::Look => "Dark or light, the accent, and how things move.",
            Page::About => "The version, and where the config and the state are kept.",
        }
    }

    /// As the command line and the state file spell it.
    pub fn word(self) -> &'static str {
        match self {
            Page::Bar => "bar",
            Page::Notifications => "notifications",
            Page::Osd => "osd",
            Page::Look => "look",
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
}

pub struct Settings {
    config: Config,
    config_error: Option<String>,
    theme: Theme,
    tree: Tree<Msg>,
    /// The description is to be built anew before the next layout.
    stale: bool,
    kept: Kept,
    /// Too narrow for the pages' names: their icons alone.
    narrow: bool,
}

/// Narrower than this, logical pixels, the pages show by their icons.
const NARROW: f32 = 640.0;

impl Settings {
    pub fn new(config: Result<Config, String>, page: Option<Page>) -> Self {
        let mut kept = Kept::read();
        if let Some(page) = page {
            kept.page = page;
        }
        let (config, config_error) = match config {
            Ok(config) => (config, None),
            Err(error) => (Config::default(), Some(error)),
        };
        Self {
            theme: config.theme(),
            config,
            config_error,
            tree: Tree::default(),
            stale: true,
            narrow: kept.size.0 < NARROW as u32,
            kept,
        }
    }

    fn apply(&mut self, message: Msg) {
        match message {
            Msg::Page(page) => {
                self.kept.page = page;
                self.kept.write();
            }
        }
        self.stale = true;
    }

    /// The config as it now is: the window looks as the shell does.
    fn configure(&mut self, ui: &mut Ui<Self>, loaded: Result<Config, String>) {
        match loaded {
            Ok(config) => {
                self.config_error = None;
                if (&config.look, &config.motion) != (&self.config.look, &self.config.motion) {
                    self.theme = config.theme();
                }
                self.config = config;
            }
            Err(error) => self.config_error = Some(error),
        }
        self.stale = true;
        ui.dirty_all();
    }

    fn view(&self) -> El<Msg> {
        let sizes = &self.theme.sizes;
        let nav = El::column(
            4.0,
            Page::ALL
                .iter()
                .map(|page| {
                    let on = *page == self.kept.page;
                    let ink = if on { Ink::OnSurface } else { Ink::OnSurfaceVariant };
                    let mut inside = vec![El::icon(page.icon()).ink(ink)];
                    if !self.narrow {
                        inside.push(
                            El::text(page.name(), Type::Label)
                                .weight(if on { 600.0 } else { 500.0 })
                                .ink(ink),
                        );
                    }
                    let item = El::press(sizes.gap, inside, Some(Msg::Page(*page)))
                        .selected(on)
                        .padding(Edges::xy(sizes.pad, 0.0))
                        .width(Size::Fill(1.0))
                        .height(Size::Fixed(sizes.control + 8.0));
                    if self.narrow {
                        item.tooltip(page.name()).key(("page", page.word()))
                    } else {
                        item.key(("page", page.word()))
                    }
                })
                .collect(),
        )
        .width(Size::Fixed(if self.narrow { sizes.control + 8.0 + 4.0 } else { 200.0 }));
        let page = self.kept.page;
        let mut content = vec![
            El::text(page.name(), Type::Headline).weight(600.0),
            El::text(page.about(), Type::Body).ink(Ink::OnSurfaceVariant),
        ];
        if page == Page::About {
            content.push(self.about());
        }
        El::row(
            sizes.pad * 2.0,
            vec![
                nav,
                El::column(sizes.gap, content)
                    .align(Align::Start)
                    .width(Size::Fill(1.0))
                    .key("page"),
            ],
        )
        .align(Align::Start)
        .padding(Edges::all(sizes.pad * 1.5))
        .fill()
    }

    fn about(&self) -> El<Msg> {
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
        let dir = config::dir();
        El::card(
            CardStyle::Filled,
            None,
            sizes.gap,
            vec![
                line("Version", env!("CARGO_PKG_VERSION").into()),
                line("Config", dir.join(config::FILES[0]).display().to_string()),
                line("Changed here", dir.join(config::FILES[1]).display().to_string()),
                line(
                    "State",
                    crate::notes::Store::path()
                        .parent()
                        .map_or_else(String::new, |dir| dir.display().to_string()),
                ),
            ],
        )
        .padding(Edges::all(sizes.pad))
        .width(Size::Fill(1.0))
    }
}

impl Shell for Settings {
    type Key = ();
    type Message = Box<Result<Config, String>>;

    fn surfaces(&self, _: &[Output]) -> Vec<((), Spec)> {
        let spec = WindowSpec {
            title: "yokoso settings".into(),
            app_id: APP_ID.into(),
            size: self.kept.size,
        };
        vec![((), Spec::Window(spec))]
    }

    fn message(&mut self, ui: &mut Ui<Self>, loaded: Self::Message) {
        self.configure(ui, *loaded);
    }

    fn input(&mut self, ui: &mut Ui<Self>, key: (), input: &Input) {
        let response = self.tree.input(input);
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
        if let Some(text) = response.copy {
            ui.copy(text);
        }
        if response.paste {
            ui.paste(key);
        }
    }

    fn wake(&self, _: ()) -> Option<std::time::Duration> {
        self.tree.wake()
    }

    fn update(&mut self, _: (), time: &FrameTime) -> bool {
        self.tree.update(time.dt as f32, time.now, &self.theme)
    }

    fn layout(&mut self, _: (), view: &View, text: &mut Text) {
        self.kept.size = (view.width.round() as u32, view.height.round() as u32);
        if (view.width < NARROW) != self.narrow {
            self.narrow = view.width < NARROW;
            self.stale = true;
        }
        if self.stale {
            self.tree.set(self.view());
            self.stale = false;
        }
        if self.tree.needs_layout(view) {
            self.tree.layout(view, text, &self.theme);
        }
    }

    fn render(&self, _: (), frame: &mut Frame) {
        let view = frame.view();
        frame.fill(
            Rect::new(0.0, 0.0, view.width, view.height),
            0.0,
            self.theme.colors.surface_container,
        );
        self.tree.paint(frame, &self.theme);
    }

    fn closed(&mut self, ui: &mut Ui<Self>, _: ()) {
        self.kept.write();
        ui.quit();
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
                crate::niri::focus_own(APP_ID);
                Ok(json!(null))
            }
            Some("stats") => {
                let stats = ui.stats();
                Ok(json!({ "wakeups": stats.wakeups, "frames": stats.frames }))
            }
            Some("dump") => Ok(json!({
                "page": self.kept.page.word(),
                "size": self.kept.size,
                "dark": self.theme.palette.dark,
                "narrow": self.narrow,
                "config_error": self.config_error,
                "pages": Page::ALL.iter().map(|page| {
                    self.tree.rect_of(("page", page.word())).map(|r| [r.x, r.y, r.w, r.h])
                }).collect::<Vec<_>>(),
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
