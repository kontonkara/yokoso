//! The bar: a floating strip on the main screen, its parts at its start, in
//! its middle and at its end. Each part shows what the system says now and
//! changes the frame it hears of a change; at rest it draws nothing.

mod activation;
mod auth;
mod battery;
mod calendar;
mod capture;
mod clipboard;
pub mod clock;
mod control;
mod history;
mod idle;
pub mod keyboard;
mod launcher;
mod media;
mod mixer;
mod network;
mod night;
mod osd;
mod popup;
mod privacy;
mod session;
mod sound;
mod toasts;
mod tray;
mod workspaces;

use std::{cell::RefCell, collections::HashMap, time::Duration};

use serde_json::{Value, json};
use yokoso_ui::{
    Rect,
    app::{
        Anchor, Frame, FrameTime, KeyboardInteractivity, Layer, LayerSpec, Output, OutputId, Shell, Spec, Ui, View,
        WindowSpec,
    },
    calloop::timer::{TimeoutAction, Timer},
    el::{Align, Edges, El, Size, Type, tree::Tree},
    input::Input,
    motion::{Part, Spring},
    text::Text,
    theme::Theme,
};

use crate::{
    config::{Config, Edge, Module},
    mpris, niri, nm, notes, notify, pw, rfkill, shot, sni, upower,
};

/// What the bar's services send it.
pub enum Message {
    Config(Box<Result<Config, String>>),
    Niri(niri::Event),
    /// What `qalc` made of what the launcher asked of it.
    Qalc(String, Option<String>),
    /// The files under the launcher's folder, listed.
    Files(std::sync::Arc<Vec<std::path::PathBuf>>),
    /// The lines a mode of the launcher made of scripts listed.
    Listed(crate::modes::Listed),
    Power(upower::Power),
    Net(nm::Net),
    Airplane(bool),
    Sound(pw::Heard),
    Tray(sni::Said),
    Media(Vec<mpris::Playing>),
    MediaArt(String, Option<yokoso_ui::picture::Picture>),
    Notes(notify::Said),
    /// The backlight, a share of its most.
    Brightness(f32),
    /// A screen's wallpaper, made.
    Wallpaper(Box<crate::wallpaper::Loaded>),
    /// What a page of the control center heard from its service.
    Control(control::Heard),
    /// What polkit's authority asks, and what its helper says.
    Polkit(crate::polkit::Said),
    /// The activation token something waited for, or none.
    Token(activation::Waits, Option<String>),
    /// What logind says: lock, the machine is about to sleep.
    Logind(crate::logind::Said),
    /// What logind says it can do, for the session menu.
    SessionCan(crate::power_actions::Can),
    /// A screenshot saved, or the recorder ended.
    Shot(shot::Said),
    /// A copied image decoded on a worker thread.
    ClipImage {
        mime: String,
        bytes: Vec<u8>,
        width: u32,
        height: u32,
        thumb: yokoso_ui::picture::Picture,
    },
    /// A persisted clipboard image's thumbnail decoded on startup.
    ClipThumb(u64, yokoso_ui::picture::Picture),
    /// Failed systemd units (system and user).
    Units(Vec<String>),
}

/// What its parts send when used.
#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    /// To the workspace, to the window, and up (more) or down the workspaces.
    Workspace(u64),
    Window(u64),
    WorkspaceStep(f32),
    /// The layout before (more) or the next.
    LayoutStep(f32),
    /// What the config says a part opens on a click.
    Open(Module),
    /// The volume by wheel steps, up louder; muted or heard again.
    Volume(f32),
    Mute,
    /// The microphone by wheel steps, up louder; muted or heard again.
    MicVolume(f32),
    MicMute,
    /// To a tray item, by its address.
    TrayActivate(String),
    TraySecondary(String),
    TrayMenu(String),
    TrayScroll(String, f32),
    TrayDrawer,
    /// The clock: its calendar; a month on (more) or back; today.
    Calendar,
    CalendarStep(f32),
    CalendarToday,
    /// In a tray menu: a row chosen, a row that opens more, the way back.
    MenuPick(i32),
    MenuOpen(i32),
    MenuBack,
    /// The media player popup and controls.
    MediaPopup,
    MediaSelect(String),
    PlayPause,
    PrevTrack,
    NextTrack,
    MediaSeek(i64),
    MediaShuffle,
    MediaLoop,
    /// A toast: its default action, one of its buttons, closed, a reply being
    /// typed, the reply sent.
    /// The history: opened; quiet on or off; cleared, of an app's or all; an
    /// app folded or unfolded; one taken out; one's default action.
    History,
    Quiet,
    QuietStep(f32),
    HistoryClear(Option<String>),
    /// The settings window, at a page.
    Settings(&'static str),
    /// The session menu, from its part.
    Session,
    /// The launcher, from its part.
    Launcher,
    /// Clipboard bar button: opens `/clip `, middle-click toggles pause.
    Clipboard,
    ClipboardPause,
    /// Copy the list of failed systemd units to the clipboard.
    CopyUnits,
    HistoryFold(String),
    HistoryQuiet(String),
    HistoryUnquiet(String),
    HistoryRemove(u32),
    HistoryOpen(u32),
    ToastOpen(u32),
    ToastAction(u32, String),
    ToastClose(u32),
    ToastQuiet(u32, String),
    ToastDraft(u32, String),
    ToastReply(u32),
    /// The control center, and its pages.
    Control(control::Msg),
    /// The recording stopped, by its part.
    RecordStop,
}

/// Where a bar is: on a screen, or in a window of its own, to try it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    Screen(OutputId),
    Window,
    /// What opens from the bar on a screen: over all of it.
    Popup(OutputId),
    /// A strip just past the bar on a screen, the pointer going through it:
    /// where the bar's tooltips show, as the bar has no room for them.
    Tip(OutputId),
    /// The toasts' column at the top right of a screen.
    Toasts(OutputId),
    /// The OSD at the bottom of the main screen.
    Osd(OutputId),
    /// The launcher, in the middle of a screen, over all of it.
    Launcher(OutputId),
    /// The authentication dialog, in the middle of a screen, over all of it.
    Auth(OutputId),
    /// The wallpaper, behind everything on a screen.
    Wallpaper(OutputId),
    /// The dimming over a screen, with no input for a while.
    Dim(OutputId),
    /// The session menu, in the middle of a screen, over all of it.
    Session(OutputId),
    /// The wallpaper blurred, for niri to show behind its overview.
    Backdrop(OutputId),
}

/// Each bar's elements, and the description they were last built from.
#[derive(Default)]
struct Surface {
    tree: Tree<Msg>,
    built: u64,
    /// The active workspace's frame as it shows: x, y, width, height.
    frame: Option<[Spring; 4]>,
}

pub struct Bar {
    window: bool,
    config: Config,
    /// Why the config on disk is not the one in force, if it isn't.
    config_error: Option<String>,
    theme: Theme,
    /// Put away by `msg bar hide`.
    hidden: bool,
    surfaces: HashMap<Place, Surface>,
    /// Counts changes to what the bar says: a bar built under an older count
    /// is built anew.
    generation: u64,
    time: String,
    date: Option<String>,
    niri: niri::State,
    power: upower::Power,
    /// Low-battery warning stage sent so far: 0 none, 1 low, 2 critical.
    battery_warned: u8,
    net: nm::Net,
    /// Every radio blocked: airplane mode, as the system has it.
    airplane: bool,
    sound: pw::Sound,
    /// What records now.
    using: Vec<pw::Use>,
    /// The microphone, for whether it is muted.
    mic: pw::Sound,
    tray: Vec<sni::Item>,
    tray_drawer: bool,
    /// Where what the tray is asked goes.
    tray_asks: Option<async_channel::Sender<sni::Ask>>,
    media: Option<mpris::Playing>,
    media_players: Vec<mpris::Playing>,
    media_selected: Option<String>,
    media_art: Option<(String, Option<yokoso_ui::picture::Picture>)>,
    media_tick: Option<yokoso_ui::calloop::RegistrationToken>,
    media_asks: Option<async_channel::Sender<mpris::Ask>>,
    /// Notifications: what is kept of them, whether this is their server now,
    /// and where what is done with them goes back to their apps.
    notes: notes::Store,
    /// When timed Do Not Disturb ends, if a timer is active.
    quiet_until: Option<std::time::Instant>,
    quiet_gen: u64,
    serving: bool,
    notes_asks: Option<async_channel::Sender<notify::Ask>>,
    /// The toasts, the screen they show on, replies being typed in them, and
    /// when each is to go (monotonic seconds) or, while the pointer is on
    /// it, how long it has left.
    toasts: toasts::Toasts,
    toasts_on: Option<OutputId>,
    toast_notes: HashMap<u32, notify::Notification>,
    /// The toast last pressed: where keys go, as to its reply field.
    toast_keys: Option<u32>,
    /// The keyboard is with the toasts' column: a reply being typed.
    toast_typing: bool,
    /// The launcher, and the screen it shows on while it does.
    launcher: launcher::Launcher,
    launcher_on: Option<OutputId>,
    /// The authentication dialog, and the screen it shows on while it does.
    auth: auth::Auth,
    auth_on: Option<OutputId>,
    /// The night light: its state and what keeps it going.
    night: night::Light,
    wallpaper: crate::wallpaper::Wallpaper,
    /// The idle steps as they stand, and where what logind is asked goes.
    idle: crate::idle::Idle,
    logind: Option<async_channel::Sender<crate::logind::Ask>>,
    /// The session menu, and the screen it shows on while it does.
    session: session::Session,
    session_on: Option<OutputId>,
    /// Screenshots asked for, and the recording going on.
    shot: shot::Shot,
    /// The clipboard's history.
    clips: clipboard::Clips,
    backdrop: crate::wallpaper::Wallpaper,
    wallpaper_timer: Option<yokoso_ui::calloop::RegistrationToken>,
    /// The OSD, the screen it shows on, until when (monotonic seconds); the
    /// brightness as last heard.
    osd: osd::Osd,
    osd_on: Option<OutputId>,
    /// Where the bar's own menu was asked for, on the screen.
    menu_here: Option<Rect>,
    osd_until: f64,
    brightness: Option<f32>,
    /// The apps folded away in the history.
    folded: std::collections::HashSet<String>,
    /// Apps whose non-critical toasts are muted for this session.
    quiet_apps: std::collections::HashMap<String, history::AppQuiet>,
    quiet_apps_timer: Option<yokoso_ui::calloop::RegistrationToken>,
    ws_icons: HashMap<String, Option<yokoso_ui::picture::Picture>>,
    ws_lookup: Option<crate::icon_theme::Lookup>,
    units: Vec<String>,
    drafts: HashMap<u32, String>,
    due: HashMap<u32, f64>,
    left: HashMap<u32, f64>,
    /// When the pinned toast, the pointer off it, is let go.
    release_at: f64,
    /// The panel open now, or closing.
    popup: Option<popup::Popup>,
    /// The control center: what its pages keep.
    control: control::Control,
    /// The screen whose bar has a tooltip to show, and so a strip for it.
    tip: Option<OutputId>,
    /// Whether a timer looks after the strip, to take it away.
    tip_watched: bool,
    /// Which service last changed it, and how often each had the bar redrawn:
    /// what draws at rest, when something does.
    cause: &'static str,
    redrawn: std::collections::BTreeMap<&'static str, u64>,
    /// The clock's timer, armed anew when its format changes.
    clock_timer: Option<yokoso_ui::calloop::RegistrationToken>,
    /// A tray menu asked for, on this screen: it opens as it comes.
    menu_asked: Option<(OutputId, String)>,
    /// Each screen's connector and logical width, as the surfaces were asked
    /// for: what a bar there shows depends on it.
    screens: RefCell<HashMap<OutputId, (String, f32, f32)>>,
}

/// The window's size, to try the bar beside the session.
const WINDOW_WIDTH: u32 = 1280;

/// How tall the strip for tooltips is: a line of them, and room.
const TIP_TALL: f32 = 32.0;
/// How long a toast stays pinned, the pointer off it: across the
/// gap between two it is back.
const RELEASE: f64 = 0.4;

impl Bar {
    pub fn new(window: bool, config: Config) -> Self {
        let (time, date) = clock::says(&clock::now(), &config.bar.clock);
        let theme = config.theme();
        let night = night::Light::new(&config.night);
        Self {
            window,
            config,
            config_error: None,
            theme,
            hidden: false,
            surfaces: HashMap::new(),
            generation: 0,
            time,
            date,
            niri: niri::State::default(),
            power: upower::Power::default(),
            battery_warned: 0,
            net: nm::Net::default(),
            airplane: false,
            sound: pw::Sound::default(),
            using: Vec::new(),
            mic: pw::Sound::default(),
            tray: Vec::new(),
            tray_drawer: false,
            tray_asks: None,
            media: None,
            media_players: Vec::new(),
            media_selected: None,
            media_art: None,
            media_tick: None,
            media_asks: None,
            notes: notes::Store::open(notes::Store::path()),
            quiet_until: None,
            quiet_gen: 0,
            serving: false,
            notes_asks: None,
            toasts: toasts::Toasts::default(),
            toasts_on: None,
            toast_notes: HashMap::new(),
            toast_keys: None,
            toast_typing: false,
            launcher: launcher::Launcher::default(),
            launcher_on: None,
            auth: auth::Auth::default(),
            auth_on: None,
            night,
            wallpaper: crate::wallpaper::Wallpaper::default(),
            idle: crate::idle::Idle::default(),
            logind: None,
            session: session::Session::default(),
            session_on: None,
            shot: shot::Shot::default(),
            clips: clipboard::Clips::default(),
            backdrop: crate::wallpaper::Wallpaper::blurred(),
            wallpaper_timer: None,
            folded: std::collections::HashSet::new(),
            quiet_apps: std::collections::HashMap::new(),
            quiet_apps_timer: None,
            ws_icons: HashMap::new(),
            ws_lookup: None,
            units: Vec::new(),
            osd: osd::Osd::default(),
            osd_on: None,
            menu_here: None,
            osd_until: 0.0,
            brightness: None,
            drafts: HashMap::new(),
            due: HashMap::new(),
            left: HashMap::new(),
            release_at: 0.0,
            popup: None,
            control: control::Control::default(),
            tip: None,
            tip_watched: false,
            cause: "start",
            redrawn: std::collections::BTreeMap::new(),
            clock_timer: None,
            menu_asked: None,
            screens: RefCell::default(),
        }
    }

    /// Starts its services, and its clock: from now on it wakes only when
    /// what it says changes.
    pub fn start(ui: &mut Ui<Self>, bar: &mut Self) {
        bar.clipboard_apply(ui);
        let sender = ui.sender();
        niri::listen(move |event| sender.send(Message::Niri(event)).is_ok());
        let sender = ui.sender();
        upower::listen(move |power| sender.send(Message::Power(power)).is_ok());
        let sender = ui.sender();
        nm::listen(move |net| sender.send(Message::Net(net)).is_ok());
        let sender = ui.sender();
        rfkill::listen(move |airplane| sender.send(Message::Airplane(airplane)).is_ok());
        let sender = ui.sender();
        pw::listen(move |sound| sender.send(Message::Sound(sound)).is_ok());
        let sender = ui.sender();
        bar.tray_asks = Some(sni::listen(move |said| sender.send(Message::Tray(said)).is_ok()));
        let sender = ui.sender();
        bar.notes_asks = Some(notify::listen(move |said| sender.send(Message::Notes(said)).is_ok()));
        let sender = ui.sender();
        crate::backlight::listen(move |level| sender.send(Message::Brightness(level)).is_ok());
        let sender = ui.sender();
        crate::units::listen(move |failed| sender.send(Message::Units(failed)).is_ok());
        let sender = ui.sender();
        bar.media_asks = Some(mpris::listen(move |playing| {
            sender.send(Message::Media(playing)).is_ok()
        }));
        control::start(ui, bar);
        if bar.config.polkit.enabled {
            let sender = ui.sender();
            crate::polkit::listen(move |said| sender.send(Message::Polkit(said)).is_ok());
        }
        let sender = ui.sender();
        bar.wallpaper
            .start(move |loaded| sender.send(Message::Wallpaper(Box::new(loaded))).is_ok());
        bar.idle_start(ui);
        bar.shot_start(ui);
        let sender = ui.sender();
        bar.backdrop
            .start(move |loaded| sender.send(Message::Wallpaper(Box::new(loaded))).is_ok());
        bar.arm_clock(ui);
        bar.arm_wallpaper_slideshow(ui);
        bar.night_start(ui);
    }

    /// The clock's timer, anew: at its next change, as its format has it now.
    fn arm_clock(&mut self, ui: &mut Ui<Self>) {
        if let Some(old) = self.clock_timer.take() {
            ui.handle().remove(old);
        }
        let first = clock::next_change(&clock::now(), &self.config.bar.clock);
        self.clock_timer = ui
            .handle()
            .insert_source(Timer::from_duration(first + SLACK), |_, _, app| {
                let next = app.shell.tick(&mut app.ui);
                TimeoutAction::ToDuration(next + SLACK)
            })
            .ok();
    }

    /// The clock's tick: what it says now, and how long until it changes.
    fn tick(&mut self, ui: &mut Ui<Self>) -> Duration {
        self.cause = "clock";
        let now = clock::now();
        let (time, date) = clock::says(&now, &self.config.bar.clock);
        if (&time, &date) != (&self.time, &self.date) {
            self.time = time;
            self.date = date;
            self.changed(ui);
        }
        clock::next_change(&now, &self.config.bar.clock)
    }

    /// What it says has changed: every bar is built anew and drawn.
    fn changed(&mut self, ui: &mut Ui<Self>) {
        self.generation += 1;
        *self.redrawn.entry(self.cause).or_default() += 1;
        ui.dirty_all();
    }

    /// A change that shows only in words on resting, unless `seen`: the bar is
    /// built anew at its next frame, and draws now only for a tooltip in sight.
    fn changed_if(&mut self, ui: &mut Ui<Self>, seen: bool) {
        if seen || self.tip.is_some() {
            self.changed(ui);
        } else {
            self.generation += 1;
        }
    }

    /// `msg wallpaper`: what shows where. `set <path>` writes the path as
    /// the settings window does, and it shows at once.
    fn wallpaper_fade(&self) -> f32 {
        if self.theme.motion.mode == yokoso_ui::motion::Mode::Off {
            0.0
        } else {
            self.config.wallpaper.fade
        }
    }

    fn arm_wallpaper_slideshow(&mut self, ui: &mut Ui<Self>) {
        if let Some(token) = self.wallpaper_timer.take() {
            ui.handle().remove(token);
        }
        let every = self.config.wallpaper.every;
        if every == 0 {
            return;
        }
        if crate::wallpaper::resolve_folder(&self.config.wallpaper).is_none() {
            return;
        }
        let interval = Duration::from_secs(u64::from(every));
        if let Ok(token) = ui
            .handle()
            .insert_source(Timer::from_duration(interval), move |_, _, app| {
                let _ = app.shell.wallpaper_next(&mut app.ui);
                let every = app.shell.config.wallpaper.every;
                if every == 0 {
                    app.shell.wallpaper_timer = None;
                    TimeoutAction::Drop
                } else {
                    TimeoutAction::ToDuration(Duration::from_secs(u64::from(every)))
                }
            })
        {
            self.wallpaper_timer = Some(token);
        }
    }

    fn wallpaper_next(&mut self, ui: &mut Ui<Self>) -> Result<Value, String> {
        let folder = crate::wallpaper::resolve_folder(&self.config.wallpaper)
            .ok_or_else(|| "no wallpaper folder configured or found".to_owned())?;
        let files = crate::wallpaper::list(&folder);
        let current = crate::wallpaper::expand(&self.config.wallpaper.path);
        let next = crate::wallpaper::pick_next(&files, current.as_deref(), self.config.wallpaper.random)
            .ok_or_else(|| format!("no images in {}", folder.display()))?;
        let path = next.to_string_lossy().into_owned();
        let dir = crate::config::dir();
        crate::wallpaper::set_path(&dir, &path)?;
        self.apply(ui, crate::config::load(&dir));
        Ok(json!(path))
    }

    fn wallpaper_ask(&mut self, ui: &mut Ui<Self>, words: &[String]) -> Result<Value, String> {
        match words {
            [] => Ok(self.wallpaper.said()),
            [backdrop] if backdrop == "backdrop" => Ok(self.backdrop.said()),
            [next] if next == "next" => self.wallpaper_next(ui),
            [set, path] if set == "set" => {
                let dir = crate::config::dir();
                crate::wallpaper::set_path(&dir, path)?;
                self.apply(ui, crate::config::load(&dir));
                Ok(json!(null))
            }
            _ => Err("wallpaper, wallpaper backdrop, wallpaper next, or wallpaper set <path>".into()),
        }
    }

    fn apply(&mut self, ui: &mut Ui<Self>, loaded: Result<Config, String>) {
        match loaded {
            Ok(config) => {
                self.config_error = None;
                // The look may change with nothing in the config: stylix's scheme.
                let theme = config.theme();
                if config != self.config || theme != self.theme {
                    tracing::info!("config changed");
                    let placed = |config: &Config| {
                        let bar = &config.bar;
                        (
                            bar.position,
                            bar.height,
                            bar.margin,
                            bar.screens.clone(),
                            config.wallpaper.backdrop,
                        )
                    };
                    if placed(&config) != placed(&self.config) {
                        ui.refresh_surfaces();
                    }
                    self.theme = theme;
                    // Seconds shown now, or no longer: the clock ticks as its format has it.
                    let clocked = config.bar.clock != self.config.bar.clock;
                    let slideshow = (
                        config.wallpaper.every,
                        config.wallpaper.folder.clone(),
                        config.wallpaper.path.clone(),
                    ) != (
                        self.config.wallpaper.every,
                        self.config.wallpaper.folder.clone(),
                        self.config.wallpaper.path.clone(),
                    );
                    self.config = config;
                    self.night_config(ui);
                    self.idle_count(ui);
                    self.clipboard_apply(ui);
                    self.refresh_ws_icons();
                    if clocked {
                        self.arm_clock(ui);
                    }
                    if slideshow {
                        self.arm_wallpaper_slideshow(ui);
                    }
                    let (time, date) = clock::says(&clock::now(), &self.config.bar.clock);
                    (self.time, self.date) = (time, date);
                    self.changed(ui);
                }
            }
            Err(error) => {
                tracing::warn!(%error, "config kept as it was");
                self.config_error = Some(error);
            }
        }
    }

    /// The bar's own rect on `place`: all of a screen's surface, or in from
    /// a window's edges as it would float on a screen.
    fn rect(&self, place: Place, view: &View) -> Rect {
        match place {
            Place::Screen(_)
            | Place::Popup(_)
            | Place::Tip(_)
            | Place::Toasts(_)
            | Place::Osd(_)
            | Place::Launcher(_)
            | Place::Auth(_)
            | Place::Dim(_)
            | Place::Backdrop(_)
            | Place::Wallpaper(_)
            | Place::Session(_) => Rect::new(0.0, 0.0, view.width, view.height),
            Place::Window => {
                let margin = self.config.bar.margin;
                Rect::new(margin, margin, view.width - 2.0 * margin, self.config.bar.height)
            }
        }
    }

    /// The screen a bar at `place` is about, by connector, and its logical
    /// width: a window's, the one with the focused workspace.
    fn screen(&self, place: Place) -> Option<(String, f32)> {
        match place {
            Place::Screen(id)
            | Place::Popup(id)
            | Place::Tip(id)
            | Place::Toasts(id)
            | Place::Osd(id)
            | Place::Launcher(id)
            | Place::Auth(id)
            | Place::Dim(id)
            | Place::Backdrop(id)
            | Place::Wallpaper(id)
            | Place::Session(id) => self.screens.borrow().get(&id).map(|(name, w, _)| (name.clone(), *w)),
            Place::Window => {
                let output = self
                    .niri
                    .workspaces
                    .values()
                    .find(|workspace| workspace.is_focused)
                    .and_then(|workspace| workspace.output.clone())?;
                let width = self
                    .screens
                    .borrow()
                    .values()
                    .find(|(name, _, _)| *name == output)
                    .map_or(1920.0, |(_, width, _)| *width);
                Some((output, width))
            }
        }
    }

    /// The workspace that is active on `place`'s screen.
    fn active_workspace(&self, place: Place) -> Option<u64> {
        let (output, _) = self.screen(place)?;
        self.niri
            .workspaces_on(&output)
            .into_iter()
            .find(|workspace| workspace.is_active)
            .map(|workspace| workspace.id)
    }

    /// The command a part runs on a click, as the config has it.
    fn command(&self, module: Module) -> &[String] {
        let bar = &self.config.bar;
        match module {
            Module::Battery => &bar.battery.on_click,
            Module::Network => &bar.network.on_click,
            Module::Sound => &bar.sound.on_click,
            Module::Privacy => &bar.privacy.on_click,
            _ => &[],
        }
    }

    /// What a click on `module` sends: its command in the config, else its
    /// page of the control center; None where it has neither.
    fn opens(&self, module: Module) -> Option<Msg> {
        if self.command(module).is_empty() {
            return control::opened_by(module);
        }
        Some(Msg::Open(module))
    }

    /// Runs what the config says `module` opens.
    fn open(&self, module: Module) {
        if let Some((program, args)) = self.command(module).split_first() {
            run(program, args);
        }
    }

    /// Passes `ask` on to the tray.
    fn ask_tray(&self, ask: sni::Ask) {
        if let Some(asks) = &self.tray_asks {
            let _ = asks.try_send(ask);
        }
    }

    /// Where the bar on `output` is, on the screen: its own rect.
    fn bar_on_screen(&self, output: OutputId) -> Option<Rect> {
        let (_, width, height) = self.screens.borrow().get(&output).cloned()?;
        let bar = &self.config.bar;
        let y = match bar.position {
            Edge::Top => bar.margin,
            Edge::Bottom => height - bar.margin - bar.height,
        };
        Some(Rect::new(bar.margin, y, width - 2.0 * bar.margin, bar.height))
    }

    /// Where the part `key` of the bar on `output` is, on the screen.
    fn part_on_screen(&self, output: OutputId, key: &str) -> Option<Rect> {
        let bar = self.bar_on_screen(output)?;
        if key == popup::HERE {
            return self.menu_here;
        }
        let tree = &self.surfaces.get(&Place::Screen(output))?.tree;
        let rect = match key.strip_prefix("tray:") {
            Some(address) => tree.rect_of(("tray", address)),
            None => tree.rect_of(key),
        }?;
        Some(Rect::new(bar.x + rect.x, bar.y + rect.y, rect.w, rect.h))
    }

    /// The bar's own menu, out of where it was pressed at `x`.
    fn bar_menu(&mut self, ui: &mut Ui<Self>, output: OutputId, x: f32) {
        let Some(bar) = self.bar_on_screen(output) else {
            return;
        };
        self.menu_here = Some(Rect::new(bar.x + x, bar.y, 1.0, bar.h));
        let entry = sni::Entry {
            id: 1,
            label: "Bar settings…".into(),
            enabled: true,
            separator: false,
            toggle: None,
            submenu: false,
        };
        self.show(
            ui,
            output,
            popup::Shows::Menu {
                address: String::new(),
                parent: 0,
                entries: vec![entry],
                trail: Vec::new(),
            },
        );
    }

    /// The size of what `shows`.
    fn panel_size(shows: &popup::Shows) -> (f32, f32) {
        match shows {
            popup::Shows::Calendar { .. } => (calendar::WIDTH, calendar::HEIGHT),
            popup::Shows::Media { size } => *size,
            popup::Shows::Menu { entries, trail, .. } => popup::menu_size(entries, !trail.is_empty()),
            popup::Shows::History { rows } => history::size(*rows),
            popup::Shows::Control { size, .. } => *size,
        }
    }

    fn active_media(&self) -> Option<&mpris::Playing> {
        if let Some(selected) = &self.media_selected
            && let Some(player) = self.media_players.iter().find(|p| p.name == *selected)
        {
            return Some(player);
        }
        self.media.as_ref()
    }

    fn sync_media_art(&mut self, ui: &mut Ui<Self>) {
        let Some(url) = self.active_media().map(|p| p.art_url.clone()).filter(|u| !u.is_empty()) else {
            self.media_art = None;
            return;
        };
        if self.media_art.as_ref().is_some_and(|(cached, _)| *cached == url) {
            return;
        }
        self.media_art = Some((url.clone(), None));
        let sender = ui.sender();
        media::load_art(url, move |url, pic| {
            let _ = sender.send(Message::MediaArt(url, pic));
        });
    }

    fn sync_media_tick(&mut self, ui: &mut Ui<Self>) {
        let needs_tick = self
            .popup
            .as_ref()
            .is_some_and(|open| open.panel.open && matches!(open.shows, popup::Shows::Media { .. }))
            && self
                .active_media()
                .is_some_and(|p| p.playing && p.length_us.is_some_and(|len| len > 0));
        if !needs_tick {
            if let Some(token) = self.media_tick.take() {
                ui.handle().remove(token);
            }
            return;
        }
        if self.media_tick.is_some() {
            return;
        }
        if let Ok(token) = ui
            .handle()
            .insert_source(Timer::from_duration(Duration::from_secs(1)), |_, _, app| {
                let keep = app
                    .shell
                    .popup
                    .as_ref()
                    .is_some_and(|open| open.panel.open && matches!(open.shows, popup::Shows::Media { .. }))
                    && app
                        .shell
                        .active_media()
                        .is_some_and(|p| p.playing && p.length_us.is_some_and(|len| len > 0));
                if !keep {
                    app.shell.media_tick = None;
                    return TimeoutAction::Drop;
                }
                if let Some(open) = &mut app.shell.popup {
                    open.stale = true;
                    app.ui.dirty(Place::Popup(open.output));
                }
                TimeoutAction::ToDuration(Duration::from_secs(1))
            })
        {
            self.media_tick = Some(token);
        }
    }

    fn refresh_media_popup(&mut self, ui: &mut Ui<Self>) {
        let open_state = self
            .popup
            .as_ref()
            .filter(|open| open.panel.open && matches!(open.shows, popup::Shows::Media { .. }))
            .map(|open| (open.output, open.shows.clone()));
        let Some((output, current)) = open_state else {
            self.sync_media_tick(ui);
            return;
        };
        let Some(active) = self.active_media() else {
            self.close(ui);
            return;
        };
        let size = media::popup_size(self.media_players.len(), active.length_us.is_some());
        let next = popup::Shows::Media { size };
        self.sync_media_art(ui);
        if next != current {
            self.show(ui, output, next);
        } else if let Some(open) = &mut self.popup {
            open.stale = true;
            ui.dirty(Place::Popup(open.output));
        }
        self.sync_media_tick(ui);
    }

    /// Opens a panel showing `shows` on `output`, grown from its part: in
    /// place of another open one; the same one again closes it.
    fn show(&mut self, ui: &mut Ui<Self>, output: OutputId, shows: popup::Shows) {
        let Some(button) = self.part_on_screen(output, &shows.part()) else {
            return;
        };
        let (Some(bar), Some((_, width, height))) =
            (self.bar_on_screen(output), self.screens.borrow().get(&output).cloned())
        else {
            return;
        };
        let top = self.config.bar.position == Edge::Top;
        let to = popup::place(
            button,
            Self::panel_size(&shows),
            (width, height),
            bar,
            top,
            self.config.bar.margin,
        );
        // What it grows out of and goes back into, as the config has it.
        let button = popup::origin(self.config.bar.panels, button, to, top);
        match &mut self.popup {
            Some(open)
                if open.output == output && open.panel.open && open.shows.same(&shows) && open.shows == shows =>
            {
                self.close(ui);
                return;
            }
            Some(open) if open.output == output => {
                // The same panel showing something else stays where it is;
                // another one goes over to its own part. The history with
                // more or fewer rows grows or shrinks to them, its rows
                // kept, to glide and fade as they change.
                if !open.shows.same(&shows) || !open.panel.open {
                    open.panel.retarget(button, to);
                } else if shows.keeps(&open.shows) {
                    open.panel.resize(open.button, to);
                } else {
                    open.panel.retarget(open.button, to);
                }
                open.button = button;
                open.shows = shows;
                open.stale = true;
            }
            _ => {
                let mut panel = crate::panel::Panel::default();
                panel.toggle(button, to);
                self.popup = Some(popup::Popup {
                    output,
                    shows,
                    panel,
                    button,
                    stale: true,
                    pointer: None,
                    on_bar: false,
                });
                ui.refresh_surfaces();
            }
        }
        ui.dirty(Place::Popup(output));
        self.changed(ui);
    }

    /// Closes the open panel back into its part; its layer goes once it has.
    fn close(&mut self, ui: &mut Ui<Self>) {
        if let Some(token) = self.media_tick.take() {
            ui.handle().remove(token);
        }
        let Some(open) = &mut self.popup else { return };
        if open.panel.open {
            let to = open.panel.content_rect();
            open.panel.toggle(open.button, to);
        }
        let place = Place::Popup(open.output);
        self.generation += 1;
        ui.dirty_all();
        ui.dirty(place);
        let _ = ui.handle().insert_source(
            Timer::from_duration(Duration::from_millis(50)),
            move |_, _, app| match &app.shell.popup {
                Some(open) if !open.panel.open && open.panel.visible() => {
                    TimeoutAction::ToDuration(Duration::from_millis(50))
                }
                Some(open) if !open.panel.open => {
                    app.shell.popup = None;
                    app.ui.refresh_surfaces();
                    TimeoutAction::Drop
                }
                _ => TimeoutAction::Drop,
            },
        );
    }

    /// The tooltip strip as the bar on `output` wants it: there while a
    /// tooltip is due or in sight, gone once it has faded.
    fn follow_tip(&mut self, ui: &mut Ui<Self>, output: OutputId, wake: Option<Duration>) {
        let seen = self
            .surfaces
            .get(&Place::Screen(output))
            .is_some_and(|surface| surface.tree.tip_seen());
        if !seen || self.window {
            return;
        }
        if self.tip != Some(output) {
            self.tip = Some(output);
            ui.refresh_surfaces();
        }
        ui.dirty(Place::Tip(output));
        // When the bar's tooltip is due, the strip looks too.
        if let Some(wake) = wake {
            ui.wake_after(Place::Tip(output), wake);
        }
        if self.tip_watched {
            return;
        }
        self.tip_watched = true;
        // Looked at now and then while it is there: it goes when nothing
        // of a tooltip is left to see.
        let _ = ui
            .handle()
            .insert_source(Timer::from_duration(Duration::from_millis(100)), |_, _, app| {
                // The strip there is now, on whichever screen.
                let Some(output) = app.shell.tip else {
                    app.shell.tip_watched = false;
                    return TimeoutAction::Drop;
                };
                let seen = app
                    .shell
                    .surfaces
                    .get(&Place::Screen(output))
                    .is_some_and(|surface| surface.tree.tip_seen());
                if seen {
                    return TimeoutAction::ToDuration(Duration::from_millis(100));
                }
                app.shell.tip_watched = false;
                app.shell.tip = None;
                app.ui.refresh_surfaces();
                TimeoutAction::Drop
            });
    }

    /// What an app said of its notifications: one more, by the rules and the
    /// quiet times a toast, the history alone or nothing; one closed by it.
    fn notified(&mut self, ui: &mut Ui<Self>, said: notify::Said) {
        let settings = &self.config.notifications;
        match said {
            notify::Said::Notify(notification) => {
                let notification = *notification;
                // niri sends a plain "Screenshot captured" toast alongside our
                // own "Screenshot saved" notification with preview and actions.
                if self.config.shot.notify
                    && notification.app.eq_ignore_ascii_case("niri")
                    && notification.summary.eq_ignore_ascii_case("Screenshot captured")
                {
                    self.tell(notify::Ask::Closed(notification.id, notify::Reason::Dismissed));
                    return;
                }
                let now = clock::now().format("%H:%M").to_string();
                let quiet = self.notes.quiet
                    || self.is_app_quiet(&notification.app)
                    || notes::within(&now, &settings.quiet_from, &settings.quiet_until)
                    || (settings.quiet_sharing && self.niri.casts > 0);
                let (fate, command) = notes::fate(&notification, &settings.rules, quiet);
                if let Some((program, args)) = command.as_deref().and_then(<[String]>::split_first) {
                    run_with(
                        program,
                        args,
                        &[
                            ("YOKOSO_SUMMARY", &notification.summary),
                            ("YOKOSO_BODY", &notification.body),
                        ],
                    );
                }
                tracing::debug!(id = notification.id, app = notification.app, ?fate, "notification");
                match fate {
                    notes::Fate::Gone => self.tell(notify::Ask::Closed(notification.id, notify::Reason::Dismissed)),
                    notes::Fate::Quiet => {
                        let most = settings.history;
                        self.notes.add(notification, most);
                    }
                    notes::Fate::Toast => {
                        let most = settings.history;
                        self.notes.add(notification.clone(), most);
                        self.toast(ui, notification);
                    }
                }
            }
            notify::Said::Close(id) => {
                if self.toasts.knows(id) {
                    self.leave_toast(ui, id);
                }
                if self.notes.remove(id).is_some() {
                    self.tell(notify::Ask::Closed(id, notify::Reason::Asked));
                }
            }
            notify::Said::Serving(serving) => self.serving = serving,
        }
        self.refresh_history(ui);
        self.changed(ui);
    }

    /// The screen in focus, as niri has it; else the main one.
    fn focused_output(&self) -> Option<OutputId> {
        let screens = self.screens.borrow();
        let focused = self
            .niri
            .workspaces
            .values()
            .find(|ws| ws.is_focused)
            .and_then(|ws| ws.output.clone());
        focused
            .and_then(|name| {
                screens
                    .iter()
                    .find(|(_, (known, _, _))| *known == name)
                    .map(|(id, _)| *id)
            })
            .or_else(|| {
                let mut ids: Vec<OutputId> = screens.keys().copied().collect();
                ids.sort_by_key(|id| format!("{id:?}"));
                ids.first().copied()
            })
    }

    /// What shows, the bar there or not: over the rest the toasts and the
    /// OSD, beneath it all the wallpaper.
    fn overlays(&self, outputs: &[Output]) -> Vec<(Place, Spec)> {
        let mut all = self.toast_surfaces(outputs);
        if let Some(output) = self.osd_on.filter(|id| outputs.iter().any(|o| o.id == *id))
            && !self.window
        {
            let spec = LayerSpec {
                output,
                layer: Layer::Overlay,
                anchor: Anchor::BOTTOM,
                size: (
                    (osd::WIDTH + 2.0 * osd::PAD) as u32,
                    (osd::HEIGHT + 2.0 * osd::PAD + 12.0) as u32,
                ),
                margin: (0, 0, 36, 0),
                exclusive_zone: 0,
                keyboard: KeyboardInteractivity::None,
                namespace: "yokoso-osd".into(),
                through: true,
            };
            all.push((Place::Osd(output), Spec::Layer(spec)));
        }
        if !self.window && self.config.wallpaper.backdrop {
            // Made before the wallpaper: with no rule for it in niri's config
            // it is beneath the wallpaper all the same.
            let backdrop = self.backdrop.surfaces(outputs).into_iter();
            all.extend(backdrop.map(|(output, spec)| (Place::Backdrop(output), Spec::Layer(spec))));
        }
        if !self.window {
            let wallpaper = self.wallpaper.surfaces(outputs).into_iter();
            all.extend(wallpaper.map(|(output, spec)| (Place::Wallpaper(output), Spec::Layer(spec))));
        }
        all.extend(self.idle_surfaces(outputs));
        all
    }

    /// The toasts' column, on the screen they show on, while any is there:
    /// down the right side below the bar, as it keeps clear of every bar;
    /// over full-screen windows while a critical one shows.
    fn toast_surfaces(&self, outputs: &[Output]) -> Vec<(Place, Spec)> {
        let Some(output) = self.toasts_on.filter(|id| outputs.iter().any(|o| o.id == *id)) else {
            return Vec::new();
        };
        if self.toasts.is_empty() || self.window {
            return Vec::new();
        }
        let over = self.toasts.any_critical() && self.config.notifications.over_fullscreen;
        let spec = LayerSpec {
            output,
            layer: if over { Layer::Overlay } else { Layer::Top },
            anchor: Anchor::TOP | Anchor::BOTTOM | Anchor::RIGHT,
            size: (toasts::STRIP as u32, 0),
            margin: (0, 0, 0, 0),
            exclusive_zone: 0,
            keyboard: if self.toasts_take_keys() {
                KeyboardInteractivity::OnDemand
            } else {
                KeyboardInteractivity::None
            },
            namespace: "yokoso-toasts".into(),
            through: false,
        };
        vec![(Place::Toasts(output), Spec::Layer(spec))]
    }

    /// A toast for the notification `id`: shown, or waiting its turn.
    fn toast(&mut self, ui: &mut Ui<Self>, notification: notify::Notification) {
        let id = notification.id;
        let critical = notification.urgency == notify::Urgency::Critical;
        self.toast_notes.insert(id, notification);
        self.toasts.show(id, critical, self.config.notifications.visible);
        if self.toasts_on.is_none() {
            self.toasts_on = self.focused_output();
        }
        ui.refresh_surfaces();
        if let Some(output) = self.toasts_on {
            ui.dirty(Place::Toasts(output));
        }
        if self.toasts.has(id) {
            self.arm(ui, id);
        }
    }

    /// Its time set, from now: as long as it asks, or as long as the config
    /// says for its urgency; none for one that stays until closed.
    fn arm(&mut self, ui: &mut Ui<Self>, id: u32) {
        let Some(notification) = self.toast_notes.get(&id) else {
            return;
        };
        let settings = &self.config.notifications;
        let seconds = match notification.timeout {
            notify::Timeout::Never => 0.0,
            notify::Timeout::After(after) => after.as_secs_f64(),
            notify::Timeout::Ours => f64::from(match notification.urgency {
                notify::Urgency::Low => settings.timeout_low,
                notify::Urgency::Normal => settings.timeout,
                notify::Urgency::Critical => settings.timeout_critical,
            }),
        };
        self.due.remove(&id);
        self.left.remove(&id);
        if seconds > 0.0 && self.toasts.hovered == Some(id) {
            self.left.insert(id, seconds);
        } else if seconds > 0.0 {
            self.arm_after(ui, id, seconds);
        }
    }

    fn arm_after(&mut self, ui: &mut Ui<Self>, id: u32, seconds: f64) {
        self.due.insert(id, yokoso_ui::app::monotonic() + seconds);
        let _ = ui.handle().insert_source(
            Timer::from_duration(Duration::from_secs_f64(seconds)),
            move |_, _, app| {
                let now = yokoso_ui::app::monotonic();
                let due = app.shell.due.get(&id).is_some_and(|due| now >= due - 0.01);
                if due {
                    app.shell.leave_toast(&mut app.ui, id);
                }
                TimeoutAction::Drop
            },
        );
    }

    /// The pointer on a toast: its time stands still, and it is pinned where
    /// it is, those that come meanwhile coming in below it. Off it, its time
    /// goes on, a moment at least to see it again before it goes; a moment's
    /// grace, as across the gap between two, before it is let go.
    fn hover_toast(&mut self, ui: &mut Ui<Self>, id: Option<u32>) {
        if self.toasts.hovered == id {
            return;
        }
        let now = yokoso_ui::app::monotonic();
        if let Some(gone) = self.toasts.hovered
            && let Some(left) = self.left.remove(&gone)
        {
            self.arm_after(ui, gone, left.max(1.5));
        }
        if let Some(on) = id
            && let Some(due) = self.due.remove(&on)
        {
            self.left.insert(on, (due - now).max(0.0));
        }
        self.toasts.hovered = id;
        if id.is_some() {
            self.toasts.pinned = id;
            return;
        }
        self.release_at = now + RELEASE;
        let _ = ui
            .handle()
            .insert_source(Timer::from_duration(Duration::from_secs_f64(RELEASE)), |_, _, app| {
                let shell = &mut app.shell;
                let now = yokoso_ui::app::monotonic();
                if shell.toasts.pinned.is_some() && shell.toasts.hovered.is_none() && now >= shell.release_at - 0.01 {
                    shell.toasts.unpin();
                    if let Some(output) = shell.toasts_on {
                        app.ui.dirty(Place::Toasts(output));
                    }
                }
                TimeoutAction::Drop
            });
    }

    /// Warns when the battery drops below the configured threshold (and
    /// critically at 5%), and withdraws the toast once plugged in.
    fn check_low_battery(&mut self, ui: &mut Ui<Self>) {
        const LOW_ID: u32 = u32::MAX - 10;
        let warn = self.config.notifications.low_battery;
        match &self.power {
            upower::Power::Battery(bat)
                if warn > 0 && matches!(bat.charge, upower::Charge::Discharging | upower::Charge::Empty) =>
            {
                let (stage, urgency, summary, body) = if bat.percentage <= 5.0 && self.battery_warned < 2 {
                    (
                        2,
                        notify::Urgency::Critical,
                        "Battery critically low",
                        format!("{:.0}% remaining \u{b7} plug in now", bat.percentage),
                    )
                } else if bat.percentage <= f64::from(warn) && self.battery_warned < 1 {
                    (
                        1,
                        notify::Urgency::Normal,
                        "Battery low",
                        format!("{:.0}% remaining", bat.percentage),
                    )
                } else {
                    return;
                };
                self.battery_warned = stage;
                let note = notify::Notification {
                    id: LOW_ID,
                    app: "Battery".into(),
                    summary: summary.into(),
                    body,
                    urgency,
                    timeout: if stage == 2 {
                        notify::Timeout::Never
                    } else {
                        notify::Timeout::Ours
                    },
                    at: chrono::Utc::now().timestamp(),
                    ..notify::Notification::default()
                };
                self.notified(ui, notify::Said::Notify(Box::new(note)));
            }
            _ => {
                if self.battery_warned > 0 {
                    self.battery_warned = 0;
                    self.leave_toast(ui, LOW_ID);
                }
            }
        }
    }

    /// Remaining time on timed Do Not Disturb, if any.
    fn quiet_left(&self) -> Option<Duration> {
        if !self.notes.quiet {
            return None;
        }
        self.quiet_until?
            .checked_duration_since(std::time::Instant::now())
            .filter(|d| !d.is_zero())
    }

    /// Sets Do Not Disturb for `minutes` (0 turns it off) and arms a timer
    /// to end it when the time is up.
    fn refresh_ws_icons(&mut self) {
        if !self.config.bar.workspaces.apps {
            return;
        }
        let missing: Vec<String> = self
            .niri
            .windows
            .values()
            .filter_map(|w| w.app_id.as_ref())
            .filter(|id| !id.is_empty() && !self.ws_icons.contains_key(*id))
            .cloned()
            .collect();
        if missing.is_empty() {
            return;
        }
        let lookup = self.ws_lookup.get_or_insert_with(crate::icon_theme::Lookup::desktop);
        for id in missing {
            let pic = crate::notify::resolve_icon("", &id, &id, lookup).1;
            self.ws_icons.insert(id, pic);
        }
    }

    fn is_app_quiet(&self, app: &str) -> bool {
        let now = std::time::Instant::now();
        self.quiet_apps.get(app).is_some_and(|q| q.is_active(now))
    }

    fn arm_quiet_apps_timer(&mut self, ui: &mut Ui<Self>) {
        if let Some(token) = self.quiet_apps_timer.take() {
            ui.handle().remove(token);
        }
        let now = std::time::Instant::now();
        self.quiet_apps.retain(|_, q| q.is_active(now));
        let Some(soonest) = self.quiet_apps.values().filter_map(|q| q.until()).min() else {
            return;
        };
        let wait = soonest.saturating_duration_since(now) + Duration::from_millis(50);
        if let Ok(token) = ui.handle().insert_source(Timer::from_duration(wait), |_, _, app| {
            app.shell.quiet_apps_timer = None;
            let now = std::time::Instant::now();
            app.shell.quiet_apps.retain(|_, q| q.is_active(now));
            app.shell.arm_quiet_apps_timer(&mut app.ui);
            app.shell.refresh_history(&mut app.ui);
            TimeoutAction::Drop
        }) {
            self.quiet_apps_timer = Some(token);
        }
    }

    fn set_quiet_minutes(&mut self, ui: &mut Ui<Self>, minutes: u64) {
        self.quiet_gen = self.quiet_gen.wrapping_add(1);
        if minutes == 0 {
            self.quiet_until = None;
            self.notes.set_quiet(false);
            return;
        }
        let span = Duration::from_secs(minutes * 60);
        self.quiet_until = Some(std::time::Instant::now() + span);
        self.notes.set_quiet(true);
        let turn = self.quiet_gen;
        let _ = ui.handle().insert_source(Timer::from_duration(span), move |_, _, app| {
            if app.shell.quiet_gen == turn {
                app.shell.quiet_until = None;
                app.shell.notes.set_quiet(false);
                app.shell.refresh_history(&mut app.ui);
                app.shell.changed(&mut app.ui);
            }
            TimeoutAction::Drop
        });
    }

    /// Those waiting, as many as there is room for.
    fn fill_toasts(&mut self, ui: &mut Ui<Self>) {
        let most = self.config.notifications.visible;
        while let Some(next) = self.toasts.next(most) {
            let critical = self
                .toast_notes
                .get(&next)
                .is_some_and(|n| n.urgency == notify::Urgency::Critical);
            self.toasts.show(next, critical, most);
            self.arm(ui, next);
        }
    }

    /// The toast `id` goes; the next waiting one comes; the column goes once
    /// the last is out of sight.
    fn leave_toast(&mut self, ui: &mut Ui<Self>, id: u32) {
        self.due.remove(&id);
        self.left.remove(&id);
        self.drafts.remove(&id);
        self.toasts.leave(id);
        self.fill_toasts(ui);
        if let Some(output) = self.toasts_on {
            ui.dirty(Place::Toasts(output));
        }
        let _ = ui
            .handle()
            .insert_source(Timer::from_duration(Duration::from_millis(100)), |_, _, app| {
                let shell = &mut app.shell;
                if shell.toasts.moving() {
                    return TimeoutAction::ToDuration(Duration::from_millis(100));
                }
                let toasts = &shell.toasts;
                shell
                    .toast_notes
                    .retain(|id, _| toasts.list.iter().any(|t| t.id == *id) || toasts.waiting.contains(id));
                if shell.toasts.is_empty() && shell.toasts_on.is_some() {
                    shell.toasts_on = None;
                    // Gone with the column, whatever the keyboard said last:
                    // the next one comes in without it.
                    shell.toast_typing = false;
                    app.ui.refresh_surfaces();
                }
                TimeoutAction::Drop
            });
    }

    /// A toast's action, the default one for a click on it: the app told,
    /// with a token for the window it shows, the toast gone, and the
    /// notification with it unless it stays.
    fn toast_action(&mut self, ui: &mut Ui<Self>, place: Place, id: u32, key: &str) {
        // One of the shell's own, of a file saved: done here.
        if let Some(path) = self.shot.act(id, key) {
            ui.copy(path);
        }
        let resident = self.toast_notes.get(&id).is_some_and(|n| n.resident);
        self.leave_toast(ui, id);
        let closes = !resident && self.notes.remove(id).is_some();
        let key = key.to_owned();
        self.with_token(ui, place, activation::Waits::Invoke { id, key, closes });
        self.changed(ui);
    }

    /// Input on the toasts' column: to the toast under the pointer, its
    /// time standing still while it is there; keys to the one last pressed.
    /// The toasts' column takes the keyboard only where a reply may be typed:
    /// the pointer on a toast that takes one, or one being typed. Never as it
    /// comes in: what had the keyboard keeps it.
    fn toasts_take_keys(&self) -> bool {
        self.toast_typing
            || self
                .toasts
                .hovered
                .is_some_and(|id| self.toast_notes.get(&id).is_some_and(|n| n.reply.is_some()))
    }

    fn toasts_input(&mut self, ui: &mut Ui<Self>, place: Place, input: &Input) {
        let took = self.toasts_take_keys();
        match input {
            Input::KeyboardEnter => self.toast_typing = true,
            Input::KeyboardLeave => self.toast_typing = false,
            _ => {}
        }
        self.toasts_input_to(ui, place, input);
        if self.toasts_take_keys() != took {
            ui.refresh_surfaces();
        }
    }

    fn toasts_input_to(&mut self, ui: &mut Ui<Self>, place: Place, input: &Input) {
        let leave = |shell: &mut Self, ui: &mut Ui<Self>| {
            if let Some(gone) = shell.toasts.hovered
                && let Some(tree) = shell.toasts.tree_mut(gone)
            {
                tree.input(&Input::PointerLeave);
            }
            shell.hover_toast(ui, None);
            ui.dirty(place);
        };
        if matches!(input, Input::PointerLeave) {
            leave(self, ui);
            return;
        }
        let target = match popup::at(input) {
            Some((x, y)) => match self.toasts.at(x, y) {
                Some((id, inside_x, inside_y)) => {
                    if self.toasts.hovered != Some(id) {
                        leave(self, ui);
                        self.hover_toast(ui, Some(id));
                    }
                    Some((id, popup::shifted(input, x - inside_x, y - inside_y)))
                }
                None => {
                    leave(self, ui);
                    None
                }
            },
            None => self.toast_keys.map(|id| (id, input.clone())),
        };
        if matches!(input, Input::Press { .. }) {
            self.toast_keys = target.as_ref().map(|(id, _)| *id);
        }
        let Some((id, input)) = target else { return };
        let Some(tree) = self.toasts.tree_mut(id) else { return };
        let response = tree.input(&input);
        if response.redraw {
            ui.dirty(place);
        }
        if let Some(wake) = response.wake {
            ui.wake_after(place, wake);
        }
        for message in &response.messages {
            self.act(ui, place, message);
        }
    }

    /// The history, if open, as the notifications are now: grown or shrunk to
    /// its rows, its content built anew; nothing new while it is looked at.
    fn refresh_history(&mut self, ui: &mut Ui<Self>) {
        let Some(open) = &mut self.popup else { return };
        if !open.panel.open || !matches!(open.shows, popup::Shows::History { .. }) {
            return;
        }
        self.notes.unread = 0;
        let rows = history::rows(&self.notes.list, &self.folded).len();
        let output = open.output;
        if open.shows == (popup::Shows::History { rows }) {
            open.stale = true;
            ui.dirty(Place::Popup(output));
        } else {
            self.show(ui, output, popup::Shows::History { rows });
        }
    }

    /// The OSD says `shows`, unless the config hides it: on the main screen,
    /// for as long as the config says from now, each change again keeping it.
    fn show_osd(&mut self, ui: &mut Ui<Self>, shows: osd::Shows) {
        if self.window || self.config.osd.hidden.iter().any(|hidden| hidden == shows.group()) {
            return;
        }
        let main = self
            .surfaces
            .keys()
            .find_map(|place| match place {
                Place::Screen(id) => Some(*id),
                _ => None,
            })
            .or_else(|| self.focused_output());
        let Some(output) = self.osd_on.or(main) else { return };
        self.osd.show(shows);
        if self.osd_on.is_none() {
            self.osd_on = Some(output);
            ui.refresh_surfaces();
        }
        ui.dirty(Place::Osd(output));
        let duration = f64::from(self.config.osd.duration.max(0.2));
        self.osd_until = yokoso_ui::app::monotonic() + duration;
        let _ = ui
            .handle()
            .insert_source(Timer::from_duration(Duration::from_secs_f64(duration)), |_, _, app| {
                let shell = &mut app.shell;
                let Some(output) = shell.osd_on else {
                    return TimeoutAction::Drop;
                };
                let now = yokoso_ui::app::monotonic();
                if now < shell.osd_until - 0.01 {
                    // Kept by a later change: that one's timer takes over.
                    return TimeoutAction::Drop;
                }
                if !shell.osd.gone() {
                    shell.osd.hide();
                    app.ui.dirty(Place::Osd(output));
                    return TimeoutAction::ToDuration(Duration::from_millis(100));
                }
                shell.osd_on = None;
                app.ui.refresh_surfaces();
                TimeoutAction::Drop
            });
    }

    /// Tells an app what became of its notification.
    fn tell(&self, ask: notify::Ask) {
        if let Some(asks) = &self.notes_asks {
            let _ = asks.try_send(ask);
        }
    }

    /// The part whose panel is open now, by its key.
    fn open_part(&self) -> Option<String> {
        self.popup
            .as_ref()
            .filter(|open| open.panel.open)
            .map(|open| open.shows.part())
    }

    /// The month the calendar shows now, else today's.
    fn calendar_month(&self) -> (i32, u32) {
        use chrono::Datelike;
        match &self.popup {
            Some(popup::Popup {
                shows: popup::Shows::Calendar { shown },
                ..
            }) => *shown,
            _ => {
                let today = clock::now().date_naive();
                (today.year(), today.month())
            }
        }
    }

    /// Does what a part asks, on `place`.
    fn act(&mut self, ui: &mut Ui<Self>, place: Place, msg: &Msg) {
        let output = match place {
            Place::Screen(id)
            | Place::Popup(id)
            | Place::Tip(id)
            | Place::Toasts(id)
            | Place::Osd(id)
            | Place::Launcher(id)
            | Place::Auth(id)
            | Place::Dim(id)
            | Place::Backdrop(id)
            | Place::Wallpaper(id)
            | Place::Session(id) => Some(id),
            Place::Window => None,
        };
        match msg {
            Msg::Calendar => {
                use chrono::Datelike;
                let today = clock::now().date_naive();
                if let Some(output) = output {
                    let shown = (today.year(), today.month());
                    let showing = self
                        .popup
                        .as_ref()
                        .is_some_and(|open| open.panel.open && matches!(open.shows, popup::Shows::Calendar { .. }));
                    if showing {
                        self.close(ui);
                    } else {
                        self.show(ui, output, popup::Shows::Calendar { shown });
                    }
                }
            }
            Msg::MediaPopup => {
                if let Some(output) = output {
                    let showing = self
                        .popup
                        .as_ref()
                        .is_some_and(|open| open.panel.open && matches!(open.shows, popup::Shows::Media { .. }));
                    if showing {
                        self.close(ui);
                    } else if let Some(active) = self.active_media().cloned() {
                        let size = media::popup_size(self.media_players.len(), active.length_us.is_some());
                        if let Some(asks) = &self.media_asks {
                            let _ = asks.try_send(mpris::Ask::RefreshPosition(active.name.clone()));
                        }
                        self.sync_media_art(ui);
                        self.show(ui, output, popup::Shows::Media { size });
                        self.sync_media_tick(ui);
                    }
                }
            }
            Msg::MediaSelect(name) => {
                self.media_selected = Some(name.clone());
                if let Some(asks) = &self.media_asks {
                    let _ = asks.try_send(mpris::Ask::RefreshPosition(name.clone()));
                }
                self.changed(ui);
                self.refresh_media_popup(ui);
            }
            Msg::CalendarStep(steps) => {
                let (year, month) = self.calendar_month();
                // Up the wheel, back in time.
                let shown = calendar::step(year, month, -(steps.signum() as i32));
                if let Some(open) = &mut self.popup {
                    open.shows = popup::Shows::Calendar { shown };
                    open.stale = true;
                    ui.dirty(Place::Popup(open.output));
                }
            }
            Msg::CalendarToday => {
                use chrono::Datelike;
                let today = clock::now().date_naive();
                if let Some(open) = &mut self.popup {
                    open.shows = popup::Shows::Calendar {
                        shown: (today.year(), today.month()),
                    };
                    open.stale = true;
                    ui.dirty(Place::Popup(open.output));
                }
            }
            Msg::TrayDrawer => {
                self.tray_drawer = !self.tray_drawer;
                self.changed(ui);
            }
            Msg::TrayMenu(address) => {
                if let Some(output) = output {
                    let showing = self.popup.as_ref().is_some_and(|open| {
                        open.panel.open && matches!(&open.shows, popup::Shows::Menu { address: a, .. } if a == address)
                    });
                    if showing {
                        self.close(ui);
                    } else {
                        self.menu_asked = Some((output, address.clone()));
                        self.ask_tray(sni::Ask::Menu(address.clone(), 0));
                    }
                }
            }
            Msg::MenuOpen(id) => {
                if let Some(popup::Popup {
                    output,
                    shows: popup::Shows::Menu {
                        address, parent, trail, ..
                    },
                    ..
                }) = &mut self.popup
                {
                    trail.push(*parent);
                    self.menu_asked = Some((*output, address.clone()));
                    let ask = sni::Ask::Menu(address.clone(), *id);
                    self.ask_tray(ask);
                }
            }
            Msg::MenuBack => {
                if let Some(popup::Popup {
                    output,
                    shows: popup::Shows::Menu { address, trail, .. },
                    ..
                }) = &mut self.popup
                    && let Some(back) = trail.pop()
                {
                    self.menu_asked = Some((*output, address.clone()));
                    let ask = sni::Ask::Menu(address.clone(), back);
                    self.ask_tray(ask);
                }
            }
            Msg::MenuPick(id) => {
                // The bar's own menu: its one row.
                if let Some(popup::Popup {
                    shows: popup::Shows::Menu { address, .. },
                    ..
                }) = &self.popup
                    && address.is_empty()
                {
                    self.close(ui);
                    open_settings(Some("bar"));
                    return;
                }
                if let Some(popup::Popup {
                    shows: popup::Shows::Menu { address, .. },
                    ..
                }) = &self.popup
                {
                    let ask = sni::Ask::Pick(address.clone(), *id);
                    self.with_token(ui, place, activation::Waits::Tray(ask));
                }
                self.close(ui);
            }
            // A click on a tray item: it may show a window.
            Msg::TrayActivate(address) => {
                let ask = sni::Ask::Activate(address.clone());
                self.with_token(ui, place, activation::Waits::Tray(ask));
            }
            Msg::TraySecondary(address) => {
                let ask = sni::Ask::Secondary(address.clone());
                self.with_token(ui, place, activation::Waits::Tray(ask));
            }
            Msg::History => {
                if let Some(output) = output {
                    self.notes.unread = 0;
                    let rows = history::rows(&self.notes.list, &self.folded).len();
                    self.show(ui, output, popup::Shows::History { rows });
                    self.changed(ui);
                }
            }
            Msg::Settings(page) => {
                self.close(ui);
                open_settings(Some(page));
            }
            Msg::Session => self.session_ask(ui, None),
            Msg::Launcher => {
                self.close(ui);
                self.launcher_ask(ui, &[]);
            }
            Msg::Clipboard => {
                self.close(ui);
                self.launcher_ask(ui, &["open".into(), "/clip ".into()]);
            }
            Msg::ClipboardPause => {
                let paused = self.clipboard_paused();
                self.clipboard_pause(ui, !paused);
            }
            Msg::CopyUnits => {
                if !self.units.is_empty() {
                    ui.copy(self.units.join("\n"));
                }
            }
            Msg::Quiet => {
                self.quiet_until = None;
                self.quiet_gen = self.quiet_gen.wrapping_add(1);
                self.notes.set_quiet(!self.notes.quiet);
                self.refresh_history(ui);
                self.changed(ui);
            }
            Msg::QuietStep(steps) => {
                let delta: i64 = if *steps >= 0.0 { 30 } else { -30 };
                let next = if let Some(left) = self.quiet_left() {
                    let cur = left.as_secs().div_ceil(60) as i64;
                    (cur + delta).clamp(0, 720) as u64
                } else if delta > 0 {
                    30
                } else {
                    0
                };
                self.set_quiet_minutes(ui, next);
                self.refresh_history(ui);
                self.changed(ui);
            }
            Msg::HistoryClear(app) => {
                for id in self.notes.clear(app.as_deref()) {
                    self.tell(notify::Ask::Closed(id, notify::Reason::Dismissed));
                    if self.toasts.knows(id) {
                        self.leave_toast(ui, id);
                    }
                }
                self.refresh_history(ui);
                self.changed(ui);
            }
            Msg::HistoryFold(app) => {
                if !self.folded.remove(app) {
                    self.folded.insert(app.clone());
                }
                self.refresh_history(ui);
            }
            Msg::HistoryQuiet(app) => {
                let now = std::time::Instant::now();
                let current = self.quiet_apps.get(app).copied().filter(|q| q.is_active(now));
                match history::AppQuiet::next(current, now) {
                    Some(next) => {
                        self.quiet_apps.insert(app.clone(), next);
                    }
                    None => {
                        self.quiet_apps.remove(app);
                    }
                }
                self.arm_quiet_apps_timer(ui);
                self.refresh_history(ui);
            }
            Msg::HistoryUnquiet(app) => {
                if self.quiet_apps.remove(app).is_some() {
                    self.arm_quiet_apps_timer(ui);
                    self.refresh_history(ui);
                }
            }
            Msg::ToastQuiet(id, app) => {
                let now = std::time::Instant::now();
                let current = self.quiet_apps.get(app).copied().filter(|q| q.is_active(now));
                if let Some(next) = history::AppQuiet::next(current, now) {
                    self.quiet_apps.insert(app.clone(), next);
                    self.arm_quiet_apps_timer(ui);
                }
                self.leave_toast(ui, *id);
                self.refresh_history(ui);
            }
            Msg::HistoryRemove(id) => {
                if self.notes.remove(*id).is_some() {
                    self.tell(notify::Ask::Closed(*id, notify::Reason::Dismissed));
                }
                if self.toasts.knows(*id) {
                    self.leave_toast(ui, *id);
                }
                self.refresh_history(ui);
                self.changed(ui);
            }
            Msg::HistoryOpen(id) => {
                self.shot.act(*id, "default");
                let resident = self.notes.list.iter().any(|n| n.id == *id && n.resident);
                let closes = !resident && self.notes.remove(*id).is_some();
                let (id, key) = (*id, "default".to_owned());
                self.with_token(ui, place, activation::Waits::Invoke { id, key, closes });
                self.close(ui);
                self.changed(ui);
            }
            Msg::Control(msg) => control::act(self, ui, output, msg),
            Msg::ToastOpen(id) => self.toast_action(ui, place, *id, "default"),
            Msg::ToastAction(id, key) => self.toast_action(ui, place, *id, key),
            Msg::ToastClose(id) => self.leave_toast(ui, *id),
            Msg::ToastDraft(id, text) => {
                self.drafts.insert(*id, text.clone());
                if let Some(toast) = self.toasts.list.iter_mut().find(|t| t.id == *id) {
                    toast.stale = true;
                }
                ui.dirty(place);
            }
            Msg::ToastReply(id) => {
                let text = self.drafts.remove(id).unwrap_or_default();
                if !text.trim().is_empty() {
                    self.tell(notify::Ask::Reply(*id, text));
                    self.leave_toast(ui, *id);
                }
            }
            _ => self.act_plain(msg),
        }
    }

    /// Input on an open panel's layer: over the bar it is the bar's, over
    /// the panel the panel's; a press anywhere else closes it. Keys are the
    /// panel's, and Escape goes back a level, then closes.
    /// The launcher asked for: toggled, opened with words typed, or closed.
    fn launcher_ask(&mut self, ui: &mut Ui<Self>, words: &[String]) {
        // A script's lines to choose from: where to answer, how, and them.
        if words.first().map(String::as_str) == Some("dmenu") {
            let reply = words.get(1).map(std::path::PathBuf::from).unwrap_or_default();
            let options: Value = words
                .get(2)
                .and_then(|text| serde_json::from_str(text).ok())
                .unwrap_or_default();
            let flag = |name: &str| options.get(name).and_then(Value::as_bool).unwrap_or(false);
            let dmenu = launcher::Dmenu {
                reply,
                lines: words.get(3..).map(<[String]>::to_vec).unwrap_or_default(),
                prompt: options.get("prompt").and_then(Value::as_str).unwrap_or("").to_owned(),
                password: flag("password"),
                index: flag("index"),
                only_match: flag("only_match"),
                select: options.get("select").and_then(Value::as_str).map(str::to_owned),
            };
            if let Some(waiting) = self.launcher.take_dmenu() {
                dmenu_answer(&waiting, None);
            }
            let Some(output) = self.launcher_on.or_else(|| self.focused_output()) else {
                dmenu_answer(&dmenu.reply, None);
                return;
            };
            let Some(size) = ui
                .outputs()
                .into_iter()
                .find(|known| known.id == output)
                .map(|known| known.size)
            else {
                dmenu_answer(&dmenu.reply, None);
                return;
            };
            self.launcher.open_dmenu((size.0 as f32, size.1 as f32), dmenu);
            // Asked again while it closes, its layer takes the keys back too.
            self.launcher_on = Some(output);
            ui.refresh_surfaces();
            ui.dirty(Place::Launcher(output));
            return;
        }
        // Opened for something else, a script's lines go unchosen.
        if let Some(waiting) = self.launcher.take_dmenu() {
            dmenu_answer(&waiting, None);
        }
        let rest = |from: usize| words.get(from..).map(|words| words.join(" ")).unwrap_or_default();
        let (wants, text) = match words.first().map(String::as_str) {
            Some("open") => (Some(true), rest(1)),
            Some("close") => (Some(false), String::new()),
            Some("toggle") => (None, rest(1)),
            None => (None, String::new()),
            Some(_) => (Some(true), rest(0)),
        };
        if !wants.unwrap_or(!self.launcher.panel.open) {
            self.launcher_close(ui);
            return;
        }
        let Some(output) = self.launcher_on.or_else(|| self.focused_output()) else {
            return;
        };
        let Some(size) = ui
            .outputs()
            .into_iter()
            .find(|known| known.id == output)
            .map(|known| known.size)
        else {
            return;
        };
        self.launcher.terminal = self.config.launcher.terminal.clone();
        self.launcher.web = self.config.launcher.web.clone();
        self.launcher.files_root = self.config.launcher.files.clone();
        self.launcher.custom = self.config.launcher.modes.clone();
        self.launcher.capture = self.shot.offer(&self.config.shot.recorder, self.config.shot.delay);
        self.launcher.wallpapers = crate::wallpaper::resolve_folder(&self.config.wallpaper)
            .map(|dir| crate::wallpaper::list(&dir))
            .unwrap_or_default();
        let windows = self.launcher_windows();
        self.launcher.open((size.0 as f32, size.1 as f32), &text, windows);
        self.launcher_threads(ui);
        // Asked again while it closes, its layer takes the keys back too.
        self.launcher_on = Some(output);
        ui.refresh_surfaces();
        ui.dirty(Place::Launcher(output));
    }

    /// The windows there are, for the launcher to find: the focused one
    /// last, as the one to go to is seldom the one already there.
    fn launcher_windows(&self) -> Vec<launcher::Window> {
        let mut windows: Vec<&crate::niri::Window> = self.niri.windows.values().collect();
        windows.sort_by_key(|window| (window.is_focused, window.id));
        windows
            .into_iter()
            .map(|window| launcher::Window {
                id: window.id,
                title: window.title.clone().unwrap_or_default(),
                app_id: window.app_id.clone().unwrap_or_default(),
            })
            .collect()
    }

    fn launcher_input(&mut self, ui: &mut Ui<Self>, key: Place, input: &Input) {
        let done = self.launcher.input(input);
        if let Some(text) = self.launcher.clip.take() {
            ui.copy(text);
        }
        if std::mem::take(&mut self.launcher.paste) {
            ui.paste(key);
        }
        match done {
            launcher::Done::Close => self.launcher_close(ui),
            launcher::Done::Start(start) => {
                self.with_token(ui, key, activation::Waits::Start(start));
                self.launcher_close(ui);
            }
            launcher::Done::Focus(id) => {
                crate::niri::act(json!({ "FocusWindow": { "id": id } }));
                self.launcher_close(ui);
            }
            launcher::Done::Answer(answer) => {
                if let Some(reply) = self.launcher.take_dmenu() {
                    dmenu_answer(&reply, answer.as_deref());
                }
                self.launcher_close(ui);
            }
            launcher::Done::Shot(words) => {
                self.launcher_close(ui);
                self.shot_from_launcher(ui, words);
            }
            launcher::Done::Copy(text) => {
                ui.copy(text);
                self.launcher_close(ui);
            }
            launcher::Done::Type(text) => {
                ui.copy(text.clone());
                self.launcher_close(ui);
                type_later(text);
            }
            launcher::Done::Clip(what) => self.clipboard_done(ui, what),
            launcher::Done::Wallpaper(path) => {
                self.launcher_close(ui);
                let dir = crate::config::dir();
                if crate::wallpaper::set_path(&dir, &path.to_string_lossy()).is_ok() {
                    self.apply(ui, crate::config::load(&dir));
                }
            }
            launcher::Done::Redraw => ui.dirty(key),
            launcher::Done::Nothing => {}
        }
        self.launcher_threads(ui);
    }

    /// What the launcher wants done on threads of their own: the files
    /// listed, `qalc` asked; the answers come back as messages, the launcher
    /// never waiting on them.
    fn launcher_threads(&mut self, ui: &mut Ui<Self>) {
        if self.launcher.take_files() {
            let root = crate::files::root(&self.launcher.files_root);
            let sender = ui.sender();
            let _ = std::thread::Builder::new().name("files".into()).spawn(move || {
                let files = crate::files::list(&root);
                let _ = sender.send(Message::Files(std::sync::Arc::new(files)));
            });
        }
        if let Some(asked) = self.launcher.take_qalc() {
            let sender = ui.sender();
            let _ = std::thread::Builder::new().name("qalc".into()).spawn(move || {
                let answer = crate::calc::qalc(&asked);
                let _ = sender.send(Message::Qalc(asked, answer));
            });
        }
        if let Some(ask) = self.launcher.take_list() {
            let sender = ui.sender();
            let _ = std::thread::Builder::new().name("list".into()).spawn(move || {
                if let Some(listed) = ask.run() {
                    let _ = sender.send(Message::Listed(listed));
                }
            });
        }
    }

    /// The launcher closing: its surface goes once it has shrunk away.
    fn launcher_close(&mut self, ui: &mut Ui<Self>) {
        self.launcher.close();
        // Closed unchosen: the script waiting is told so.
        if let Some(reply) = self.launcher.take_dmenu() {
            dmenu_answer(&reply, None);
        }
        ui.refresh_surfaces();
        let Some(output) = self.launcher_on else { return };
        ui.dirty(Place::Launcher(output));
        let _ = ui
            .handle()
            .insert_source(Timer::from_duration(Duration::from_millis(50)), move |_, _, app| {
                let launcher = &app.shell.launcher;
                if launcher.panel.open {
                    TimeoutAction::Drop
                } else if launcher.panel.visible() {
                    TimeoutAction::ToDuration(Duration::from_millis(50))
                } else {
                    app.shell.launcher_on = None;
                    app.ui.refresh_surfaces();
                    TimeoutAction::Drop
                }
            });
    }

    fn popup_input(&mut self, ui: &mut Ui<Self>, output: OutputId, input: &Input) {
        let layer = Place::Popup(output);
        let beneath = Place::Screen(output);
        let Some(bar) = self.bar_on_screen(output) else { return };
        let Some(open) = &mut self.popup else { return };
        if let Some(at) = popup::at(input) {
            open.pointer = Some(at);
        }
        if matches!(input, Input::PointerLeave) {
            open.pointer = None;
        }
        let at = open.pointer;
        let over_bar = at.is_some_and(|(x, y)| bar.contains(x, y));
        let over_panel = at.is_some_and(|(x, y)| open.panel.open && open.panel.shape().contains(x, y));
        let mut messages = Vec::new();
        if matches!(
            input,
            Input::Key(_) | Input::KeyboardEnter | Input::KeyboardLeave | Input::Paste(_)
        ) {
            let response = open.panel.tree.input(input);
            if response.redraw {
                ui.dirty(layer);
            }
            if response.escaped {
                if let Some(back) = open.shows.back() {
                    messages.push(back);
                } else {
                    self.close(ui);
                    return;
                }
            }
            messages.extend(response.messages);
        } else if open.panel.tree.held() {
            // Something held in the panel (a slider, a scrollbar, a drag) keeps
            // the pointer even past the panel's edge, and letting go outside
            // does not close the panel.
            let response = open.panel.tree.input(input);
            if response.redraw {
                ui.dirty(layer);
            }
            if let Some(wake) = response.wake {
                ui.wake_after(layer, wake);
            }
            messages.extend(response.messages);
        } else if over_bar {
            if !open.on_bar {
                open.on_bar = true;
                open.panel.tree.input(&Input::PointerLeave);
                ui.dirty(layer);
            }
            let hovering = matches!(input, Input::PointerMove { .. } | Input::PointerEnter { .. });
            if let Some(surface) = self.surfaces.get_mut(&beneath) {
                let response = surface.tree.input(&popup::shifted(input, bar.x, bar.y));
                if response.redraw {
                    ui.dirty(beneath);
                }
                if let Some(wake) = response.wake {
                    ui.wake_after(beneath, wake);
                }
                messages.extend(response.messages);
            }
            // With a panel open, the pointer on another part with one opens
            // that one in its place.
            if hovering
                && self.config.bar.hover_switch
                && let Some((x, y)) = at
            {
                messages.extend(self.switch_to(output, x, y));
            }
        } else {
            if open.on_bar {
                open.on_bar = false;
                if let Some(surface) = self.surfaces.get_mut(&beneath) {
                    surface.tree.input(&Input::PointerLeave);
                    ui.dirty(beneath);
                }
            }
            let Some(open) = &mut self.popup else { return };
            if over_panel || !matches!(input, Input::Press { .. }) {
                let response = open
                    .panel
                    .tree
                    .input(if over_panel { input } else { &Input::PointerLeave });
                if response.redraw {
                    ui.dirty(layer);
                }
                if let Some(wake) = response.wake {
                    ui.wake_after(layer, wake);
                }
                messages.extend(response.messages);
            } else {
                self.close(ui);
                return;
            }
        }
        for message in &messages {
            self.act(ui, layer, message);
        }
    }

    /// With a panel open, what the pointer at `x`, `y` on the bar opens in
    /// its place, if it is on another part with a panel.
    fn switch_to(&self, output: OutputId, x: f32, y: f32) -> Option<Msg> {
        let open = self.popup.as_ref().filter(|open| open.panel.open)?;
        let over = |key: &str| self.part_on_screen(output, key).is_some_and(|rect| rect.contains(x, y));
        if over("clock") {
            return (!matches!(open.shows, popup::Shows::Calendar { .. })).then_some(Msg::Calendar);
        }
        if over("media") {
            return (!matches!(open.shows, popup::Shows::Media { .. })).then_some(Msg::MediaPopup);
        }
        if over("notifications") {
            return (!matches!(open.shows, popup::Shows::History { .. })).then_some(Msg::History);
        }
        let controls: [(&str, Option<&'static str>, bool); 4] = [
            ("control", None, true),
            ("network", Some("wifi"), self.config.bar.network.on_click.is_empty()),
            ("sound", Some("sound"), self.config.bar.sound.on_click.is_empty()),
            ("battery", Some("power"), self.config.bar.battery.on_click.is_empty()),
        ];
        for (part, page, own) in controls {
            if own && over(part) {
                let same = matches!(&open.shows, popup::Shows::Control { page: shown, .. } if *shown == page);
                return (!same).then_some(Msg::Control(control::Msg::Open(page, part)));
            }
        }
        let item = self.tray.iter().find(|item| {
            self.part_on_screen(output, &format!("tray:{}", item.address))
                .is_some_and(|rect| rect.contains(x, y))
        })?;
        let showing = matches!(&open.shows, popup::Shows::Menu { address, .. } if *address == item.address);
        let asked = self
            .menu_asked
            .as_ref()
            .is_some_and(|(_, address)| *address == item.address);
        (!showing && !asked && item.menu.is_some()).then(|| Msg::TrayMenu(item.address.clone()))
    }

    /// Does what a part asks that opens nothing of the bar's own.
    fn act_plain(&mut self, msg: &Msg) {
        match msg {
            Msg::Workspace(_) | Msg::Window(_) | Msg::WorkspaceStep(_) => workspaces::act(msg),
            Msg::LayoutStep(steps) => keyboard::act(*steps),
            Msg::Open(module) => self.open(*module),
            Msg::Volume(steps) => {
                let sound = &self.config.bar.sound;
                pw::change_volume(steps * sound.step, sound.max);
            }
            Msg::Mute => pw::toggle_mute(),
            Msg::RecordStop => {
                self.shot.stop();
            }
            Msg::MicVolume(steps) => pw::change_mic(steps * self.config.bar.sound.step),
            Msg::MicMute => pw::toggle_mic(),
            Msg::PlayPause
            | Msg::PrevTrack
            | Msg::NextTrack
            | Msg::MediaSeek(_)
            | Msg::MediaShuffle
            | Msg::MediaLoop => {
                if let (Some(player), Some(asks)) = (self.active_media().cloned(), &self.media_asks) {
                    let ask = match msg {
                        Msg::PlayPause => Some(mpris::Ask::PlayPause(player.name)),
                        Msg::PrevTrack => Some(mpris::Ask::Previous(player.name)),
                        Msg::NextTrack => Some(mpris::Ask::Next(player.name)),
                        Msg::MediaSeek(position_us) => player.track_id.map(|track_id| mpris::Ask::Seek {
                            name: player.name,
                            track_id,
                            position_us: *position_us,
                        }),
                        Msg::MediaShuffle => player.shuffle.map(|on| mpris::Ask::Shuffle(player.name, !on)),
                        Msg::MediaLoop => player
                            .loop_status
                            .map(|status| mpris::Ask::LoopStatus(player.name, status.next())),
                        _ => None,
                    };
                    if let Some(ask) = ask {
                        let _ = asks.try_send(ask);
                    }
                }
            }
            Msg::TrayScroll(address, steps) => self.ask_tray(sni::Ask::Scroll(address.clone(), steps.round() as i32)),
            // Opening things of the bar its own goes through `act`.
            _ => {}
        }
    }

    /// A part, as it shows on `place` now; None where it has nothing to show.
    fn module(&self, place: Place, module: Module) -> Option<El<Msg>> {
        let sizes = &self.theme.sizes;
        // Room either side of a part with words; one of icons alone is as wide
        // as it is tall, a circle under the pointer, as close to the next as
        // the icons of a row are.
        let pad = Edges {
            left: sizes.pad * 0.625,
            right: sizes.pad * 0.625,
            ..Edges::default()
        };
        let round = Edges {
            left: sizes.pad * 0.375,
            right: sizes.pad * 0.375,
            ..Edges::default()
        };
        match module {
            Module::Clock => {
                let mut parts = vec![El::text(&self.time, Type::Body).weight(600.0).tabular().rolling()];
                if let Some(date) = &self.date {
                    parts.push(El::text(date, Type::Body).weight(500.0));
                }
                Some(
                    El::press(sizes.gap * 0.75, parts, Some(Msg::Calendar))
                        .selected(self.open_part().as_deref() == Some("clock"))
                        .key("clock")
                        .padding(pad)
                        .height(Size::Fill(1.0)),
                )
            }
            Module::Launcher => Some(
                El::press(0.0, vec![El::icon("apps")], Some(Msg::Launcher))
                    .selected(self.launcher.panel.open)
                    .key("launcher")
                    .padding(round)
                    .height(Size::Fill(1.0))
                    .tooltip("Launcher"),
            ),
            Module::Layout => keyboard::view(&self.niri, pad),
            Module::Clipboard => Some(clipboard::part(self.clipboard_paused(), &self.theme, round)),
            Module::Units => (!self.units.is_empty()).then(|| {
                let tip = format!("Failed units: {}", self.units.join(", "));
                El::press(
                    4.0,
                    vec![
                        El::icon("alert").ink(yokoso_ui::el::Ink::Error),
                        El::text(self.units.len().to_string(), Type::Body)
                            .ink(yokoso_ui::el::Ink::Error)
                            .tabular(),
                    ],
                    Some(Msg::CopyUnits),
                )
                .key("units")
                .padding(pad)
                .height(Size::Fill(1.0))
                .tooltip(tip)
            }),
            Module::Session => Some(session::part(round, self.session.panel.open)),
            Module::Control => Some(control::part(round, self.open_part().as_deref() == Some("control"))),
            Module::Battery => battery::view(&self.power, &self.theme, pad, self.opens(module)),
            Module::Power => control::power::part(self, round),
            Module::Notifications => Some(history::bell(
                self.notes.unread,
                self.notes.list.len(),
                self.notes.quiet,
                self.quiet_left(),
                self.serving,
                self.open_part().as_deref() == Some("notifications"),
                &self.theme,
                round,
            )),
            Module::Media => media::view(
                self.active_media(),
                self.open_part().as_deref() == Some("media"),
                &self.theme,
                pad,
            ),
            Module::Privacy => privacy::view(
                &self.using,
                self.niri.casts,
                matches!(&self.mic, pw::Sound::Out(mic) if mic.muted),
                &self.theme,
                round,
                self.opens(module),
            ),
            Module::Tray => tray::view(
                &self.tray,
                &self.config.bar.tray,
                self.tray_drawer,
                self.theme.sizes.icon,
                self.open_part().as_deref(),
            ),
            Module::Sound => Some(sound::view(&self.sound, &self.theme, round, self.opens(module))),
            Module::Network => Some(network::view(
                &network::flying(&self.net, self.airplane),
                &self.config.bar.network.vpn,
                &self.theme,
                round,
                self.opens(module),
            )),
            Module::Workspaces => {
                let (output, width) = self.screen(place)?;
                workspaces::view(
                    &self.niri,
                    &output,
                    width,
                    self.config.bar.workspaces.apps,
                    &self.ws_icons,
                    &self.theme,
                )
            }
        }
    }

    /// The whole bar on `place`: its start, its middle, and its end, the
    /// middle in the middle however long the others are.
    fn view(&self, place: Place) -> El<Msg> {
        let bar = &self.config.bar;
        let gap = self.theme.sizes.gap / 3.0;
        let parts = |modules: &[Module]| -> Vec<El<Msg>> {
            modules
                .iter()
                .filter_map(|module| self.module(place, *module))
                // Moved to another place, a part glides there; new, it
                // comes in, and taken off, it fades where it was.
                .map(|part| part.glide().roams())
                .collect()
        };
        let mut end = vec![El::spacer().width(Size::Fill(1.0))];
        end.extend(capture::part(self.shot.recording.is_some(), &self.theme).map(|part| part.glide().roams()));
        end.extend(parts(&bar.right));
        El::row(
            0.0,
            vec![
                El::row(gap, parts(&bar.left))
                    .align(Align::Center)
                    .width(Size::Fill(1.0))
                    .height(Size::Fill(1.0)),
                El::row(gap, parts(&bar.center))
                    .align(Align::Center)
                    .height(Size::Fill(1.0)),
                El::row(gap, end)
                    .align(Align::Center)
                    .width(Size::Fill(1.0))
                    .height(Size::Fill(1.0)),
            ],
        )
        .align(Align::Center)
        .padding(Edges::all(4.0))
        .fill()
    }
}

/// The answer to a script's lines, to the socket `yokoso dmenu` waits on:
/// the line chosen, or none.
fn dmenu_answer(reply: &std::path::Path, answer: Option<&str>) {
    use std::io::Write;
    match std::os::unix::net::UnixStream::connect(reply) {
        Ok(mut stream) => {
            let _ = writeln!(stream, "{}", json!({ "answer": answer }));
        }
        Err(error) => tracing::warn!(%error, reply = %reply.display(), "dmenu not answered"),
    }
}

/// `text` typed where the keys go once the launcher has given them back,
/// by `wtype` where it is installed; it is on the clipboard either way.
fn type_later(text: String) {
    let wtype = std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join("wtype").is_file()));
    if !wtype {
        return;
    }
    let _ = std::thread::Builder::new().name("type".into()).spawn(move || {
        std::thread::sleep(Duration::from_millis(250));
        let _ = std::process::Command::new("wtype")
            .arg(&text)
            .stdin(std::process::Stdio::null())
            .status();
    });
}

/// Starts `program` on its own: the bar never waits on it, and it is
/// reaped when it ends.
/// Runs `program` with `args` and `env` added to its environment, not
/// waiting on it.
fn run_with(program: &str, args: &[String], env: &[(&str, &str)]) {
    match std::process::Command::new(program)
        .args(args)
        .envs(env.iter().copied())
        .stdin(std::process::Stdio::null())
        .spawn()
    {
        Ok(mut child) => {
            let _ = std::thread::Builder::new()
                .name("reaper".into())
                .spawn(move || child.wait());
        }
        Err(error) => tracing::warn!(%error, program, "could not run"),
    }
}

fn run(program: &str, args: &[String]) {
    run_with(program, args, &[]);
}

/// The settings window, at `page`: another process, this very program.
fn open_settings(page: Option<&str>) {
    let exe = std::env::current_exe().map_or_else(|_| "yokoso".to_owned(), |exe| exe.display().to_string());
    let mut args = vec!["settings".to_owned()];
    args.extend(page.map(str::to_owned));
    run(&exe, &args);
}

/// The right button, as the kernel numbers it.
const BTN_RIGHT: u32 = 0x111;

/// Timers fire this long after the change, never just before it.
const SLACK: Duration = Duration::from_millis(5);

/// The keys the bar's parts are laid out by, for `msg dump`.
const PART_KEYS: [&str; 14] = [
    "launcher",
    "workspaces",
    "media",
    "clock",
    "privacy",
    "tray",
    "layout",
    "network",
    "sound",
    "battery",
    "power",
    "control",
    "notifications",
    "session",
];

/// The screens a bar goes on: those the config names, by description or
/// connector; else the main one, the built-in screen or the first.
pub fn chosen<'a>(outputs: &'a [Output], screens: &[String]) -> Vec<&'a Output> {
    if !screens.is_empty() {
        return outputs
            .iter()
            .filter(|output| {
                screens
                    .iter()
                    .any(|screen| *screen == output.name || output.description.contains(screen.as_str()))
            })
            .collect();
    }
    let built_in = |output: &&Output| ["eDP", "LVDS", "DSI"].iter().any(|kind| output.name.starts_with(kind));
    outputs.iter().find(built_in).or(outputs.first()).into_iter().collect()
}

impl Shell for Bar {
    type Key = Place;
    type Message = Message;

    fn message(&mut self, ui: &mut Ui<Self>, message: Message) {
        // What the open control center shows of the shell, to build it anew
        // only if that changed; with a new config, always.
        let reload = matches!(&message, Message::Config(_));
        let seen = control::seen(self);
        self.cause = match &message {
            Message::Config(_) => "config",
            Message::Niri(_) => "niri",
            Message::Power(_) => "battery",
            Message::Net(_) => "network",
            Message::Airplane(_) => "airplane",
            Message::Sound(_) => "sound",
            Message::Tray(_) => "tray",
            Message::Media(_) | Message::MediaArt(..) => "media",
            Message::Notes(_) => "notifications",
            Message::Brightness(_) => "brightness",
            Message::Qalc(..) => "launcher",
            Message::Files(_) => "launcher",
            Message::Wallpaper(_) => "wallpaper",
            Message::Control(_) => "control",
            Message::Polkit(_) => "polkit",
            Message::Token(..) => "activation",
            Message::Logind(_) => "logind",
            Message::Listed(_) => "launcher",
            Message::SessionCan(_) => "session",
            Message::Shot(_) => "capture",
            Message::ClipImage { .. } | Message::ClipThumb(..) => "clipboard",
            Message::Units(_) => "units",
        };
        match message {
            Message::Token(waits, token) => self.go_on(waits, token),
            Message::Config(loaded) => self.apply(ui, *loaded),
            Message::Control(heard) => control::heard(self, ui, heard),
            Message::Polkit(said) => self.polkit_said(ui, said),
            Message::Logind(said) => self.logind_said(ui, said),
            Message::Notes(said) => self.notified(ui, said),
            Message::Shot(said) => self.shot_said(ui, said),
            Message::ClipImage {
                mime,
                bytes,
                width,
                height,
                thumb,
            } => self.clipboard_copied_image(ui, mime, bytes, width, height, thumb),
            Message::ClipThumb(id, thumb) => self.clipboard_thumb(ui, id, thumb),
            Message::Units(failed) => {
                if failed != self.units {
                    self.units = failed;
                    self.changed(ui);
                }
            }
            Message::Brightness(level) => {
                let before = self.brightness.replace(level);
                if before.is_some_and(|before| (before - level).abs() > 0.001) {
                    self.show_osd(ui, osd::Shows::Brightness { level });
                }
            }
            Message::Media(players) => {
                if players != self.media_players {
                    self.media_players = players;
                    if let Some(selected) = &self.media_selected
                        && !self.media_players.iter().any(|p| p.name == *selected)
                    {
                        self.media_selected = None;
                    }
                    self.media = self.media_players.first().cloned();
                    self.changed(ui);
                    self.refresh_media_popup(ui);
                }
            }
            Message::MediaArt(url, pic) => {
                if self.media_art.as_ref().is_some_and(|(cached, _)| *cached == url) {
                    self.media_art = Some((url, pic));
                    if let Some(open) = &mut self.popup
                        && open.panel.open
                        && matches!(open.shows, popup::Shows::Media { .. })
                    {
                        open.stale = true;
                        ui.dirty(Place::Popup(open.output));
                    }
                }
            }
            Message::Tray(sni::Said::Items(items)) => {
                if items != self.tray {
                    let seen = tray::looks(&items) != tray::looks(&self.tray);
                    self.tray = items;
                    self.changed_if(ui, seen);
                }
            }
            Message::Tray(sni::Said::Menu {
                address,
                parent,
                entries,
            }) => {
                // As asked for: the menu opens, or goes a level on or back.
                if let Some((output, asked)) = self.menu_asked.take()
                    && asked == address
                {
                    let trail = match &self.popup {
                        Some(popup::Popup {
                            shows: popup::Shows::Menu { address: a, trail, .. },
                            panel,
                            ..
                        }) if *a == address && panel.open => trail.clone(),
                        _ => Vec::new(),
                    };
                    let trail = if parent == 0 { Vec::new() } else { trail };
                    self.show(
                        ui,
                        output,
                        popup::Shows::Menu {
                            address,
                            parent,
                            entries,
                            trail,
                        },
                    );
                }
            }
            Message::Sound(heard) => {
                self.control.sound.mix = heard.mix;
                if heard.sound != self.sound || heard.using != self.using || heard.mic != self.mic {
                    let said = osd::sound_change(&self.sound, &heard.sound, &self.mic, &heard.mic);
                    self.sound = heard.sound;
                    self.using = heard.using;
                    self.mic = heard.mic;
                    self.changed(ui);
                    if let Some(said) = said {
                        self.show_osd(ui, said);
                    }
                }
            }
            Message::Net(net) => {
                if net != self.net {
                    let named = &self.config.bar.network.vpn;
                    let airplane = self.airplane;
                    let seen = network::looks(&network::flying(&net, airplane), named)
                        != network::looks(&network::flying(&self.net, airplane), named);
                    self.net = net;
                    self.changed_if(ui, seen);
                }
            }
            Message::Airplane(airplane) => {
                if airplane != self.airplane {
                    let named = &self.config.bar.network.vpn;
                    let seen = network::looks(&network::flying(&self.net, airplane), named)
                        != network::looks(&network::flying(&self.net, self.airplane), named);
                    self.airplane = airplane;
                    self.changed_if(ui, seen);
                }
            }
            Message::Power(power) => {
                if power != self.power {
                    let was_battery = self.on_battery();
                    let seen = battery::looks(&power) != battery::looks(&self.power);
                    self.power = power;
                    if self.on_battery() != was_battery {
                        self.idle_count(ui);
                    }
                    self.check_low_battery(ui);
                    self.changed_if(ui, seen);
                }
            }
            Message::Wallpaper(loaded) if loaded.blurred() => {
                let fade = self.wallpaper_fade();
                if let Some(output) = self.backdrop.loaded(*loaded, fade, |picture| ui.image(picture)) {
                    ui.dirty(Place::Backdrop(output));
                }
            }
            Message::Wallpaper(loaded) => {
                let fade = self.wallpaper_fade();
                if let Some(output) = self.wallpaper.loaded(*loaded, fade, |picture| ui.image(picture)) {
                    ui.dirty(Place::Wallpaper(output));
                }
            }
            Message::SessionCan(can) => self.session_can(ui, can),
            Message::Files(files) => {
                self.launcher.files_listed(files);
                if let Some(output) = self.launcher_on {
                    ui.dirty(Place::Launcher(output));
                }
            }
            Message::Qalc(asked, answer) => {
                self.launcher.qalc_answered(asked, answer);
                if let Some(output) = self.launcher_on {
                    ui.dirty(Place::Launcher(output));
                }
            }
            Message::Listed(listed) => {
                self.launcher.listed(listed);
                self.launcher_threads(ui);
                if let Some(output) = self.launcher_on {
                    ui.dirty(Place::Launcher(output));
                }
            }
            Message::Niri(event) => {
                let before = self.niri.shown();
                let layouts = self.niri.layouts.clone();
                if self.niri.apply(event) {
                    self.refresh_ws_icons();
                    if let Some(output) = self.launcher_on {
                        let windows = self.launcher_windows();
                        self.launcher.set_windows(windows);
                        ui.dirty(Place::Launcher(output));
                    }
                    let seen = self.niri.shown() != before;
                    self.changed_if(ui, seen);
                    // Another layout of the same ones: the OSD names it.
                    let now = &self.niri.layouts;
                    if now.names == layouts.names
                        && now.current_idx != layouts.current_idx
                        && let Some(name) = now.names.get(now.current_idx).cloned()
                    {
                        self.show_osd(ui, osd::Shows::Layout { name });
                    }
                }
            }
        }
        if seen.is_some() && (reload || control::seen(self) != seen) {
            control::refresh(self, ui);
        }
    }

    fn idle(&mut self, ui: &mut Ui<Self>, id: yokoso_ui::idle::IdleId, event: yokoso_ui::idle::IdleEvent) {
        self.cause = "idle";
        self.idle_heard(ui, id, event);
    }

    fn clipboard(&mut self, ui: &mut Ui<Self>, event: yokoso_ui::data_control::Event) {
        self.cause = "clipboard";
        self.clipboard_heard(ui, event);
    }

    fn surfaces(&self, outputs: &[Output]) -> Vec<(Place, Spec)> {
        *self.screens.borrow_mut() = outputs
            .iter()
            .map(|output| {
                (
                    output.id,
                    (output.name.clone(), output.size.0 as f32, output.size.1 as f32),
                )
            })
            .collect();
        let bar = &self.config.bar;
        if self.hidden {
            return self.overlays(outputs);
        }
        if self.window {
            let spec = WindowSpec {
                title: "yokoso bar".into(),
                app_id: "yokoso".into(),
                size: (WINDOW_WIDTH, (bar.height + 2.0 * bar.margin) as u32),
            };
            return vec![(Place::Window, Spec::Window(spec))];
        }
        let margin = bar.margin.round() as i32;
        let (edge, margins) = match bar.position {
            Edge::Top => (Anchor::TOP, (margin, margin, 0, margin)),
            Edge::Bottom => (Anchor::BOTTOM, (0, margin, margin, margin)),
        };
        let mut all: Vec<(Place, Spec)> = chosen(outputs, &bar.screens)
            .into_iter()
            .map(|output| {
                let spec = LayerSpec {
                    output: output.id,
                    layer: Layer::Top,
                    anchor: edge | Anchor::LEFT | Anchor::RIGHT,
                    size: (0, bar.height.round() as u32),
                    margin: margins,
                    exclusive_zone: bar.height.round() as i32,
                    keyboard: KeyboardInteractivity::None,
                    namespace: "yokoso-bar".into(),
                    through: false,
                };
                (Place::Screen(output.id), Spec::Layer(spec))
            })
            .collect();
        // An open panel: over the whole screen, the bar too, and the keys
        // its own while it is there.
        if let Some(open) = &self.popup
            && outputs.iter().any(|output| output.id == open.output)
        {
            let spec = LayerSpec {
                output: open.output,
                layer: Layer::Overlay,
                anchor: Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
                size: (0, 0),
                margin: (0, 0, 0, 0),
                exclusive_zone: -1,
                keyboard: KeyboardInteractivity::Exclusive,
                namespace: "yokoso-panel".into(),
                through: false,
            };
            all.push((Place::Popup(open.output), Spec::Layer(spec)));
        }
        // The launcher: over all of a screen, the keys its own.
        if let Some(output) = self
            .launcher_on
            .filter(|id| outputs.iter().any(|output| output.id == *id))
        {
            let spec = LayerSpec {
                output,
                layer: Layer::Overlay,
                anchor: Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
                size: (0, 0),
                margin: (0, 0, 0, 0),
                exclusive_zone: -1,
                keyboard: if self.launcher.panel.open {
                    KeyboardInteractivity::Exclusive
                } else {
                    // Closing, it gives the keys back at once.
                    KeyboardInteractivity::None
                },
                namespace: "yokoso-launcher".into(),
                through: false,
            };
            all.push((Place::Launcher(output), Spec::Layer(spec)));
        }
        // The authentication dialog: as the launcher is, the keys its own.
        if let Some(output) = self.auth_on.filter(|id| outputs.iter().any(|output| output.id == *id)) {
            let spec = auth::layer(output, self.auth.panel.open);
            all.push((Place::Auth(output), Spec::Layer(spec)));
        }
        all.extend(self.session_surface(outputs));
        // A tooltip's strip: just past the bar, the screen across, wherever
        // the compositor put the bar, as it keeps clear of every bar there.
        if let Some(output) = self.tip
            && all.iter().any(|(place, _)| *place == Place::Screen(output))
        {
            let spec = LayerSpec {
                output,
                layer: Layer::Overlay,
                anchor: edge | Anchor::LEFT | Anchor::RIGHT,
                size: (0, TIP_TALL as u32),
                margin: (0, 0, 0, 0),
                exclusive_zone: 0,
                keyboard: KeyboardInteractivity::None,
                namespace: "yokoso-tip".into(),
                through: true,
            };
            all.push((Place::Tip(output), Spec::Layer(spec)));
        }
        all.extend(self.overlays(outputs));
        all
    }

    fn input(&mut self, ui: &mut Ui<Self>, key: Place, input: &Input) {
        if let Place::Auth(_) = key {
            self.auth_input(ui, key, input);
            return;
        }
        if let Place::Wallpaper(_) | Place::Backdrop(_) = key {
            return;
        }
        if let Place::Launcher(_) = key {
            self.launcher_input(ui, key, input);
            return;
        }
        if let Place::Session(_) = key {
            self.session_input(ui, key, input);
            return;
        }
        self.cause = "input";
        if let Place::Toasts(_) = key {
            self.toasts_input(ui, key, input);
            return;
        }
        if let Place::Popup(output) = key {
            self.popup_input(ui, output, input);
            return;
        }
        let Some(surface) = self.surfaces.get_mut(&key) else {
            return;
        };
        let response = surface.tree.input(input);
        if response.redraw {
            ui.dirty(key);
        }
        if let Some(wake) = response.wake {
            ui.wake_after(key, wake);
        }
        for message in &response.messages {
            self.act(ui, key, message);
        }
        if let Place::Screen(output) = key {
            self.follow_tip(ui, output, response.wake);
        }
        // Scroll wheel on empty bar space: configurable per left/center/right third.
        if let Input::Scroll(scroll) = input
            && response.messages.is_empty()
            && !scroll.stop
        {
            let steps = if scroll.steps_y != 0.0 {
                -scroll.steps_y
            } else {
                -scroll.y / 15.0
            };
            if steps.abs() > 0.01 {
                let width = self
                    .surfaces
                    .get(&key)
                    .and_then(|surface| surface.tree.nodes().first())
                    .map_or(0.0, |node| node.rect.w);
                if width > 0.0 {
                    let action = if scroll.x < width / 3.0 {
                        self.config.bar.wheel.left
                    } else if scroll.x > width * 2.0 / 3.0 {
                        self.config.bar.wheel.right
                    } else {
                        self.config.bar.wheel.center
                    };
                    match action {
                        crate::config::WheelAction::None => {}
                        crate::config::WheelAction::Volume => self.act_plain(&Msg::Volume(steps)),
                        crate::config::WheelAction::Brightness => {
                            let cur = self.brightness.unwrap_or(0.5);
                            let step = self.config.bar.wheel.brightness_step.clamp(1.0, 50.0) / 100.0;
                            crate::backlight::set((cur + steps * step).clamp(0.01, 1.0));
                        }
                        crate::config::WheelAction::Workspaces => self.act_plain(&Msg::WorkspaceStep(steps)),
                        crate::config::WheelAction::Media => {
                            let msg = if steps > 0.0 { Msg::PrevTrack } else { Msg::NextTrack };
                            self.act_plain(&msg);
                        }
                    }
                }
            }
        }
        // The right button where nothing takes it: the bar's own menu.
        if let (
            Place::Screen(output),
            Input::Release {
                button: BTN_RIGHT, x, ..
            },
        ) = (key, input)
            && response.messages.is_empty()
            && self
                .surfaces
                .get(&key)
                .is_some_and(|surface| surface.tree.hovered.is_none())
        {
            self.bar_menu(ui, output, *x);
        }
    }

    fn update(&mut self, key: Place, time: &FrameTime) -> bool {
        if let Place::Auth(_) = key {
            return self.auth.update(time.dt as f32, time.now, &self.theme);
        }
        if let Place::Wallpaper(output) = key {
            return self.wallpaper.update(output, time.now);
        }
        if let Place::Backdrop(output) = key {
            return self.backdrop.update(output, time.now);
        }
        if let Place::Dim(_) = key {
            return self.idle.update(time.now, &self.config.idle, self.theme.motion.mode);
        }
        if let Place::Launcher(_) = key {
            return self.launcher.update(time.dt as f32, time.now, &self.theme);
        }
        if let Place::Session(_) = key {
            return self.session.update(time.dt as f32, time.now, &self.theme);
        }
        if let Place::Toasts(_) = key {
            return self.toasts.update(time.dt as f32, time.now, &self.theme);
        }
        if let Place::Osd(_) = key {
            return self.osd.update(time.dt as f32, time.now, &self.theme);
        }
        if let Place::Tip(output) = key {
            // The bar's own frames move the tooltip; this one only sees it
            // is due, as it may wake first.
            return match self.surfaces.get_mut(&Place::Screen(output)) {
                Some(surface) => {
                    surface.tree.show_due_tip(time.now);
                    surface.tree.tip_moving()
                }
                None => false,
            };
        }
        if let Place::Popup(_) = key {
            return match &mut self.popup {
                Some(open) => open.panel.update(time.dt as f32, time.now, &self.theme),
                None => false,
            };
        }
        let Some(surface) = self.surfaces.get_mut(&key) else {
            return false;
        };
        let dt = time.dt as f32;
        let mut moving = surface.tree.update(dt, time.now, &self.theme);
        if let Some(frame) = &mut surface.frame {
            let feel = self.theme.motion.feel(Part::Micro);
            for spring in frame {
                moving |= spring.step(dt, &feel);
            }
        }
        moving
    }

    fn layout(&mut self, key: Place, view: &View, text: &mut Text) {
        if let Place::Auth(_) = key {
            self.auth.layout(view, text, &self.theme);
            return;
        }
        if let Place::Wallpaper(output) = key {
            let background = self.theme.colors.surface;
            self.wallpaper.layout(output, view, &self.config.wallpaper, background);
            return;
        }
        if let Place::Dim(_) = key {
            return;
        }
        if let Place::Backdrop(output) = key {
            let background = self.theme.colors.surface;
            self.backdrop.layout(output, view, &self.config.wallpaper, background);
            return;
        }
        if let Place::Launcher(_) = key {
            self.launcher.layout(view, text, &self.theme);
            return;
        }
        if let Place::Session(_) = key {
            self.session.layout(view, text, &self.theme);
            return;
        }
        if let Place::Osd(_) = key {
            self.osd.layout(view, text, &self.theme);
            return;
        }
        if let Place::Toasts(_) = key {
            let (notes, drafts, theme) = (&self.toast_notes, &self.drafts, &self.theme);
            self.toasts.layout(view, text, theme, |id| {
                let draft = drafts.get(&id).map_or("", String::as_str);
                notes.get(&id).map(|n| toasts::view(n, draft, theme))
            });
            return;
        }
        if let Place::Popup(_) = key {
            let content = self
                .popup
                .as_ref()
                .filter(|open| open.stale)
                .map(|open| match &open.shows {
                    popup::Shows::Calendar { shown } => calendar::view(*shown, clock::now().date_naive(), &self.theme),
                    popup::Shows::Media { .. } => {
                        let active = self.active_media().cloned().unwrap_or_default();
                        let art = self
                            .media_art
                            .as_ref()
                            .filter(|(url, _)| *url == active.art_url)
                            .and_then(|(_, pic)| pic.as_ref());
                        media::popup_view(
                            &self.media_players,
                            &active,
                            art,
                            std::time::Instant::now(),
                            &self.theme,
                        )
                    }
                    popup::Shows::Menu { entries, trail, .. } => {
                        popup::menu_view(entries, !trail.is_empty(), &self.theme)
                    }
                    popup::Shows::History { .. } => {
                        let rows = history::rows(&self.notes.list, &self.folded);
                        history::view(
                            &self.notes.list,
                            &rows,
                            self.notes.quiet,
                            self.quiet_left(),
                            &self.quiet_apps,
                            &self.theme,
                        )
                    }
                    popup::Shows::Control { page, .. } => control::view(self, *page),
                });
            if let Some(open) = &mut self.popup {
                if let Some(content) = content {
                    open.panel.set(content);
                    open.stale = false;
                    let max_h = (view.height - self.config.bar.height - self.config.bar.margin * 3.0).max(80.0);
                    let top = self.config.bar.position == Edge::Top;
                    open.panel.fit_height(max_h, top, view.scale, text, &self.theme);
                }
                open.panel.layout(view, text, &self.theme);
            }
            return;
        }
        if let Place::Tip(_) = key {
            return;
        }
        let rect = self.rect(key, view);
        let fresh = self
            .surfaces
            .get(&key)
            .is_none_or(|surface| surface.built != self.generation);
        let content = fresh.then(|| self.view(key));
        let active = self.active_workspace(key);
        let generation = self.generation;
        let surface = self.surfaces.entry(key).or_default();
        if let Some(content) = content {
            surface.tree.set(content);
            surface.built = generation;
        }
        // On a screen, tooltips show in their strip past the bar.
        if let Place::Screen(_) = key {
            surface.tree.tips_apart();
        }
        surface.tree.set_origin(rect.x, rect.y);
        let inside = View {
            width: rect.w,
            height: rect.h,
            scale: view.scale,
        };
        if surface.tree.needs_layout(&inside) {
            surface.tree.layout(&inside, text, &self.theme);
        }
        // The active workspace's frame: there at once the first time, then
        // gliding from one workspace to the next.
        match active.and_then(|id| surface.tree.rect_of(workspaces::key(id))) {
            Some(to) => {
                let to = [to.x, to.y, to.w, to.h];
                match &mut surface.frame {
                    Some(frame) => {
                        for (spring, to) in frame.iter_mut().zip(to) {
                            spring.to(to);
                        }
                    }
                    None => surface.frame = Some(to.map(Spring::pixels)),
                }
            }
            None => surface.frame = None,
        }
    }

    fn render(&self, key: Place, frame: &mut Frame) {
        if let Place::Auth(_) = key {
            self.auth.render(frame, &self.theme);
            return;
        }
        let theme = &self.theme;
        if let Place::Wallpaper(output) = key {
            self.wallpaper.render(output, frame);
            return;
        }
        if let Place::Dim(_) = key {
            self.idle_render(frame);
            return;
        }
        if let Place::Backdrop(output) = key {
            self.backdrop.render(output, frame);
            return;
        }
        if let Place::Launcher(_) = key {
            self.launcher.render(frame, theme);
            return;
        }
        if let Place::Session(_) = key {
            self.session.render(frame, theme);
            return;
        }
        if let Place::Toasts(_) = key {
            self.toasts.render(frame, theme);
            return;
        }
        if let Place::Osd(_) = key {
            self.osd.render(frame, theme);
            return;
        }
        if let Place::Popup(_) = key {
            if let Some(open) = &self.popup {
                open.panel.render(frame, theme);
            }
            return;
        }
        if let Place::Tip(output) = key {
            // The bar's tooltips, from where the bar is to where the strip
            // is: its side margin across, its edge along.
            if let Some(surface) = self.surfaces.get(&Place::Screen(output)) {
                let bar = &self.config.bar;
                let dy = match bar.position {
                    Edge::Top => -bar.height,
                    Edge::Bottom => TIP_TALL,
                };
                surface.tree.paint_tips(frame, theme, bar.margin, dy);
            }
            return;
        }
        let view = frame.view();
        let rect = self.rect(key, &view);
        frame.fill(rect, theme.sizes.radius, theme.colors.surface_container);
        let Some(surface) = self.surfaces.get(&key) else {
            return;
        };
        surface.tree.paint(frame, theme);
        if let Some(springs) = &surface.frame {
            let [x, y, w, h] = springs.map(|spring| spring.value);
            let at = Rect::new(x, y, w, h);
            frame.ring(at, (h / 2.0).min(theme.sizes.radius), 1.5, theme.colors.primary);
        }
    }

    fn damage(&mut self, key: Place) -> Option<Vec<Rect>> {
        match key {
            Place::Wallpaper(output) => self.wallpaper.damage(output),
            Place::Backdrop(output) => self.backdrop.damage(output),
            _ => None,
        }
    }

    fn input_region(&self, key: Place) -> Option<Vec<Rect>> {
        match key {
            Place::Toasts(_) => Some(self.toasts.rects()),
            _ => None,
        }
    }

    fn wake(&self, key: Place) -> Option<Duration> {
        if let Place::Auth(_) = key {
            return self.auth.wake();
        }
        if let Place::Dim(_) = key {
            return None;
        }
        if let Place::Launcher(_) = key {
            return self.launcher.wake();
        }
        if let Place::Session(_) = key {
            return self.session.wake();
        }
        if let Place::Osd(_) = key {
            return self.osd.wake();
        }
        if let Place::Toasts(_) = key {
            return if self.toasts.moving() {
                Some(Duration::ZERO)
            } else {
                self.toasts.wake()
            };
        }
        if let Place::Popup(_) = key {
            return self.popup.as_ref().and_then(|open| open.panel.wake());
        }
        if let Place::Tip(output) = key {
            // Frames while it fades, and one when it is due.
            let tree = &self.surfaces.get(&Place::Screen(output))?.tree;
            return if tree.tip_moving() {
                Some(Duration::ZERO)
            } else {
                tree.wake()
            };
        }
        let surface = self.surfaces.get(&key)?;
        // The frame was sent somewhere new at layout: it moves from the next
        // frame on.
        let gliding = surface.frame.is_some_and(|frame| frame.iter().any(Spring::is_moving));
        if gliding {
            return Some(Duration::ZERO);
        }
        surface.tree.wake()
    }
}

impl crate::ipc::Answer for Bar {
    fn answer(&mut self, ui: &mut Ui<Self>, words: &[String]) -> Result<Value, String> {
        match words.first().map(String::as_str) {
            // The sound page asked for its state, or to do something.
            Some("control") if words.len() > 2 && words[1] == "sound" => control::sound::ask(self, &words[2..]),
            Some("ping") => Ok(json!("pong")),
            // The Wi-Fi page by words: `control wifi list`, `connect`, and the rest.
            Some("control") if words.get(1).map(String::as_str) == Some("wifi") => {
                control::wifi::answer(self, &words[2..])
            }
            Some("launcher") => {
                self.launcher_ask(ui, &words[1..]);
                Ok(json!(null))
            }
            Some("night") => self.night_ask(ui, &words[1..]),
            // The lock screen is a process of its own: only started here.
            Some("lock") => crate::lock::spawn().map(|()| json!(null)),
            Some("idle") => self.idle_ask(ui, &words[1..]),
            Some("session") => self.session_answer(ui, &words[1..]),
            Some("shot") => self.shot_ask(ui, &words[1..]),
            Some("clipboard") => self.clipboard_ask(ui, &words[1..]),
            Some("reload") => {
                self.apply(ui, crate::config::load(&crate::config::dir()));
                match &self.config_error {
                    Some(error) => Err(error.clone()),
                    None => Ok(json!(null)),
                }
            }
            Some("bar") => {
                self.hidden = match words.get(1).map(String::as_str) {
                    Some("show") => false,
                    Some("hide") => true,
                    Some("toggle") | None => !self.hidden,
                    Some(other) => return Err(format!("show, hide or toggle, not {other}")),
                };
                ui.refresh_surfaces();
                Ok(json!(!self.hidden))
            }
            // The control center's power page, asked without the panel: the
            // profile and the battery as it says them; a profile asked for by
            // name, or the next one.
            Some("control") if words.get(1).map(String::as_str) == Some("power") => {
                control::power::answer(self, ui, &words[2..])
            }
            // The control center's Bluetooth page, asked without the panel: the
            // adapter and its devices; a device connected, paired, forgotten by
            // its address, the pairing's question answered.
            Some("control") if words.get(1).map(String::as_str) == Some("bluetooth") => {
                control::bluetooth::answer(self, ui, &words[2..])
            }
            // The control center itself: shown at a page, or put away.
            Some("control") => control::ask(self, ui, &words[1..]),
            // The settings window, at a page: another process.
            Some("settings") => {
                open_settings(words.get(1).map(String::as_str));
                Ok(json!(null))
            }
            Some("wallpaper") => self.wallpaper_ask(ui, &words[1..]),
            // A pill to see how it looks, as the settings window asks: the
            // first kind the config does not hide, as things are now.
            Some("osd") if words.get(1).map(String::as_str) == Some("try") => {
                let out = |sound: &pw::Sound| match sound {
                    pw::Sound::Out(out) => Some(out.clone()),
                    _ => None,
                };
                let (sound, mic) = (out(&self.sound), out(&self.mic));
                let layouts = &self.niri.layouts;
                let kinds = [
                    osd::Shows::Volume {
                        level: sound.as_ref().map_or(0.5, |out| out.volume),
                        muted: sound.as_ref().is_some_and(|out| out.muted),
                    },
                    osd::Shows::Mic {
                        level: mic.as_ref().map_or(0.5, |out| out.volume),
                        muted: mic.as_ref().is_some_and(|out| out.muted),
                    },
                    osd::Shows::Output {
                        name: sound.map_or_else(|| "Speakers".into(), |out| out.description),
                    },
                    osd::Shows::Brightness {
                        level: self.brightness.unwrap_or(0.5),
                    },
                    osd::Shows::Layout {
                        name: layouts
                            .names
                            .get(layouts.current_idx)
                            .cloned()
                            .unwrap_or_else(|| "English".into()),
                    },
                ];
                let hidden = &self.config.osd.hidden;
                let shows = kinds
                    .into_iter()
                    .find(|shows| !hidden.iter().any(|hidden| hidden == shows.group()))
                    .ok_or("every kind is hidden")?;
                let group = shows.group();
                self.show_osd(ui, shows);
                Ok(json!(group))
            }
            Some("notifications") => {
                match words.get(1).map(String::as_str) {
                    Some("quiet") => match words.get(2).map(String::as_str) {
                        Some("on") => {
                            self.quiet_until = None;
                            self.quiet_gen = self.quiet_gen.wrapping_add(1);
                            self.notes.set_quiet(true);
                        }
                        Some("off") => self.set_quiet_minutes(ui, 0),
                        Some("toggle") | None => {
                            self.quiet_until = None;
                            self.quiet_gen = self.quiet_gen.wrapping_add(1);
                            self.notes.set_quiet(!self.notes.quiet);
                        }
                        Some(word) => {
                            let minutes = word
                                .parse::<u64>()
                                .map_err(|_| format!("on, off, toggle or minutes, not {word}"))?;
                            self.set_quiet_minutes(ui, minutes.min(720));
                        }
                    },
                    // What a click on a button or a typed reply does, by hand.
                    Some("invoke") => {
                        let id = words
                            .get(2)
                            .and_then(|id| id.parse().ok())
                            .ok_or("invoke <id> [action]")?;
                        let key = words.get(3).cloned().unwrap_or_else(|| "default".into());
                        self.tell(notify::Ask::Invoke(id, key, None));
                    }
                    Some("reply") => {
                        let id = words.get(2).and_then(|id| id.parse().ok()).ok_or("reply <id> <text>")?;
                        self.tell(notify::Ask::Reply(id, words[3..].join(" ")));
                    }
                    Some("clear") => {
                        for id in self.notes.clear(words.get(2).map(String::as_str)) {
                            self.tell(notify::Ask::Closed(id, notify::Reason::Dismissed));
                        }
                    }
                    Some(other) => {
                        return Err(format!(
                            "quiet [on|off|toggle], clear [app], invoke <id> [action] or reply <id> <text>, not {other}"
                        ));
                    }
                    None => {}
                }
                self.refresh_history(ui);
                self.changed(ui);
                Ok(json!({ "quiet": self.notes.quiet, "count": self.notes.list.len() }))
            }
            Some("stats") => {
                let stats = ui.stats();
                Ok(json!({
                    "wakeups": stats.wakeups,
                    "frames": stats.frames,
                    "last_frame_ms": stats.last_frame * 1000.0,
                    "partial": stats.partial,
                }))
            }
            Some("dump") => Ok(json!({
                "config_error": self.config_error,
                "hidden": self.hidden,
                "theme": {
                    "dark": self.theme.palette.dark,
                    "base16": self.theme.palette.base16.is_some(),
                    "seed": self.theme.palette.seed.0,
                    "stiffness": self.theme.motion.global.stiffness,
                    "speed": self.theme.motion.speed,
                    "mode": format!("{:?}", self.theme.motion.mode),
                },
                "time": self.time,
                "date": self.date,
                "layouts": self.niri.layouts.names,
                "using": self.using.iter().map(|used| format!("{used:?}")).collect::<Vec<_>>(),
                "media": self.media.as_ref().map(|p| json!({ "title": p.title, "playing": p.playing })),
                "redrawn": self.redrawn,
                "launcher": self.launcher.dump(),
                "mixer": control::sound::dump(self),
                "night": self.night_dump(ui),
                "control": control::dump(self),
                "idle": self.idle.dump(&self.config.idle),
                "session": self.session.dump(),
                "shot": self.shot_dump(),
                "clipboard": self.clipboard_dump(),
                "notifications": {
                    "serving": self.serving,
                    "quiet": self.notes.quiet,
                    "unread": self.notes.unread,
                    "toasts": self.toasts.list.iter().filter(|t| !t.leaving).map(|t| t.id).collect::<Vec<_>>(),
                    "waiting": self.toasts.waiting,
                    "toast_rects": self.toasts.rects().iter().map(|r| [r.x, r.y, r.w, r.h]).collect::<Vec<_>>(),
                    // The toasts' buttons, where they are in their column,
                    // for a test to press: one of the shell's own has them.
                    "toast_actions": self.toasts.list.iter()
                        .filter(|toast| !toast.leaving)
                        .flat_map(|toast| {
                            self.notes.list.iter()
                                .filter(|note| note.id == toast.id)
                                .flat_map(|note| note.actions.iter().map(|(key, _)| json!({
                                    "id": note.id,
                                    "key": key,
                                    "rect": self.toasts.action_rect(note.id, key)
                                        .map(|r| [r.x, r.y, r.w, r.h]),
                                })))
                        })
                        .collect::<Vec<_>>(),
                    "list": self.notes.list.iter().map(|n| json!({
                        "id": n.id, "app": n.app, "summary": n.summary, "body": n.body,
                        "urgency": n.urgency, "actions": n.actions, "reply": n.reply,
                        "icon": n.icon.as_ref().map(|p| [p.width, p.height]),
                        "image": n.image.as_ref().map(|p| [p.width, p.height]),
                    })).collect::<Vec<_>>(),
                },
                "osd": self.osd_on.map(|_| json!({
                    "shows": self.osd.shows.as_ref().map(|shows| format!("{shows:?}")),
                    "leaving": self.osd.gone(),
                })),
                "tips": self.surfaces.values().map(|s| s.tree.tooltips_shown()).sum::<usize>(),
                "popup": self.popup.as_ref().map(|open| json!({
                    "open": open.panel.open,
                    "visible": open.panel.visible(),
                    "shape": [open.panel.shape().x, open.panel.shape().y, open.panel.shape().w, open.panel.shape().h],
                    "to": [open.panel.content_rect().x, open.panel.content_rect().y, open.panel.content_rect().w, open.panel.content_rect().h],
                    "shows": match &open.shows {
                        popup::Shows::History { rows } => json!({
                            "history": rows,
                            "quiet": open.panel.tree.rect_of("quiet").map(|r| [r.x, r.y, r.w, r.h]),
                            "settings": open.panel.tree.rect_of("settings").map(|r| [r.x, r.y, r.w, r.h]),
                            "head": (["title", "quiet-label", "quiet", "clear", "settings"].map(|key| {
                                open.panel.tree.rect_of(key).map(|r| [r.x, r.y, r.w, r.h])
                            })),
                        }),
                        popup::Shows::Calendar { shown } => {
                            // The arrows' icons, and the Saturday and Sunday of the first week below them.
                            let tree = &open.panel.tree;
                            let rect = |r: Option<yokoso_ui::geometry::Rect>| r.map(|r| [r.x, r.y, r.w, r.h]);
                            let first = calendar::weeks(shown.0, shown.1)[0].1;
                            let day = |d: chrono::NaiveDate| {
                                use chrono::Datelike;
                                rect(tree.rect_of(("day", d.num_days_from_ce())))
                            };
                            json!({
                                "calendar": [shown.0, shown.1],
                                "arrows": [rect(tree.rect_of(("arrow", "chevron-left"))), rect(tree.rect_of(("arrow", "chevron-right")))],
                                "weekend": [day(first[5]), day(first[6])],
                            })
                        }
                        popup::Shows::Menu { entries, trail, .. } => json!({
                            "menu": entries.iter().map(|e| e.label.clone()).collect::<Vec<_>>(),
                            "depth": trail.len(),
                        }),
                        popup::Shows::Control { page, .. } => json!({ "control": page }),
                        popup::Shows::Media { .. } => json!({
                            "media": self.active_media().map(|p| json!({
                                "name": p.name,
                                "title": p.title,
                                "playing": p.playing,
                                "shuffle": p.shuffle,
                                "loop_status": p.loop_status.map(|s| s.as_str()),
                            })),
                            "players": self.media_players.len(),
                            "play_pause": open.panel.tree.rect_of("media-play-pause").map(|r| [r.x, r.y, r.w, r.h]),
                            "next": open.panel.tree.rect_of("media-next").map(|r| [r.x, r.y, r.w, r.h]),
                            "prev": open.panel.tree.rect_of("media-prev").map(|r| [r.x, r.y, r.w, r.h]),
                            "shuffle": open.panel.tree.rect_of("media-shuffle").map(|r| [r.x, r.y, r.w, r.h]),
                            "loop": open.panel.tree.rect_of("media-loop").map(|r| [r.x, r.y, r.w, r.h]),
                        }),
                    },
                    "rows": open.panel.tree.nodes().iter().filter(|n| n.role == yokoso_ui::el::tree::Role::Button).map(|n| [n.rect.x, n.rect.y, n.rect.w, n.rect.h]).collect::<Vec<_>>(),
                })),
                "tray": self.tray.iter().map(|item| json!({ "title": item.title, "status": item.status, "icon": item.icon.as_ref().map(|p| [p.width, p.height]) })).collect::<Vec<_>>(),
                "sound": match &self.sound {
                    pw::Sound::Out(out) => json!({
                        "name": out.name,
                        "volume": (f64::from(out.volume) * 100.0).round() / 100.0,
                        "muted": out.muted,
                    }),
                    other => json!(format!("{other:?}")),
                },
                "network": match &self.net {
                    nm::Net::Up(network) => json!({
                        "name": network.name,
                        "link": format!("{:?}", network.link),
                        "vpns": network::vpns(network, &self.config.bar.network.vpn),
                        "airplane": matches!(network::flying(&self.net, self.airplane), nm::Net::Up(shown) if shown.airplane),
                    }),
                    nm::Net::Unknown => json!(null),
                },
                "battery": match self.power {
                    upower::Power::Battery(battery) => json!({ "percentage": battery.percentage, "charge": format!("{:?}", battery.charge), "about": battery::about(&battery) }),
                    other => json!(format!("{other:?}")),
                },
                "layout": self.niri.layouts.names.get(self.niri.layouts.current_idx),
                "bars": self.surfaces.iter().map(|(place, surface)| json!({
                    "place": format!("{place:?}"),
                    "nodes": surface.tree.nodes().iter().map(|node| json!({
                        "id": format!("{:016x}", node.id),
                        "role": format!("{:?}", node.role),
                        "rect": [node.rect.x, node.rect.y, node.rect.w, node.rect.h],
                    })).collect::<Vec<_>>(),
                    "leaving": surface.tree.leaving_count(),
                    // Where each part shows now, gliding: across, and how wide.
                    "shown": (PART_KEYS
                        .iter()
                        .filter_map(|key| Some((key.to_string(), surface.tree.shown_of(*key).map(|r| json!([r.x, r.w]))?)))
                        .collect::<serde_json::Map<_, _>>()),
                    "launcher": surface.tree.rect_of("launcher").map(|r| [r.x, r.y, r.w, r.h]),
                    "control": surface.tree.rect_of("control").map(|r| [r.x, r.y, r.w, r.h]),
                    "clock": surface.tree.rect_of("clock").map(|r| [r.x, r.y, r.w, r.h]),
                    "layout": surface.tree.rect_of("layout").map(|r| [r.x, r.y, r.w, r.h]),
                    "battery": surface.tree.rect_of("battery").map(|r| [r.x, r.y, r.w, r.h]),
                    "network": surface.tree.rect_of("network").map(|r| [r.x, r.y, r.w, r.h]),
                    "notifications": surface.tree.rect_of("notifications").map(|r| [r.x, r.y, r.w, r.h]),
                    "sound": surface.tree.rect_of("sound").map(|r| [r.x, r.y, r.w, r.h]),
                    "media": surface.tree.rect_of("media").map(|r| [r.x, r.y, r.w, r.h]),
                    "privacy": surface.tree.rect_of("privacy").map(|r| [r.x, r.y, r.w, r.h]),
                    "power": surface.tree.rect_of("power").map(|r| [r.x, r.y, r.w, r.h]),
                    "tray": self.tray.iter().map(|item| surface.tree.rect_of(("tray", item.address.as_str())).map(|r| [r.x, r.y, r.w, r.h])).collect::<Vec<_>>(),
                    "workspaces": self.screen(*place).map(|(output, _)| self.niri.workspaces_on(&output)
                        .iter()
                        .map(|ws| json!({
                            "id": ws.id,
                            "idx": ws.idx,
                            "active": ws.is_active,
                            "columns": self.niri.columns(ws.id).len(),
                            "rect": surface.tree.rect_of(workspaces::key(ws.id)).map(|r| [r.x, r.y, r.w, r.h]),
                        }))
                        .collect::<Vec<_>>()),
                    "frame": surface.frame.map(|springs| springs.map(|spring| spring.value)),
                })).collect::<Vec<_>>(),
                "outputs": ui.outputs().iter().map(|o| json!({
                    "name": o.name, "description": o.description, "size": o.size,
                })).collect::<Vec<_>>(),
                "surfaces": ui.surface_info().iter().map(|s| json!({
                    "key": s.key, "size": s.size, "scale": s.scale, "frames": s.frames,
                })).collect::<Vec<_>>(),
            }))
            .map(|mut dump: Value| {
                // Put in after: one more key above is more than the macro
                // can take in.
                dump["polkit"] = self.auth.dump();
                dump
            }),
            Some(other) => Err(format!("no such command: {other}")),
            None => Err("no command".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(id: u32, name: &str, description: &str) -> Output {
        Output {
            id: OutputId::for_tests(id),
            name: name.into(),
            description: description.into(),
            size: (1920, 1080),
        }
    }

    #[test]
    fn it_goes_on_the_built_in_screen_or_the_ones_named() {
        let outputs = [
            output(1, "HDMI-A-1", "Dell Inc. DELL U2720Q"),
            output(2, "eDP-1", "BOE 0x0ABC"),
        ];
        let names = |chosen: Vec<&Output>| chosen.iter().map(|o| o.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(chosen(&outputs, &[])), ["eDP-1"]);
        assert_eq!(
            names(chosen(&outputs[..1], &[])),
            ["HDMI-A-1"],
            "no built-in: the first"
        );
        assert_eq!(names(chosen(&outputs, &["DELL U2720Q".into()])), ["HDMI-A-1"]);
        assert_eq!(
            names(chosen(&outputs, &["eDP-1".into(), "Dell".into()])),
            ["HDMI-A-1", "eDP-1"]
        );
    }
}
