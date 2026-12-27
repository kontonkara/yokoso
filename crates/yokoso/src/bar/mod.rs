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
mod ipc;
pub mod keyboard;
mod launcher;
mod locks;
mod media;
mod mixer;
mod network;
mod night;
mod osd;
mod popup;
mod popups;
mod privacy;
mod scripts;
mod session;
mod sound;
mod system;
mod title;
mod toasts;
mod tray;
mod units;
mod weather;
mod workspaces;

use std::{cell::RefCell, collections::HashMap, time::Duration};

use serde_json::{Value, json};
use yokoso_ui::{
    Rect,
    app::{
        Anchor, Blur, Frame, FrameTime, KeyboardInteractivity, Layer, LayerSpec, Output, OutputId, Shell, Spec, Ui,
        View, WindowSpec,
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
    /// Fresh currency exchange rates fetched in the background.
    CurrencyRates(Option<crate::currency::Rates>),
    /// The lines a mode of the launcher made of scripts listed.
    Listed(crate::modes::Listed),
    FilesFound(crate::files::Found),
    Power(upower::Power),
    Net(nm::Net),
    Tailscale(crate::tailscale::Status),
    Weather(Option<crate::weather::Report>),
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
    Units(Vec<crate::units::FailedUnit>),
    /// Journal lines fetched for a failed unit.
    UnitLogs(String, String),
    /// Result of restarting or clearing a failed unit.
    UnitError(String, Option<String>),
    /// Output from a user-defined bar script module.
    ScriptOutput(String, Option<scripts::Output>),
    /// A decoded wallpaper preview thumbnail for `/wall` mode.
    WallThumb(std::path::PathBuf, Option<yokoso_ui::picture::Picture>),
    /// Color picked interactively via niri `PickColor`.
    PickedColor([u8; 3]),
    /// Reconcile layer surfaces after a layout-driven resize (e.g. toast stack).
    RefreshSurfaces,
    /// Apply a layout-driven popup resize in lockstep with the layer surface.
    ResizePopup(OutputId, Rect),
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
    /// Stop all active PipeWire screencast sessions via niri IPC.
    StopCasts,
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
    CalendarSelect(chrono::NaiveDate),
    /// Calendar Pomodoro / countdown timer controls.
    TimerPreset(u64, &'static str),
    TimerToggle,
    TimerReset,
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
    /// Failed systemd units popup and actions.
    UnitsPopup,
    UnitRestart(usize),
    UnitClear(usize),
    UnitClearAll,
    UnitLogs(usize),
    /// System monitor popup.
    SystemPopup,
    /// Weather popup and manual refresh.
    WeatherPopup,
    WeatherRefresh,
    /// Copy the list of failed systemd units to the clipboard.
    CopyUnits,
    /// User-defined bar script module click / right-click.
    ScriptClick(String),
    ScriptScroll(String, f32),
    ScriptRightClick(String),
    HistoryFold(String),
    HistoryQuiet(String),
    HistoryUnquiet(String),
    HistoryRemove(u32),
    HistoryOpen(u32),
    ToastOpen(u32),
    ToastAction(u32, String),
    OpenUrl(String),
    ToastClose(u32),
    ToastQuiet(u32, String),
    ToastDraft(u32, String),
    ToastReply(u32),
    /// The control center, and its pages.
    Control(control::Msg),
    /// The recording stopped, by its part.
    RecordStop,
}

/// Which overlay a fullscreen click-catcher serves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Catcher {
    Panel,
    Modal,
}

/// Where a bar is: on a screen, or in a window of its own, to try it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    Screen(OutputId),
    Window,
    /// What opens from the bar on a screen: tight card surface around the popup.
    Popup(OutputId),
    /// Fullscreen click-catcher behind an open popup or launcher (no blur).
    Catcher(OutputId, Catcher),
    /// A strip just past the bar on a screen, the pointer going through it:
    /// where the bar's tooltips show, as the bar has no room for them.
    Tip(OutputId),
    /// The toasts' column at the top right of a screen.
    Toasts(OutputId),
    /// The OSD at the bottom of the main screen.
    Osd(OutputId),
    /// The launcher, in the middle of a screen: tight card surface around it.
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

impl Place {
    fn output(self) -> Option<OutputId> {
        match self {
            Place::Window => None,
            Place::Screen(id)
            | Place::Popup(id)
            | Place::Catcher(id, _)
            | Place::Tip(id)
            | Place::Toasts(id)
            | Place::Osd(id)
            | Place::Launcher(id)
            | Place::Auth(id)
            | Place::Wallpaper(id)
            | Place::Dim(id)
            | Place::Session(id)
            | Place::Backdrop(id) => Some(id),
        }
    }
}

/// Each bar's elements, and the description they were last built from.
struct Surface {
    tree: Tree<Msg>,
    built: u64,
    /// The active workspace's frame as it shows: x, y, width, height.
    frame: Option<[Spring; 4]>,
    /// Auto-hide reveal progress: 0 hidden off-edge, 1 fully visible.
    reveal: Spring,
}

impl Default for Surface {
    fn default() -> Self {
        Self {
            tree: Tree::default(),
            built: 0,
            frame: None,
            reveal: Spring::new(1.0),
        }
    }
}

pub struct Bar {
    window: bool,
    config: Config,
    /// Why the config on disk is not the one in force, if it isn't.
    config_error: Option<String>,
    theme: Theme,
    /// Put away by `msg bar hide`.
    hidden: bool,
    /// Game mode toggled manually via Control Center or IPC.
    game_manual: bool,
    /// Game mode engaged automatically by a focused fullscreen window.
    game_auto: bool,
    /// Whether game mode itself enabled Keep Awake (so exiting restores it).
    game_held_awake: bool,
    /// Outputs whose auto-hidden bar currently has the pointer over it.
    auto_hide_hover: std::collections::HashSet<OutputId>,
    /// Outputs whose auto-hidden bar is currently revealed.
    auto_hide_shown: std::collections::HashSet<OutputId>,
    /// Pending hide timers per output when the pointer leaves an auto-hidden bar.
    auto_hide_timers: HashMap<OutputId, yokoso_ui::calloop::RegistrationToken>,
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
    tailscale: crate::tailscale::Status,
    tailscale_timer: Option<yokoso_ui::calloop::RegistrationToken>,
    weather: Option<crate::weather::Report>,
    weather_timer: Option<yokoso_ui::calloop::RegistrationToken>,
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
    toasts_height: u32,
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
    /// 1-second tick refreshing the elapsed recording timer on the bar (active only while recording).
    record_tick: Option<yokoso_ui::calloop::RegistrationToken>,
    /// The clipboard's history.
    clips: clipboard::Clips,
    backdrop: crate::wallpaper::Wallpaper,
    wallpaper_timer: Option<yokoso_ui::calloop::RegistrationToken>,
    /// Latest parsed outputs of user-defined `[[bar.scripts]]` modules.
    script_outputs: HashMap<String, scripts::Output>,
    /// Polling timers for `[[bar.scripts]]`.
    script_timers: Vec<yokoso_ui::calloop::RegistrationToken>,
    /// Long-running script commands, stopped when the set of scripts changes.
    script_jobs: Vec<ScriptJob>,
    /// Redraws the glass once a niri window open or close animation is over.
    /// During that animation niri drops non-xray blur, and an idle bar would
    /// keep the last frame, which has none.
    blur_nudge: Option<yokoso_ui::calloop::RegistrationToken>,
    /// Calendar Pomodoro / countdown timer state and 1-second tick timer.
    cal_timer: calendar::TimerState,
    cal_timer_token: Option<yokoso_ui::calloop::RegistrationToken>,
    /// Loaded local `.ics` events for the currently visible calendar grid.
    cal_events: std::collections::BTreeMap<chrono::NaiveDate, Vec<crate::ics::DayEvent>>,
    /// `date time summary` keys already toasted, so a minute is said once.
    cal_reminded: std::collections::HashSet<String>,
    cal_remind_token: Option<yokoso_ui::calloop::RegistrationToken>,
    /// The OSD, the screen it shows on, until when (monotonic seconds); the
    /// brightness as last heard.
    osd: osd::Osd,
    osd_on: Option<OutputId>,
    /// Synthetic ID counter for local IPC notifications (`yokoso notify`).
    local_notify_id: u32,
    menu_here: Option<Rect>,
    /// Target settings page or key for each entry in the open bar context menu.
    bar_menu_targets: Vec<&'static str>,
    osd_until: f64,
    brightness: Option<f32>,
    /// The apps folded away in the history.
    folded: std::collections::HashSet<String>,
    /// Apps whose non-critical toasts are muted for this session.
    quiet_apps: std::collections::HashMap<String, history::AppQuiet>,
    quiet_apps_timer: Option<yokoso_ui::calloop::RegistrationToken>,
    ws_icons: HashMap<String, Option<yokoso_ui::picture::Picture>>,
    ws_lookup: Option<crate::icon_theme::Lookup>,
    units: Vec<crate::units::FailedUnit>,
    unit_logs: HashMap<String, String>,
    unit_logs_open: std::collections::HashSet<String>,
    unit_errors: HashMap<String, String>,
    /// System monitor metrics & 2s poll timer (active only when `system` is on the bar).
    system: system::Stats,
    system_cpu: Option<system::CpuSample>,
    system_timer: Option<yokoso_ui::calloop::RegistrationToken>,
    /// Caps/Num lock LED state & 500ms poll timer (active only when `locks` is on the bar).
    locks: locks::Locks,
    locks_timer: Option<yokoso_ui::calloop::RegistrationToken>,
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
    /// Monitor description for each output, for `[[bar.layout]]` matching.
    screen_desc: RefCell<HashMap<OutputId, String>>,
    /// Channel back to the main loop for layout-triggered surface updates.
    ui_sender: Option<yokoso_ui::calloop::channel::Sender<Message>>,
    /// Previous local dirty rect per animated overlay surface for partial damage.
    last_damage: HashMap<Place, Rect>,
}

/// The window's size, to try the bar beside the session.
const WINDOW_WIDTH: u32 = 1280;

/// How tall the horizontal tooltip strip is, and how wide the vertical one is.
const TIP_TALL: f32 = 32.0;
const TIP_WIDE: f32 = 320.0;
/// How long a toast stays pinned, the pointer off it: across the
/// gap between two it is back.
const RELEASE: f64 = 0.4;

/// A script command left running, so it can be stopped when the config changes.
struct ScriptJob {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pid: std::sync::Arc<std::sync::atomic::AtomicU32>,
}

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
            game_manual: false,
            game_auto: false,
            game_held_awake: false,
            auto_hide_hover: std::collections::HashSet::new(),
            auto_hide_shown: std::collections::HashSet::new(),
            auto_hide_timers: HashMap::new(),
            surfaces: HashMap::new(),
            generation: 0,
            time,
            date,
            niri: niri::State::default(),
            power: upower::Power::default(),
            battery_warned: 0,
            net: nm::Net::default(),
            tailscale: crate::tailscale::Status::default(),
            tailscale_timer: None,
            weather: None,
            weather_timer: None,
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
            toasts_height: 0,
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
            record_tick: None,
            clips: clipboard::Clips::default(),
            backdrop: crate::wallpaper::Wallpaper::blurred(),
            wallpaper_timer: None,
            folded: std::collections::HashSet::new(),
            quiet_apps: std::collections::HashMap::new(),
            quiet_apps_timer: None,
            ws_icons: HashMap::new(),
            ws_lookup: None,
            units: Vec::new(),
            unit_logs: HashMap::new(),
            unit_logs_open: std::collections::HashSet::new(),
            unit_errors: HashMap::new(),
            system: system::Stats::default(),
            system_cpu: None,
            system_timer: None,
            locks: locks::Locks::default(),
            locks_timer: None,
            script_outputs: HashMap::new(),
            script_timers: Vec::new(),
            script_jobs: Vec::new(),
            blur_nudge: None,
            cal_timer: calendar::TimerState::default(),
            cal_timer_token: None,
            cal_events: std::collections::BTreeMap::new(),
            cal_reminded: std::collections::HashSet::new(),
            cal_remind_token: None,
            osd: osd::Osd::default(),
            osd_on: None,
            menu_here: None,
            bar_menu_targets: Vec::new(),
            local_notify_id: 0x4000_0000,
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
            screen_desc: RefCell::default(),
            ui_sender: None,
            last_damage: HashMap::new(),
        }
    }

    /// Starts its services, and its clock: from now on it wakes only when
    /// what it says changes.
    pub fn start(ui: &mut Ui<Self>, bar: &mut Self) {
        bar.ui_sender = Some(ui.sender());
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
        let loader =
            crate::wallpaper::start_loader(move |loaded| sender.send(Message::Wallpaper(Box::new(loaded))).is_ok());
        bar.wallpaper.attach(loader.clone());
        bar.backdrop.attach(loader);
        bar.idle_start(ui);
        bar.shot_start(ui);
        bar.arm_clock(ui);
        bar.arm_calendar_reminders(ui);
        bar.arm_wallpaper_slideshow(ui);
        bar.arm_scripts(ui);
        bar.arm_system(ui);
        bar.arm_locks(ui);
        bar.arm_tailscale(ui);
        bar.arm_weather(ui);
        bar.night_start(ui);
    }

    fn fetch_weather(&self, ui: &mut Ui<Self>, lat: f64, lon: f64) {
        let sender = ui.sender();
        let _ = std::thread::Builder::new().name("weather".into()).spawn(move || {
            let _ = sender.send(Message::Weather(crate::weather::fetch(lat, lon)));
        });
    }

    fn arm_weather(&mut self, ui: &mut Ui<Self>) {
        if let Some(token) = self.weather_timer.take() {
            ui.handle().remove(token);
        }
        if !self.has_module(Module::Weather) {
            return;
        }
        let Some((lat, lon)) = self.config.weather_coords() else {
            self.weather = None;
            return;
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let interval_mins = self.config.bar.weather.interval.max(10);
        let current_fresh = self
            .weather
            .as_ref()
            .is_some_and(|r| r.is_fresh(lat, lon, interval_mins, now));
        if !current_fresh {
            if let Some(cached) = crate::weather::Report::load() {
                let same_place = (cached.lat - lat).abs() < 0.05 && (cached.lon - lon).abs() < 0.05;
                if cached.is_fresh(lat, lon, interval_mins, now) {
                    self.weather = Some(cached);
                } else {
                    if same_place {
                        self.weather = Some(cached);
                    }
                    self.fetch_weather(ui, lat, lon);
                }
            } else {
                self.fetch_weather(ui, lat, lon);
            }
        }
        let every = Duration::from_secs(u64::from(interval_mins) * 60);
        if let Ok(token) = ui
            .handle()
            .insert_source(Timer::from_duration(every), move |_, _, app| {
                if !app.shell.has_module(Module::Weather) {
                    app.shell.weather_timer = None;
                    return TimeoutAction::Drop;
                }
                if let Some((lat, lon)) = app.shell.config.weather_coords() {
                    app.shell.fetch_weather(&mut app.ui, lat, lon);
                }
                let mins = app.shell.config.bar.weather.interval.max(10);
                TimeoutAction::ToDuration(Duration::from_secs(u64::from(mins) * 60))
            })
        {
            self.weather_timer = Some(token);
        }
    }

    fn arm_tailscale(&mut self, ui: &mut Ui<Self>) {
        if let Some(token) = self.tailscale_timer.take() {
            ui.handle().remove(token);
        }
        if !self.config.bar.network.tailscale {
            self.tailscale = crate::tailscale::Status::default();
            return;
        }
        let sender = ui.sender();
        let _ = std::thread::Builder::new().name("tailscale".into()).spawn(move || {
            let _ = sender.send(Message::Tailscale(crate::tailscale::query()));
        });
        let timer = Timer::from_duration(Duration::from_secs(30));
        if let Ok(token) = ui.handle().insert_source(timer, |_, _, app| {
            let sender = app.ui.sender();
            let _ = std::thread::Builder::new().name("tailscale".into()).spawn(move || {
                let _ = sender.send(Message::Tailscale(crate::tailscale::query()));
            });
            TimeoutAction::ToDuration(Duration::from_secs(30))
        }) {
            self.tailscale_timer = Some(token);
        }
    }

    fn has_module(&self, module: Module) -> bool {
        let bar = &self.config.bar;
        let side = |modules: &[Module]| modules.contains(&module);
        side(&bar.left)
            || side(&bar.center)
            || side(&bar.right)
            || bar
                .layout
                .iter()
                .any(|layout| side(&layout.left) || side(&layout.center) || side(&layout.right))
    }

    fn arm_system(&mut self, ui: &mut Ui<Self>) {
        if let Some(token) = self.system_timer.take() {
            ui.handle().remove(token);
        }
        if !self.has_module(Module::System) {
            self.system_cpu = None;
            return;
        }
        self.system = system::sample(&mut self.system_cpu);
        let interval = Duration::from_secs(2);
        if let Ok(token) = ui
            .handle()
            .insert_source(Timer::from_duration(interval), move |_, _, app| {
                let next = system::sample(&mut app.shell.system_cpu);
                let bar_changed = next.display_key() != app.shell.system.display_key();
                let popup_open = app
                    .shell
                    .popup
                    .as_ref()
                    .is_some_and(|open| open.panel.open && matches!(open.shows, popup::Shows::System));
                let any_changed = next != app.shell.system;
                app.shell.system = next;
                if popup_open
                    && any_changed
                    && let Some(open) = &mut app.shell.popup
                {
                    open.stale = true;
                    app.ui.dirty(Place::Popup(open.output));
                }
                if bar_changed {
                    app.shell.cause = "system";
                    app.shell.changed(&mut app.ui);
                }
                TimeoutAction::ToDuration(interval)
            })
        {
            self.system_timer = Some(token);
        }
    }

    fn arm_locks(&mut self, ui: &mut Ui<Self>) {
        if let Some(token) = self.locks_timer.take() {
            ui.handle().remove(token);
        }
        if !self.has_module(Module::Locks) {
            return;
        }
        self.locks = locks::read();
        let interval = Duration::from_millis(500);
        if let Ok(token) = ui
            .handle()
            .insert_source(Timer::from_duration(interval), move |_, _, app| {
                let next = locks::read();
                if next != app.shell.locks {
                    app.shell.locks = next;
                    app.shell.cause = "locks";
                    app.shell.changed(&mut app.ui);
                }
                TimeoutAction::ToDuration(interval)
            })
        {
            self.locks_timer = Some(token);
        }
    }

    /// Asks for one more frame after a window has finished opening or closing,
    /// so niri paints the glass blur again.
    fn nudge_blur(&mut self, ui: &mut Ui<Self>) {
        let look = &self.config.look;
        if !look.real_blur && !look.blur && !look.bar_blur && !look.toast_blur {
            return;
        }
        if let Some(token) = self.blur_nudge.take() {
            ui.handle().remove(token);
        }
        if let Ok(token) = ui
            .handle()
            .insert_source(Timer::from_duration(Duration::from_millis(400)), |_, _, app| {
                app.shell.blur_nudge = None;
                app.ui.dirty_all();
                TimeoutAction::Drop
            })
        {
            self.blur_nudge = Some(token);
        }
    }

    fn stop_scripts(&mut self) {
        for job in self.script_jobs.drain(..) {
            job.stop.store(true, std::sync::atomic::Ordering::Relaxed);
            let pid = job.pid.load(std::sync::atomic::Ordering::Relaxed);
            if pid > 0 {
                let _ = std::process::Command::new("kill")
                    .arg(pid.to_string())
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status();
            }
        }
    }

    fn arm_scripts(&mut self, ui: &mut Ui<Self>) {
        for token in self.script_timers.drain(..) {
            ui.handle().remove(token);
        }
        self.stop_scripts();
        let active: std::collections::HashSet<&str> = self
            .config
            .bar
            .scripts
            .iter()
            .filter(|s| !s.name.is_empty() && !s.command.is_empty())
            .map(|s| s.name.as_str())
            .collect();
        self.script_outputs.retain(|name, _| active.contains(name.as_str()));

        for script in self.config.bar.scripts.clone() {
            let hook = crate::ext::Hook::from_script(&script);
            if hook.id.is_empty() || hook.read.is_empty() {
                continue;
            }
            let default_icon = crate::modes::icon(&script.icon);
            let spawn_poll = |sender: yokoso_ui::calloop::channel::Sender<Message>,
                              name: String,
                              command: String,
                              default_icon: Option<&'static str>| {
                std::thread::spawn(move || {
                    let parsed = scripts::run_once(&command).and_then(|out| scripts::parse(&out, default_icon));
                    let _ = sender.send(Message::ScriptOutput(name, parsed));
                });
            };
            if hook.stream {
                let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                let pid = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
                let command = hook.read.clone();
                let name = hook.id.clone();
                let sender = ui.sender();
                let stop_for_thread = std::sync::Arc::clone(&stop);
                let pid_for_thread = std::sync::Arc::clone(&pid);
                std::thread::spawn(move || {
                    scripts::follow(&command, &stop_for_thread, &pid_for_thread, |line| {
                        let parsed = scripts::parse(&line, default_icon);
                        let _ = sender.send(Message::ScriptOutput(name.clone(), parsed));
                    });
                });
                self.script_jobs.push(ScriptJob { stop, pid });
            } else {
                spawn_poll(ui.sender(), hook.id.clone(), hook.read.clone(), default_icon);
            }
            if !hook.stream && hook.every > 0 {
                let every = Duration::from_secs(hook.every);
                let name = hook.id.clone();
                let command = hook.read.clone();
                if let Ok(token) = ui
                    .handle()
                    .insert_source(Timer::from_duration(every), move |_, _, app| {
                        spawn_poll(app.ui.sender(), name.clone(), command.clone(), default_icon);
                        TimeoutAction::ToDuration(every)
                    })
                {
                    self.script_timers.push(token);
                }
            }
        }
    }

    fn run_script_scroll(&self, ui: &mut Ui<Self>, name: &str, steps: f32) {
        let Some(script) = self.config.bar.scripts.iter().find(|s| s.name == name).cloned() else {
            return;
        };
        if script.on_scroll.trim().is_empty() {
            return;
        }
        let direction = if steps >= 0.0 { "1" } else { "-1" };
        let sender = ui.sender();
        let default_icon = crate::modes::icon(&script.icon);
        let signal = script.signal;
        std::thread::spawn(move || {
            let _ = std::process::Command::new("sh")
                .args(["-c", &script.on_scroll])
                .env("YOKOSO_SCROLL", direction)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
            if !signal {
                let parsed = scripts::run_once(&script.command).and_then(|out| scripts::parse(&out, default_icon));
                let _ = sender.send(Message::ScriptOutput(script.name, parsed));
            }
        });
    }

    fn run_script_action(&self, ui: &mut Ui<Self>, name: &str, right: bool) {
        let Some(script) = self.config.bar.scripts.iter().find(|s| s.name == name).cloned() else {
            return;
        };
        let action = if right {
            script.on_right_click.clone()
        } else {
            script.on_click.clone()
        };
        if action.trim().is_empty() {
            return;
        }
        let sender = ui.sender();
        let default_icon = crate::modes::icon(&script.icon);
        std::thread::spawn(move || {
            let _ = std::process::Command::new("sh")
                .args(["-c", &action])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
            let parsed = scripts::run_once(&script.command).and_then(|out| scripts::parse(&out, default_icon));
            let _ = sender.send(Message::ScriptOutput(script.name, parsed));
        });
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

    fn sync_cal_timer(&mut self, ui: &mut Ui<Self>) {
        if !self.cal_timer.running() {
            if let Some(token) = self.cal_timer_token.take() {
                ui.handle().remove(token);
            }
            return;
        }
        if self.cal_timer_token.is_some() {
            return;
        }
        if let Ok(token) = ui
            .handle()
            .insert_source(Timer::from_duration(Duration::from_secs(1)), |_, _, app| {
                let done = app.shell.cal_timer.tick_done(std::time::Instant::now());
                if let Some(label) = done {
                    crate::sfx::play(&app.shell.config.sounds, crate::sfx::Cue::Timer);
                    let mut note =
                        app.shell
                            .shot
                            .note(&format!("{label} finished"), "Timer complete.".into(), None, None);
                    note.app = "Timer".into();
                    let most = app.shell.config.notifications.history;
                    app.shell.notes.add(note.clone(), most);
                    app.shell.toast(&mut app.ui, note);
                    app.shell.refresh_history(&mut app.ui);
                }
                if let Some(open) = &mut app.shell.popup
                    && open.panel.open
                    && matches!(open.shows, popup::Shows::Calendar { .. })
                {
                    open.stale = true;
                    app.ui.dirty(Place::Popup(open.output));
                }
                app.shell.changed(&mut app.ui);
                if !app.shell.cal_timer.running() {
                    app.shell.cal_timer_token = None;
                    return TimeoutAction::Drop;
                }
                TimeoutAction::ToDuration(Duration::from_secs(1))
            })
        {
            self.cal_timer_token = Some(token);
        }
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
                            bar.auto_hide,
                            bar.screens.clone(),
                            config.notifications.position,
                            config.osd.position,
                            config.wallpaper.backdrop,
                        )
                    };
                    let auto_hide_changed = config.bar.auto_hide != self.config.bar.auto_hide
                        || config.bar.auto_hide_mode != self.config.bar.auto_hide_mode;
                    if placed(&config) != placed(&self.config) {
                        ui.refresh_surfaces();
                    }
                    let palette_changed = theme.palette != self.theme.palette || theme.colors != self.theme.colors;
                    let hook_changed = config.look.on_palette_change != self.config.look.on_palette_change;
                    let niri_rules_changed = config.look.real_blur != self.config.look.real_blur
                        || config.bar_blur_radius() != self.config.bar_blur_radius()
                        || config.look.sync_niri_colors != self.config.look.sync_niri_colors
                        || (config.look.sync_niri_colors && palette_changed);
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
                    let scripts_changed = config.bar.scripts != self.config.bar.scripts;
                    let tailscale_changed = config.bar.network.tailscale != self.config.bar.network.tailscale;
                    let weather_changed = config.bar.weather != self.config.bar.weather
                        || (config.night.latitude, config.night.longitude)
                            != (self.config.night.latitude, self.config.night.longitude);
                    let modules_changed = config.bar.left != self.config.bar.left
                        || config.bar.center != self.config.bar.center
                        || config.bar.right != self.config.bar.right
                        || config.bar.layout != self.config.bar.layout;
                    self.config = config;
                    if !self.config.wallpaper.backdrop {
                        self.backdrop.clear();
                    }
                    let palette_exported = if palette_changed {
                        crate::palette::export(&self.theme)
                    } else {
                        false
                    };
                    if (palette_exported || hook_changed) && !self.config.look.on_palette_change.is_empty() {
                        crate::palette::run_hook(&self.config.look.on_palette_change, &self.theme);
                    }
                    if niri_rules_changed {
                        let borders = self
                            .config
                            .look
                            .sync_niri_colors
                            .then(|| crate::palette::border_colors(&self.theme));
                        let _ = crate::niri::write_rules(
                            crate::settings::APP_ID,
                            self.config.look.real_blur,
                            self.config.bar_blur_radius(),
                            borders.as_ref(),
                        );
                    }
                    if auto_hide_changed {
                        self.auto_hide_hover.clear();
                        self.auto_hide_shown.clear();
                        for (_, token) in self.auto_hide_timers.drain() {
                            ui.handle().remove(token);
                        }
                        self.sync_auto_hide(ui);
                    }
                    self.night_config(ui);
                    self.idle_count(ui);
                    self.clipboard_apply(ui);
                    self.refresh_ws_icons();
                    if clocked {
                        self.arm_clock(ui);
                        self.arm_calendar_reminders(ui);
                    }
                    if slideshow {
                        self.arm_wallpaper_slideshow(ui);
                    }
                    if scripts_changed {
                        self.arm_scripts(ui);
                    }
                    if tailscale_changed {
                        self.arm_tailscale(ui);
                    }
                    if modules_changed {
                        self.arm_system(ui);
                        self.arm_locks(ui);
                    }
                    if modules_changed || weather_changed {
                        self.arm_weather(ui);
                    }
                    let (time, date) = clock::says(&clock::now(), &self.config.bar.clock);
                    (self.time, self.date) = (time, date);
                    self.sync_game(ui);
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
            Place::Screen(_) if self.config.bar.auto_hide => match self.config.bar.position {
                Edge::Top => Rect::new(0.0, self.config.bar.margin, view.width, self.config.bar.height),
                Edge::Bottom => Rect::new(0.0, 0.0, view.width, self.config.bar.height),
                Edge::Left => Rect::new(self.config.bar.margin, 0.0, self.config.bar.height, view.height),
                Edge::Right => Rect::new(0.0, 0.0, self.config.bar.height, view.height),
            },
            Place::Screen(_)
            | Place::Popup(_)
            | Place::Catcher(..)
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
                if self.config.bar.position.is_vertical() {
                    Rect::new(margin, margin, self.config.bar.height, view.height - 2.0 * margin)
                } else {
                    Rect::new(margin, margin, view.width - 2.0 * margin, self.config.bar.height)
                }
            }
        }
    }

    /// Whether `bar.auto_hide` wants the bar on `output` hidden right now,
    /// before considering pointer hover or an open popup.
    fn bar_should_hide(&self, output: OutputId) -> bool {
        if !self.config.bar.auto_hide || self.window {
            return false;
        }
        match self.config.bar.auto_hide_mode {
            crate::config::AutoHideMode::Always => true,
            crate::config::AutoHideMode::Fullscreen => {
                let Some((name, w, h)) = self.screens.borrow().get(&output).cloned() else {
                    return false;
                };
                self.niri.output_has_fullscreen(&name, (w, h))
            }
            crate::config::AutoHideMode::Occupied => {
                let Some((name, _, _)) = self.screens.borrow().get(&output).cloned() else {
                    return false;
                };
                self.niri.output_is_occupied(&name)
            }
        }
    }

    fn bar_revealed(&self, output: OutputId) -> bool {
        !self.bar_should_hide(output)
            || self
                .popup
                .as_ref()
                .is_some_and(|open| open.panel.open && open.output == output)
            || self.auto_hide_shown.contains(&output)
    }

    /// Updates reveal spring targets across bar surfaces whenever `auto_hide_mode`
    /// or niri window/workspace state changes.
    fn sync_auto_hide(&mut self, ui: &mut Ui<Self>) {
        let outputs: Vec<OutputId> = self
            .surfaces
            .keys()
            .filter_map(|place| match place {
                Place::Screen(id) => Some(*id),
                _ => None,
            })
            .collect();
        for output in outputs {
            let target = if self.bar_revealed(output) { 1.0 } else { 0.0 };
            if let Some(surface) = self.surfaces.get_mut(&Place::Screen(output))
                && (surface.reveal.target - target).abs() > 1e-4
            {
                surface.reveal.to(target);
                ui.dirty(Place::Screen(output));
            }
        }
    }

    fn reveal_bar(&mut self, ui: &mut Ui<Self>, output: OutputId, show: bool) {
        if let Some(token) = self.auto_hide_timers.remove(&output) {
            ui.handle().remove(token);
        }
        if show {
            self.auto_hide_shown.insert(output);
        } else {
            self.auto_hide_shown.remove(&output);
        }
        let target = if self.bar_revealed(output) { 1.0 } else { 0.0 };
        if let Some(surface) = self.surfaces.get_mut(&Place::Screen(output)) {
            surface.reveal.to(target);
        }
        ui.dirty(Place::Screen(output));
    }

    fn schedule_auto_hide(&mut self, ui: &mut Ui<Self>, output: OutputId) {
        if !self.config.bar.auto_hide {
            return;
        }
        if let Some(token) = self.auto_hide_timers.remove(&output) {
            ui.handle().remove(token);
        }
        if let Ok(token) =
            ui.handle()
                .insert_source(Timer::from_duration(Duration::from_millis(400)), move |_, _, app| {
                    app.shell.auto_hide_timers.remove(&output);
                    let popup_open = app
                        .shell
                        .popup
                        .as_ref()
                        .is_some_and(|open| open.panel.open && open.output == output);
                    if !app.shell.auto_hide_hover.contains(&output) && !popup_open {
                        app.shell.reveal_bar(&mut app.ui, output, false);
                    }
                    TimeoutAction::Drop
                })
        {
            self.auto_hide_timers.insert(output, token);
        }
    }

    /// The screen a bar at `place` is about, by connector, and its logical
    /// width: a window's, the one with the focused workspace.
    fn screen(&self, place: Place) -> Option<(String, f32)> {
        match place {
            Place::Screen(id)
            | Place::Popup(id)
            | Place::Catcher(id, _)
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
        let rect = match bar.position {
            Edge::Top => Rect::new(bar.margin, bar.margin, width - 2.0 * bar.margin, bar.height),
            Edge::Bottom => Rect::new(
                bar.margin,
                height - bar.margin - bar.height,
                width - 2.0 * bar.margin,
                bar.height,
            ),
            Edge::Left => Rect::new(bar.margin, bar.margin, bar.height, height - 2.0 * bar.margin),
            Edge::Right => Rect::new(
                width - bar.margin - bar.height,
                bar.margin,
                bar.height,
                height - 2.0 * bar.margin,
            ),
        };
        Some(rect)
    }

    /// Screen-space top-left origin of the bar layer surface on `output`.
    pub(super) fn bar_surface_origin(&self, output: OutputId) -> Option<(f32, f32)> {
        let bar = self.bar_on_screen(output)?;
        let auto = self.config.bar.auto_hide;
        let x = if auto && self.config.bar.position == Edge::Left {
            0.0
        } else {
            bar.x
        };
        let y = if auto && self.config.bar.position == Edge::Top {
            0.0
        } else {
            bar.y
        };
        Some((x, y))
    }

    /// Bar pill bounding rect in local surface coordinates on `output`.
    fn bar_local_rect(&self, output: OutputId) -> Option<Rect> {
        let (_, width, height) = self.screens.borrow().get(&output).cloned()?;
        let bar = &self.config.bar;
        let rect = match bar.position {
            Edge::Top => Rect::new(
                0.0,
                if bar.auto_hide { bar.margin } else { 0.0 },
                (width - 2.0 * bar.margin).max(0.0),
                bar.height,
            ),
            Edge::Bottom => Rect::new(0.0, 0.0, (width - 2.0 * bar.margin).max(0.0), bar.height),
            Edge::Left => Rect::new(
                if bar.auto_hide { bar.margin } else { 0.0 },
                0.0,
                bar.height,
                (height - 2.0 * bar.margin).max(0.0),
            ),
            Edge::Right => Rect::new(0.0, 0.0, bar.height, (height - 2.0 * bar.margin).max(0.0)),
        };
        Some(rect)
    }

    /// Where the part `key` of the bar on `output` is, on the screen.
    fn part_on_screen(&self, output: OutputId, key: &str) -> Option<Rect> {
        if key == popup::HERE {
            return self.menu_here;
        }
        let (ox, oy) = self.bar_surface_origin(output)?;
        let tree = &self.surfaces.get(&Place::Screen(output))?.tree;
        let rect = match key.strip_prefix("tray:") {
            Some(address) => tree.rect_of(("tray", address)),
            None => tree.rect_of(key),
        }?;
        Some(Rect::new(ox + rect.x, oy + rect.y, rect.w, rect.h))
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
                    || (settings.quiet_sharing && !self.niri.active_casts().is_empty())
                    || (self.game_active() && self.config.game.quiet);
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
            let (anchor, margin) = match self.config.osd.position {
                Edge::Top => (Anchor::TOP, (36, 0, 0, 0)),
                Edge::Bottom => (Anchor::BOTTOM, (0, 0, 36, 0)),
                Edge::Left => (Anchor::LEFT, (0, 0, 0, 36)),
                Edge::Right => (Anchor::RIGHT, (0, 36, 0, 0)),
            };
            let spec = LayerSpec {
                output,
                layer: Layer::Overlay,
                anchor,
                size: (
                    (osd::WIDTH + 2.0 * osd::PAD) as u32,
                    (osd::HEIGHT + 2.0 * osd::PAD + 12.0) as u32,
                ),
                margin,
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
        let (vert, side) = match self.config.notifications.position {
            crate::config::Corner::TopLeft => (Anchor::TOP, Anchor::LEFT),
            crate::config::Corner::TopRight => (Anchor::TOP, Anchor::RIGHT),
            crate::config::Corner::BottomLeft => (Anchor::BOTTOM, Anchor::LEFT),
            crate::config::Corner::BottomRight => (Anchor::BOTTOM, Anchor::RIGHT),
        };
        let screen_h = self.screens.borrow().get(&output).map_or(1080.0, |&(_, _, h)| h);
        let reserved_h = if self.config.bar.position.is_vertical() {
            0.0
        } else {
            self.config.bar.height
        };
        let max_h = (screen_h - reserved_h - self.config.bar.margin * 2.0).max(180.0) as u32;
        let height = self.toasts_height.max(180).min(max_h);
        let spec = LayerSpec {
            output,
            layer: if over { Layer::Overlay } else { Layer::Top },
            anchor: vert | side,
            size: (toasts::STRIP as u32, height),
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
        if notification.app != "Timer" && notification.app != "Capture" {
            crate::sfx::play(&self.config.sounds, crate::sfx::Cue::Notification);
        }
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
        if !open.panel.open || !matches!(open.shows, popup::Shows::History) {
            return;
        }
        self.notes.unread = 0;
        let output = open.output;
        open.stale = true;
        ui.dirty(Place::Popup(output));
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
                shows: popup::Shows::Calendar { shown, .. },
                ..
            }) => *shown,
            _ => {
                let today = clock::now().date_naive();
                (today.year(), today.month())
            }
        }
    }

    fn arm_calendar_reminders(&mut self, ui: &mut Ui<Self>) {
        if let Some(token) = self.cal_remind_token.take() {
            ui.handle().remove(token);
        }
        if self.config.bar.clock.calendars.is_empty() {
            return;
        }
        self.remind_calendar(ui);
        if let Ok(token) = ui
            .handle()
            .insert_source(Timer::from_duration(Duration::from_secs(30)), |_, _, app| {
                app.shell.remind_calendar(&mut app.ui);
                TimeoutAction::ToDuration(Duration::from_secs(30))
            })
        {
            self.cal_remind_token = Some(token);
        }
    }

    /// Toasts an event whose start is this minute. An all-day event is not
    /// a reminder. Each one is said once.
    fn remind_calendar(&mut self, ui: &mut Ui<Self>) {
        use chrono::Timelike;
        let now = clock::now();
        let today = now.date_naive();
        let minute = format!("{:02}:{:02}", now.hour(), now.minute());
        let events = crate::ics::load_range(&self.config.bar.clock.calendars, today, today);
        let Some(list) = events.get(&today) else {
            return;
        };
        for event in list {
            let Some(time) = event.time.as_deref() else { continue };
            if time != minute {
                continue;
            }
            let key = format!("{today} {time} {}", event.summary);
            if !self.cal_reminded.insert(key) {
                continue;
            }
            let id = self.local_notify_id;
            self.local_notify_id = self.local_notify_id.wrapping_add(1);
            let note = notify::Notification {
                id,
                app: "Calendar".into(),
                summary: event.summary.clone(),
                body: time.to_owned(),
                timeout: notify::Timeout::Ours,
                ..notify::Notification::default()
            };
            let most = self.config.notifications.history;
            self.notes.add(note.clone(), most);
            self.toast(ui, note);
        }
    }

    /// Loads local `.ics` events covering the 6-week calendar grid for `shown`.
    fn refresh_calendar_events(&mut self, shown: (i32, u32)) {
        if self.config.bar.clock.calendars.is_empty() {
            self.cal_events.clear();
            return;
        }
        let grid = calendar::weeks(shown.0, shown.1);
        let start = grid[0].1[0];
        let end = grid[grid.len() - 1].1[6];
        self.cal_events = crate::ics::load_range(&self.config.bar.clock.calendars, start, end);
    }

    /// Does what a part asks, on `place`.
    fn act(&mut self, ui: &mut Ui<Self>, place: Place, msg: &Msg) {
        let output = match place {
            Place::Screen(id)
            | Place::Popup(id)
            | Place::Catcher(id, _)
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
                        self.refresh_calendar_events(shown);
                        self.show(ui, output, popup::Shows::Calendar { shown, selected: today });
                    }
                }
            }
            Msg::MediaPopup => {
                if let Some(output) = output {
                    let showing = self
                        .popup
                        .as_ref()
                        .is_some_and(|open| open.panel.open && matches!(open.shows, popup::Shows::Media));
                    if showing {
                        self.close(ui);
                    } else if let Some(active) = self.active_media().cloned() {
                        if let Some(asks) = &self.media_asks {
                            let _ = asks.try_send(mpris::Ask::RefreshPosition(active.name.clone()));
                        }
                        self.sync_media_art(ui);
                        self.show(ui, output, popup::Shows::Media);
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
                self.refresh_calendar_events(shown);
                if let Some(open) = &mut self.popup {
                    let selected = match open.shows {
                        popup::Shows::Calendar { selected, .. } => selected,
                        _ => clock::now().date_naive(),
                    };
                    open.shows = popup::Shows::Calendar { shown, selected };
                    open.stale = true;
                    ui.dirty(Place::Popup(open.output));
                }
            }
            Msg::CalendarToday => {
                use chrono::Datelike;
                let today = clock::now().date_naive();
                let shown = (today.year(), today.month());
                self.refresh_calendar_events(shown);
                if let Some(open) = &mut self.popup {
                    open.shows = popup::Shows::Calendar { shown, selected: today };
                    open.stale = true;
                    ui.dirty(Place::Popup(open.output));
                }
            }
            Msg::CalendarSelect(day) => {
                if let Some(open) = &mut self.popup
                    && let popup::Shows::Calendar { shown, .. } = open.shows
                {
                    open.shows = popup::Shows::Calendar { shown, selected: *day };
                    open.stale = true;
                    ui.dirty(Place::Popup(open.output));
                }
            }
            Msg::TimerPreset(secs, label) => {
                self.cal_timer.start_preset(*secs, label, std::time::Instant::now());
                self.sync_cal_timer(ui);
                if let Some(open) = &mut self.popup {
                    open.stale = true;
                    ui.dirty(Place::Popup(open.output));
                }
                self.changed(ui);
            }
            Msg::TimerToggle => {
                self.cal_timer.toggle(std::time::Instant::now());
                self.sync_cal_timer(ui);
                if let Some(open) = &mut self.popup {
                    open.stale = true;
                    ui.dirty(Place::Popup(open.output));
                }
                self.changed(ui);
            }
            Msg::TimerReset => {
                self.cal_timer.reset();
                self.sync_cal_timer(ui);
                if let Some(open) = &mut self.popup {
                    open.stale = true;
                    ui.dirty(Place::Popup(open.output));
                }
                self.changed(ui);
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
                // The bar's own context menu: jump to the chosen settings page or key.
                if let Some(popup::Popup {
                    shows: popup::Shows::Menu { address, .. },
                    ..
                }) = &self.popup
                    && address.is_empty()
                {
                    let target = usize::try_from(*id - 1)
                        .ok()
                        .and_then(|idx| self.bar_menu_targets.get(idx).copied())
                        .unwrap_or("bar");
                    self.close(ui);
                    open_settings(Some(target));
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
                    self.show(ui, output, popup::Shows::History);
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
            Msg::StopCasts => {
                for session_id in self.niri.pipewire_cast_sessions() {
                    crate::compositor::desktop().stop_cast(session_id);
                }
            }
            Msg::UnitsPopup => {
                if let Some(output) = output
                    && !self.units.is_empty()
                {
                    self.show(ui, output, popup::Shows::Units);
                }
            }
            Msg::SystemPopup => {
                if let Some(output) = output {
                    self.system = system::sample(&mut self.system_cpu);
                    self.show(ui, output, popup::Shows::System);
                }
            }
            Msg::WeatherPopup => {
                if let Some(output) = output {
                    self.show(ui, output, popup::Shows::Weather);
                }
            }
            Msg::WeatherRefresh => {
                if let Some((lat, lon)) = self.config.weather_coords() {
                    self.fetch_weather(ui, lat, lon);
                }
            }
            Msg::UnitRestart(at) => {
                if let Some(unit) = self.units.get(*at).cloned() {
                    let key = unit.key();
                    self.unit_errors.remove(&key);
                    let sender = ui.sender();
                    let _ = std::thread::Builder::new().name("unit-restart".into()).spawn(move || {
                        let err = crate::units::restart(&unit).err();
                        let _ = sender.send(Message::UnitError(key, err));
                    });
                }
            }
            Msg::UnitClear(at) => {
                if let Some(unit) = self.units.get(*at).cloned() {
                    let key = unit.key();
                    self.unit_errors.remove(&key);
                    let sender = ui.sender();
                    let _ = std::thread::Builder::new().name("unit-clear".into()).spawn(move || {
                        let err = crate::units::clear(&unit).err();
                        let _ = sender.send(Message::UnitError(key, err));
                    });
                }
            }
            Msg::UnitClearAll => {
                let all = self.units.clone();
                if let Some(first) = all.first().map(crate::units::FailedUnit::key) {
                    self.unit_errors.clear();
                    let sender = ui.sender();
                    let _ = std::thread::Builder::new()
                        .name("unit-clear-all".into())
                        .spawn(move || {
                            let err = crate::units::clear_all(&all).err();
                            let _ = sender.send(Message::UnitError(first, err));
                        });
                }
            }
            Msg::UnitLogs(at) => {
                if let Some(unit) = self.units.get(*at).cloned() {
                    let key = unit.key();
                    if !self.unit_logs_open.remove(&key) {
                        self.unit_logs_open.insert(key.clone());
                        if !self.unit_logs.contains_key(&key) {
                            let sender = ui.sender();
                            let _ = std::thread::Builder::new().name("unit-logs".into()).spawn(move || {
                                let text = crate::units::journal(&unit);
                                let _ = sender.send(Message::UnitLogs(key, text));
                            });
                        }
                    }
                    if let Some(open) = &mut self.popup
                        && matches!(open.shows, popup::Shows::Units)
                    {
                        open.stale = true;
                        ui.dirty(Place::Popup(open.output));
                    }
                }
            }
            Msg::CopyUnits => {
                if !self.units.is_empty() {
                    let names: Vec<String> = self.units.iter().map(crate::units::FailedUnit::key).collect();
                    ui.copy(names.join("\n"));
                }
            }
            Msg::ScriptClick(name) => self.run_script_action(ui, name, false),
            Msg::ScriptRightClick(name) => self.run_script_action(ui, name, true),
            Msg::ScriptScroll(name, steps) => self.run_script_scroll(ui, name, *steps),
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
            Msg::OpenUrl(url) => {
                let app = crate::apps::App {
                    id: "link".into(),
                    exec: vec!["xdg-open".into(), url.clone()],
                    ..Default::default()
                };
                if let Err(error) = crate::launch::start(&app, None, &[], None) {
                    tracing::warn!(%error, %url, "could not open notification link");
                }
            }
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
        self.launcher.default_currency = self.config.launcher.currency.clone();
        self.launcher.pinned = self.config.launcher.pinned.clone();
        self.launcher.hidden = self.config.launcher.hidden.clone();
        self.launcher.custom = self.config.launcher.modes.clone();
        self.launcher.capture = self.shot.offer(&self.config.shot);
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

    pub(super) fn game_active(&self) -> bool {
        self.game_manual || self.game_auto
    }

    pub(super) fn set_game_manual(&mut self, ui: &mut Ui<Self>, on: bool) {
        self.game_manual = on;
        self.sync_game(ui);
        control::refresh(self, ui);
    }

    fn has_fullscreen_window(&self) -> bool {
        let screens = self.screens.borrow();
        self.niri.has_fullscreen(|name| {
            screens
                .values()
                .find(|(known, _, _)| known == name)
                .map(|&(_, w, h)| (w, h))
        })
    }

    fn sync_game(&mut self, ui: &mut Ui<Self>) {
        let was_active = self.game_active();
        self.game_auto = self.config.game.fullscreen && self.has_fullscreen_window();
        let active = self.game_active();
        let base_mode = match self.config.motion.mode {
            crate::config::Pace::Normal => yokoso_ui::motion::Mode::Normal,
            crate::config::Pace::Reduced => yokoso_ui::motion::Mode::Reduced,
            crate::config::Pace::Off => yokoso_ui::motion::Mode::Off,
        };
        let wanted_mode = if active && self.config.game.disable_animations {
            yokoso_ui::motion::Mode::Off
        } else {
            base_mode
        };
        let motion_changed = self.theme.motion.mode != wanted_mode;
        self.theme.motion.mode = wanted_mode;
        if active && self.config.game.awake {
            if !self.idle.awake {
                self.game_held_awake = true;
                control::set_awake(self, ui, true);
            }
        } else if self.game_held_awake {
            self.game_held_awake = false;
            if self.idle.awake {
                control::set_awake(self, ui, false);
            }
        }
        if active != was_active || motion_changed {
            self.changed(ui);
        }
    }

    fn blur_suppressed(&self) -> bool {
        self.game_active() && self.config.game.disable_blur
    }

    fn any_blur(&self) -> bool {
        self.config.look.blur
            || self.config.look.toast_blur
            || self.config.look.bar_blur
            || self.config.look.settings_blur
    }

    fn bar_alpha(&self) -> f32 {
        if self.blur_suppressed() {
            return 1.0;
        }
        if self.config.look.bar_blur || (!self.any_blur() && self.config.look.opacity < 0.999) {
            self.theme.opacity
        } else {
            1.0
        }
    }

    fn panel_alpha(&self) -> f32 {
        if self.blur_suppressed() {
            return 1.0;
        }
        if self.config.look.blur || (!self.any_blur() && self.config.look.opacity < 0.999) {
            self.theme.opacity
        } else {
            1.0
        }
    }

    fn toast_alpha(&self) -> f32 {
        if self.blur_suppressed() {
            return 1.0;
        }
        if self.config.look.toast_blur || (!self.any_blur() && self.config.look.opacity < 0.999) {
            self.theme.opacity
        } else {
            1.0
        }
    }

    /// Tight screen-space bounding box around the launcher card + shadow.
    fn launcher_bounds(&self, output: OutputId) -> Rect {
        let screen = self
            .screens
            .borrow()
            .get(&output)
            .map_or((1920.0, 1080.0), |&(_, w, h)| (w, h));
        let (button, to) = launcher::Launcher::rects(screen.0, screen.1);
        popup::tight_box(button.union(&to), screen)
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
                crate::compositor::desktop().focus_window(id);
                self.launcher_close(ui);
            }
            launcher::Done::CloseWindow(id) => {
                crate::compositor::desktop().close_window(id);
                ui.dirty(key);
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
            launcher::Done::PickColor => {
                self.launcher_close(ui);
                let sender = ui.sender();
                crate::niri::pick_color(move |picked| {
                    if let Some(rgb) = picked {
                        let _ = sender.send(Message::PickedColor(rgb));
                    }
                });
            }
            launcher::Done::Redraw => ui.dirty(key),
            launcher::Done::Nothing => {}
        }
        self.launcher_threads(ui);
    }

    /// What the launcher wants done on threads of their own: `qalc` asked,
    /// script mode lists, wallpaper thumbnails; the answers come back as
    /// messages, the launcher never waiting on them.
    fn launcher_threads(&mut self, ui: &mut Ui<Self>) {
        if self.launcher.take_rates() {
            let sender = ui.sender();
            let _ = std::thread::Builder::new().name("currency".into()).spawn(move || {
                let rates = crate::currency::fetch();
                let _ = sender.send(Message::CurrencyRates(rates));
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
        if let Some(ask) = self.launcher.take_files() {
            let sender = ui.sender();
            let _ = std::thread::Builder::new().name("files".into()).spawn(move || {
                if let Some(found) = ask.run() {
                    let _ = sender.send(Message::FilesFound(found));
                }
            });
        }
        let wall_paths = self.launcher.take_wall_thumbs();
        if !wall_paths.is_empty() {
            let sender = ui.sender();
            let _ = std::thread::Builder::new().name("wall-thumbs".into()).spawn(move || {
                for path in wall_paths {
                    let thumb = crate::wallpaper::fit::Source::read(&path)
                        .ok()
                        .and_then(|src| {
                            crate::wallpaper::fit::make(
                                &src,
                                (64, 64),
                                crate::wallpaper::Fit::Cover,
                                yokoso_ui::Color::BLACK,
                            )
                            .ok()
                        })
                        .map(|made| made.picture);
                    if sender.send(Message::WallThumb(path, thumb)).is_err() {
                        break;
                    }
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
                    app.shell.last_damage.remove(&Place::Launcher(output));
                    app.ui.refresh_surfaces();
                    app.ui.dirty_all();
                    TimeoutAction::Drop
                }
            });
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

    fn show_label(&self, place: Place, mode: crate::config::LabelMode, key: &str) -> bool {
        let hovered = self.surfaces.get(&place).is_some_and(|s| s.tree.is_hovered(key));
        mode.show(hovered)
    }

    fn has_hover_label(&self) -> bool {
        use crate::config::LabelMode;
        self.config.bar.battery.label == LabelMode::Hover
            || self.config.bar.sound.label == LabelMode::Hover
            || self.config.bar.network.label == LabelMode::Hover
    }

    /// A part, as it shows on `place` now; None where it has nothing to show.
    fn module(&self, place: Place, module: Module) -> Option<El<Msg>> {
        let sizes = &self.theme.sizes;
        let vertical = self.config.bar.position.is_vertical();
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
        let built = match module {
            Module::Clock => {
                let mut parts: Vec<El<Msg>> = if vertical {
                    let mut lines = Vec::new();
                    for chunk in self.time.split(':') {
                        for word in chunk.split_whitespace() {
                            if !word.is_empty() {
                                lines.push(El::text(word, Type::Body).weight(600.0).tabular().rolling());
                            }
                        }
                    }
                    if lines.is_empty() {
                        lines.push(El::text(&self.time, Type::Body).weight(600.0).tabular().rolling());
                    }
                    lines
                } else {
                    let mut p = vec![El::text(&self.time, Type::Body).weight(600.0).tabular().rolling()];
                    if let Some(date) = &self.date {
                        p.push(El::text(date, Type::Body).weight(500.0));
                    }
                    p
                };
                if self.cal_timer.active() {
                    let ink = if self.cal_timer.running() {
                        yokoso_ui::el::Ink::Primary
                    } else {
                        yokoso_ui::el::Ink::OnSurfaceVariant
                    };
                    parts.push(
                        El::text(
                            self.cal_timer.formatted(std::time::Instant::now()),
                            if vertical { Type::Small } else { Type::Label },
                        )
                        .weight(700.0)
                        .tabular()
                        .ink(ink),
                    );
                }
                let mut btn = El::press(sizes.gap * 0.75, parts, Some(Msg::Calendar))
                    .selected(self.open_part().as_deref() == Some("clock"))
                    .key("clock")
                    .padding(pad)
                    .height(Size::Fill(1.0));
                if vertical && let Some(date) = &self.date {
                    btn = btn.tooltip(format!("{} \u{b7} {date}", self.time));
                }
                Some(btn)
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
            Module::Units => units::part(
                &self.units,
                self.open_part().as_deref() == Some("units"),
                &self.theme,
                pad,
            ),
            Module::System => Some(system::part(
                &self.system,
                self.open_part().as_deref() == Some("system"),
                vertical,
                &self.theme,
                pad,
            )),
            Module::Weather => Some(weather::part(
                self.weather.as_ref(),
                self.config.bar.weather.unit == crate::config::TempUnit::Fahrenheit,
                self.open_part().as_deref() == Some("weather"),
                vertical,
                &self.theme,
                pad,
            )),
            Module::Title => (!vertical).then(|| title::view(&self.niri, pad)).flatten(),
            Module::Locks => locks::view(self.locks, pad),
            Module::Session => Some(session::part(round, self.session.panel.open)),
            Module::Control => Some(control::part(round, self.open_part().as_deref() == Some("control"))),
            Module::Battery => {
                let show = self.show_label(place, self.config.bar.battery.label, "battery");
                battery::view(
                    &self.power,
                    show,
                    vertical,
                    &self.theme,
                    if show { pad } else { round },
                    self.opens(module),
                )
            }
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
                self.config.bar.media.max_chars,
                vertical,
                &self.theme,
                pad,
            ),
            Module::Privacy => {
                let casts = privacy::CastInfo {
                    active: self.niri.active_casts().len(),
                    stoppable: !self.niri.pipewire_cast_sessions().is_empty(),
                    descriptions: self.niri.cast_descriptions(),
                };
                privacy::view(
                    &self.using,
                    &casts,
                    matches!(&self.mic, pw::Sound::Out(mic) if mic.muted),
                    &self.theme,
                    round,
                    self.opens(module),
                )
            }
            Module::Tray => tray::view(
                &self.tray,
                &self.config.bar.tray,
                self.tray_drawer,
                self.theme.sizes.icon,
                self.open_part().as_deref(),
                vertical,
            ),
            Module::Sound => {
                let show = self.show_label(place, self.config.bar.sound.label, "sound");
                Some(sound::view(
                    &self.sound,
                    show,
                    vertical,
                    &self.theme,
                    if show { pad } else { round },
                    self.opens(module),
                ))
            }
            Module::Network => {
                let show = !vertical && self.show_label(place, self.config.bar.network.label, "network");
                let ts = self.config.bar.network.tailscale.then_some(&self.tailscale);
                Some(network::view(
                    &network::flying(&self.net, self.airplane),
                    &self.config.bar.network.vpn,
                    show,
                    ts,
                    &self.theme,
                    if show { pad } else { round },
                    self.opens(module),
                ))
            }
            Module::Workspaces => {
                let (output, width) = self.screen(place)?;
                workspaces::view(
                    &self.niri,
                    &output,
                    width,
                    &self.config.bar.workspaces,
                    &self.ws_icons,
                    vertical,
                    &self.theme,
                )
            }
        }?;
        if vertical && !matches!(module, Module::Workspaces | Module::Tray) {
            Some(fit_vertical(built, 6.0))
        } else {
            Some(built)
        }
    }

    fn remember_screens(&self, outputs: &[Output]) {
        *self.screens.borrow_mut() = outputs
            .iter()
            .map(|output| {
                (
                    output.id,
                    (output.name.clone(), output.size.0 as f32, output.size.1 as f32),
                )
            })
            .collect();
        *self.screen_desc.borrow_mut() = outputs
            .iter()
            .map(|output| (output.id, output.description.clone()))
            .collect();
    }

    /// Modules for this bar: a `[[bar.layout]]` match, else the shared lists.
    fn bar_modules(&self, place: Place) -> (&[Module], &[Module], &[Module]) {
        let bar = &self.config.bar;
        let Place::Screen(id) = place else {
            return (&bar.left, &bar.center, &bar.right);
        };
        let connector = self
            .screens
            .borrow()
            .get(&id)
            .map(|screen| screen.0.clone())
            .unwrap_or_default();
        let description = self.screen_desc.borrow().get(&id).cloned().unwrap_or_default();
        match crate::config::bar_layout(&bar.layout, &connector, &description) {
            Some(layout) => (&layout.left, &layout.center, &layout.right),
            None => (&bar.left, &bar.center, &bar.right),
        }
    }

    /// The whole bar on `place`: its start, its middle, and its end, the
    /// middle in the middle however long the others are.
    fn view(&self, place: Place) -> El<Msg> {
        let bar = &self.config.bar;
        let vertical = bar.position.is_vertical();
        let gap = match bar.look {
            crate::config::BarLook::Capsules => self.theme.sizes.gap.max(10.0),
            _ => self.theme.sizes.gap / 3.0,
        };
        let parts = |modules: &[Module]| -> Vec<El<Msg>> {
            modules
                .iter()
                .filter_map(|module| self.module(place, *module))
                // Moved to another place, a part glides there; new, it
                // comes in, and taken off, it fades where it was.
                .map(|part| part.glide().roams())
                .collect()
        };
        let pad = Edges::xy(self.theme.sizes.pad * 0.75, 0.0);
        let script_parts = |section: crate::config::BarSection| -> Vec<El<Msg>> {
            bar.scripts
                .iter()
                .filter(|s| s.section == section && !s.name.is_empty())
                .filter_map(|s| {
                    let out = self.script_outputs.get(&s.name)?;
                    let part = scripts::view(
                        &s.name,
                        out,
                        !s.on_click.trim().is_empty(),
                        !s.on_right_click.trim().is_empty(),
                        !s.on_scroll.trim().is_empty(),
                        pad,
                    );
                    let part = if vertical { fit_vertical(part, 6.0) } else { part };
                    Some(part.glide().roams())
                })
                .collect()
        };
        let (left_modules, center_modules, right_modules) = self.bar_modules(place);
        let mut left = parts(left_modules);
        left.extend(script_parts(crate::config::BarSection::Left));
        let mut center = parts(center_modules);
        center.extend(script_parts(crate::config::BarSection::Center));
        let mut right = Vec::new();
        right.extend(capture::part(self.shot.recording.as_ref(), &self.theme).map(|part| {
            let part = if vertical { fit_vertical(part, 6.0) } else { part };
            part.glide().roams()
        }));
        right.extend(script_parts(crate::config::BarSection::Right));
        right.extend(parts(right_modules));

        if vertical {
            let left_slot = El::column(
                0.0,
                if left.is_empty() {
                    vec![El::spacer().height(Size::Fill(1.0))]
                } else {
                    vec![
                        El::column(gap, left)
                            .align(Align::Center)
                            .width(Size::Fill(1.0))
                            .key("island:left"),
                        El::spacer().height(Size::Fill(1.0)),
                    ]
                },
            )
            .align(Align::Center)
            .width(Size::Fill(1.0))
            .height(Size::Fill(1.0));

            let center_slot = if center.is_empty() {
                El::column(0.0, Vec::new()).width(Size::Fill(1.0))
            } else {
                El::column(gap, center)
                    .align(Align::Center)
                    .width(Size::Fill(1.0))
                    .key("island:center")
            };

            let right_slot = El::column(
                0.0,
                if right.is_empty() {
                    vec![El::spacer().height(Size::Fill(1.0))]
                } else {
                    vec![
                        El::spacer().height(Size::Fill(1.0)),
                        El::column(gap, right)
                            .align(Align::Center)
                            .width(Size::Fill(1.0))
                            .key("island:right"),
                    ]
                },
            )
            .align(Align::Center)
            .width(Size::Fill(1.0))
            .height(Size::Fill(1.0));

            return El::column(0.0, vec![left_slot, center_slot, right_slot])
                .align(Align::Center)
                .padding(Edges::all(4.0))
                .fill();
        }

        let left_slot = El::row(
            0.0,
            if left.is_empty() {
                vec![El::spacer().width(Size::Fill(1.0))]
            } else {
                vec![
                    El::row(gap, left)
                        .align(Align::Center)
                        .height(Size::Fill(1.0))
                        .key("island:left"),
                    El::spacer().width(Size::Fill(1.0)),
                ]
            },
        )
        .align(Align::Center)
        .width(Size::Fill(1.0))
        .height(Size::Fill(1.0));

        let center_slot = if center.is_empty() {
            El::row(0.0, Vec::new()).height(Size::Fill(1.0))
        } else {
            El::row(gap, center)
                .align(Align::Center)
                .height(Size::Fill(1.0))
                .key("island:center")
        };

        let right_slot = El::row(
            0.0,
            if right.is_empty() {
                vec![El::spacer().width(Size::Fill(1.0))]
            } else {
                vec![
                    El::spacer().width(Size::Fill(1.0)),
                    El::row(gap, right)
                        .align(Align::Center)
                        .height(Size::Fill(1.0))
                        .key("island:right"),
                ]
            },
        )
        .align(Align::Center)
        .width(Size::Fill(1.0))
        .height(Size::Fill(1.0));

        El::row(0.0, vec![left_slot, center_slot, right_slot])
            .align(Align::Center)
            .padding(Edges::all(4.0))
            .fill()
    }

    /// Background pill rectangles for the bar on `key`, respecting `bar.look`
    /// (`whole`, `islands`, or `capsules`).
    fn bar_rects(&self, key: Place, bar_rect: Rect) -> Vec<Rect> {
        let vertical = self.config.bar.position.is_vertical();
        let clamp_pill = |r: Rect, pad: f32| -> Option<Rect> {
            if vertical {
                if r.h < 1.0 {
                    return None;
                }
                let top = (r.y - pad).max(bar_rect.y);
                let bottom = (r.bottom() + pad).min(bar_rect.bottom());
                let h = (bottom - top).max(0.0);
                (h >= 2.0).then(|| Rect::new(bar_rect.x, top, bar_rect.w, h))
            } else {
                if r.w < 1.0 {
                    return None;
                }
                let left = (r.x - pad).max(bar_rect.x);
                let right = (r.right() + pad).min(bar_rect.right());
                let w = (right - left).max(0.0);
                (w >= 2.0).then(|| Rect::new(left, bar_rect.y, w, bar_rect.h))
            }
        };
        match self.config.bar.look {
            crate::config::BarLook::Whole => vec![bar_rect],
            crate::config::BarLook::Islands => {
                let Some(surface) = self.surfaces.get(&key) else {
                    return vec![bar_rect];
                };
                ["island:left", "island:center", "island:right"]
                    .into_iter()
                    .filter_map(|island| surface.tree.rect_of(island))
                    .filter_map(|r| clamp_pill(r, 4.0))
                    .collect()
            }
            crate::config::BarLook::Capsules => {
                let Some(surface) = self.surfaces.get(&key) else {
                    return vec![bar_rect];
                };
                ["island:left", "island:center", "island:right"]
                    .into_iter()
                    .flat_map(|island| surface.tree.child_rects_of(island))
                    .filter_map(|r| clamp_pill(r, 3.0))
                    .collect()
            }
        }
    }
}

/// Adapts a horizontal bar pill element (`Press`, `Row`, or `Tooltip`) for a
/// vertical bar: stacks children in a centered column filling the bar's width.
fn fit_vertical(mut el: El<Msg>, pad_y: f32) -> El<Msg> {
    match &mut el.kind {
        yokoso_ui::el::Kind::Tooltip { .. } => {
            el.height = Size::Hug;
            el.width = Size::Fill(1.0);
            for child in &mut el.children {
                *child = fit_vertical(std::mem::replace(child, El::spacer()), pad_y);
            }
            el
        }
        yokoso_ui::el::Kind::Row { gap, .. } => {
            let g = *gap;
            let children: Vec<El<Msg>> = std::mem::take(&mut el.children)
                .into_iter()
                .map(|child| fit_vertical(child, pad_y))
                .collect();
            el.kind = yokoso_ui::el::Kind::Column {
                gap: g,
                align: Align::Center,
            };
            el.children = children;
            el.height = Size::Hug;
            el.width = Size::Fill(1.0);
            el
        }
        yokoso_ui::el::Kind::Press(press) => {
            el.height = Size::Hug;
            el.width = Size::Fill(1.0);
            el.padding = Edges::xy(2.0, pad_y);
            let gap = press.gap.min(3.0);
            let children = std::mem::take(&mut el.children);
            el.children = vec![El::column(gap, children).align(Align::Center).width(Size::Fill(1.0))];
            el
        }
        _ => {
            el.height = Size::Hug;
            el.width = Size::Fill(1.0);
            el
        }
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
const PART_KEYS: [&str; 15] = [
    "launcher",
    "workspaces",
    "media",
    "clock",
    "weather",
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
    if screens.iter().any(|screen| screen == "*") {
        return outputs.iter().collect();
    }
    if !screens.is_empty() {
        let matched: Vec<&Output> = outputs
            .iter()
            .filter(|output| {
                screens
                    .iter()
                    .any(|screen| *screen == output.name || output.description.contains(screen.as_str()))
            })
            .collect();
        if !matched.is_empty() {
            return matched;
        }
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
            Message::Net(_) | Message::Tailscale(_) => "network",
            Message::Weather(_) => "weather",
            Message::Airplane(_) => "airplane",
            Message::Sound(_) => "sound",
            Message::Tray(_) => "tray",
            Message::Media(_) | Message::MediaArt(..) => "media",
            Message::Notes(_) => "notifications",
            Message::Brightness(_) => "brightness",
            Message::Qalc(..) | Message::CurrencyRates(_) => "launcher",
            Message::Wallpaper(_) => "wallpaper",
            Message::Control(_) => "control",
            Message::Polkit(_) => "polkit",
            Message::Token(..) => "activation",
            Message::Logind(_) => "logind",
            Message::Listed(_) | Message::FilesFound(_) => "launcher",
            Message::SessionCan(_) => "session",
            Message::Shot(_) => "capture",
            Message::ClipImage { .. } | Message::ClipThumb(..) => "clipboard",
            Message::Units(_) | Message::UnitLogs(..) | Message::UnitError(..) => "units",
            Message::ScriptOutput(_, _) => "script",
            Message::WallThumb(_, _) => "wall-thumb",
            Message::PickedColor(_) => "color",
            Message::RefreshSurfaces | Message::ResizePopup(..) => "layout",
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
                    let keep: std::collections::HashSet<String> =
                        self.units.iter().map(crate::units::FailedUnit::key).collect();
                    self.unit_logs.retain(|k, _| keep.contains(k));
                    self.unit_logs_open.retain(|k| keep.contains(k));
                    self.unit_errors.retain(|k, _| keep.contains(k));
                    let showing_units = self
                        .popup
                        .as_ref()
                        .is_some_and(|open| open.panel.open && matches!(open.shows, popup::Shows::Units));
                    if showing_units {
                        if self.units.is_empty() {
                            self.close(ui);
                        } else if let Some(open) = &mut self.popup {
                            open.stale = true;
                            ui.dirty(Place::Popup(open.output));
                        }
                    }
                    self.changed(ui);
                }
            }
            Message::UnitLogs(key, text) => {
                self.unit_logs.insert(key, text);
                if let Some(open) = &mut self.popup
                    && matches!(open.shows, popup::Shows::Units)
                {
                    open.stale = true;
                    ui.dirty(Place::Popup(open.output));
                }
            }
            Message::UnitError(key, err) => {
                match err {
                    Some(msg) => {
                        self.unit_errors.insert(key, msg);
                    }
                    None => {
                        self.unit_errors.remove(&key);
                    }
                }
                if let Some(open) = &mut self.popup
                    && matches!(open.shows, popup::Shows::Units)
                {
                    open.stale = true;
                    ui.dirty(Place::Popup(open.output));
                }
            }
            Message::ScriptOutput(name, output) => {
                let changed = match output {
                    Some(out) => {
                        if self.script_outputs.get(&name) == Some(&out) {
                            false
                        } else {
                            self.script_outputs.insert(name, out);
                            true
                        }
                    }
                    None => self.script_outputs.remove(&name).is_some(),
                };
                if changed {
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
                        && matches!(open.shows, popup::Shows::Media)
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
                } else if let Some(popup::Popup {
                    output,
                    shows:
                        popup::Shows::Menu {
                            address: open_address,
                            parent: open_parent,
                            entries: current,
                            ..
                        },
                    panel,
                    stale,
                    ..
                }) = &mut self.popup
                    && panel.open
                    && *open_address == address
                    && *open_parent == parent
                    && *current != entries
                {
                    *current = entries;
                    *stale = true;
                    ui.dirty(Place::Popup(*output));
                }
            }
            Message::Sound(heard) => {
                self.control.sound.mix = heard.mix;
                if heard.bt_cards != self.control.bluetooth.cards {
                    control::bluetooth::set_cards(&mut self.control.bluetooth, heard.bt_cards);
                    control::refresh(self, ui);
                }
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
                    let label = self.config.bar.network.label != crate::config::LabelMode::Never;
                    let airplane = self.airplane;
                    let seen = network::looks(&network::flying(&net, airplane), named, label)
                        != network::looks(&network::flying(&self.net, airplane), named, label);
                    self.net = net;
                    self.changed_if(ui, seen);
                }
            }
            Message::Tailscale(status) => {
                if status != self.tailscale {
                    let was_up = self.tailscale.available && self.tailscale.backend.is_running();
                    let now_up = status.available && status.backend.is_running();
                    self.tailscale = status;
                    if was_up != now_up {
                        self.changed(ui);
                    }
                    if let Some(open) = &mut self.popup
                        && matches!(open.shows, popup::Shows::Control { page: Some("wifi"), .. })
                    {
                        open.stale = true;
                        ui.dirty(Place::Popup(open.output));
                    }
                }
            }
            Message::Weather(report) => {
                if let Some(report) = report
                    && self.weather.as_ref() != Some(&report)
                {
                    self.weather = Some(report);
                    if let Some(open) = &mut self.popup
                        && open.panel.open
                        && matches!(open.shows, popup::Shows::Weather)
                    {
                        open.stale = true;
                        ui.dirty(Place::Popup(open.output));
                    }
                    self.changed(ui);
                }
            }
            Message::Airplane(airplane) => {
                if airplane != self.airplane {
                    let named = &self.config.bar.network.vpn;
                    let label = self.config.bar.network.label != crate::config::LabelMode::Never;
                    let seen = network::looks(&network::flying(&self.net, airplane), named, label)
                        != network::looks(&network::flying(&self.net, self.airplane), named, label);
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
            Message::Qalc(asked, answer) => {
                self.launcher.qalc_answered(asked, answer);
                if let Some(output) = self.launcher_on {
                    ui.dirty(Place::Launcher(output));
                }
            }
            Message::CurrencyRates(rates) => {
                self.launcher.set_rates(rates);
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
            Message::FilesFound(found) => {
                self.launcher.files_loaded(found);
                self.launcher_threads(ui);
                if let Some(output) = self.launcher_on {
                    ui.dirty(Place::Launcher(output));
                }
            }
            Message::WallThumb(path, thumb) => {
                self.launcher.set_wall_thumb(path, thumb);
                if let Some(output) = self.launcher_on {
                    ui.dirty(Place::Launcher(output));
                }
            }
            Message::PickedColor(rgb) => {
                let (hex, rgb_s, hsl_s) = launcher::format_color(rgb);
                ui.copy(hex.clone());
                self.launcher.recent_colors.retain(|c| *c != rgb);
                self.launcher.recent_colors.insert(0, rgb);
                self.launcher.recent_colors.truncate(8);
                let mut note = self.shot.note(
                    &format!("Color picked: {hex}"),
                    format!("{rgb_s} \u{b7} {hsl_s}"),
                    None,
                    None,
                );
                note.app = "Color".into();
                let most = self.config.notifications.history;
                self.notes.add(note.clone(), most);
                self.toast(ui, note);
                self.refresh_history(ui);
            }
            Message::RefreshSurfaces => {
                ui.refresh_surfaces();
                if let Some(output) = self.toasts_on {
                    ui.dirty(Place::Toasts(output));
                }
            }
            Message::ResizePopup(output, wanted) => {
                if let Some(open) = &mut self.popup
                    && open.output == output
                    && open.bounds != wanted
                {
                    let same_size = (open.bounds.w.max(1.0) as u32, open.bounds.h.max(1.0) as u32)
                        == (wanted.w.max(1.0) as u32, wanted.h.max(1.0) as u32);
                    open.bounds = wanted;
                    self.last_damage.remove(&Place::Popup(output));
                    ui.refresh_surfaces();
                    if same_size {
                        ui.dirty(Place::Popup(output));
                    }
                    ui.dirty(Place::Catcher(output, Catcher::Panel));
                }
            }
            Message::Niri(event) => {
                let window_moved = matches!(
                    event,
                    niri::Event::WindowClosed(_) | niri::Event::WindowOpenedOrChanged(_)
                );
                let before = self.niri.shown();
                let has_title = self.has_module(Module::Title);
                let before_title = has_title.then(|| title::active_title(&self.niri));
                let layouts = self.niri.layouts.clone();
                if self.niri.apply(event) {
                    self.refresh_ws_icons();
                    self.sync_game(ui);
                    if self.config.bar.auto_hide
                        && self.config.bar.auto_hide_mode != crate::config::AutoHideMode::Always
                    {
                        self.sync_auto_hide(ui);
                    }
                    if let Some(output) = self.launcher_on {
                        let windows = self.launcher_windows();
                        self.launcher.set_windows(windows);
                        ui.dirty(Place::Launcher(output));
                    }
                    let title_changed = has_title && before_title != Some(title::active_title(&self.niri));
                    let seen = self.niri.shown() != before || title_changed;
                    self.changed_if(ui, seen);
                    if window_moved {
                        self.nudge_blur(ui);
                    }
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

    fn outputs_changed(&mut self, ui: &mut Ui<Self>, outputs: &[Output]) {
        self.remember_screens(outputs);
        let live = |id: OutputId| outputs.iter().any(|output| output.id == id);
        self.surfaces.retain(|place, _| place.output().is_none_or(live));
        self.last_damage.retain(|place, _| place.output().is_none_or(live));
        self.wallpaper.retain(live);
        self.backdrop.retain(live);
        self.auto_hide_hover.retain(|id| live(*id));
        self.auto_hide_shown.retain(|id| live(*id));
        let dead_timers: Vec<OutputId> = self.auto_hide_timers.keys().copied().filter(|id| !live(*id)).collect();
        for id in dead_timers {
            if let Some(token) = self.auto_hide_timers.remove(&id) {
                ui.handle().remove(token);
            }
        }
        if self.tip.is_some_and(|id| !live(id)) {
            self.tip = None;
        }
        if self.menu_asked.as_ref().is_some_and(|(id, _)| !live(*id)) {
            self.menu_asked = None;
        }
        if self.popup.as_ref().is_some_and(|open| !live(open.output)) {
            if let Some(popup::Popup {
                shows: popup::Shows::Menu { address, .. },
                ..
            }) = &self.popup
                && !address.is_empty()
            {
                self.ask_tray(sni::Ask::MenuClose);
            }
            self.popup = None;
        }
        let fallback = self.focused_output();
        if self.toasts_on.is_some_and(|id| !live(id)) {
            self.toasts_on = (!self.toasts.is_empty()).then_some(fallback).flatten();
            if let Some(output) = self.toasts_on {
                ui.dirty(Place::Toasts(output));
            }
        }
        if self.osd_on.is_some_and(|id| !live(id)) {
            self.osd_on = fallback;
            if let Some(output) = self.osd_on {
                ui.dirty(Place::Osd(output));
            }
        }
        if self.launcher_on.is_some_and(|id| !live(id)) {
            self.launcher_on = self.launcher.panel.open.then_some(fallback).flatten();
            if let Some(output) = self.launcher_on {
                ui.dirty(Place::Launcher(output));
            }
        }
        if self.auth_on.is_some_and(|id| !live(id)) {
            self.auth_on = fallback;
            if let Some(output) = self.auth_on {
                ui.dirty(Place::Auth(output));
            }
        }
        if self.session_on.is_some_and(|id| !live(id)) {
            self.session_on = self.session.panel.open.then_some(fallback).flatten();
            if let Some(output) = self.session_on {
                ui.dirty(Place::Session(output));
            }
        }
        if control::showing_displays(self) {
            control::displays::refresh(self, ui);
        }
        ui.refresh_surfaces();
    }

    fn surfaces(&self, outputs: &[Output]) -> Vec<(Place, Spec)> {
        self.remember_screens(outputs);
        let bar = &self.config.bar;
        if self.hidden {
            return self.overlays(outputs);
        }
        if self.window {
            let size = if bar.position.is_vertical() {
                ((bar.height + 2.0 * bar.margin) as u32, 720)
            } else {
                (WINDOW_WIDTH, (bar.height + 2.0 * bar.margin) as u32)
            };
            let spec = WindowSpec {
                title: "yokoso bar".into(),
                app_id: "yokoso".into(),
                size,
            };
            return vec![(Place::Window, Spec::Window(spec))];
        }
        let margin = bar.margin.round() as i32;
        let thick = bar.height.round() as u32;
        let auto_thick = (bar.height + bar.margin).round() as u32;
        let edge = match bar.position {
            Edge::Top => Anchor::TOP,
            Edge::Bottom => Anchor::BOTTOM,
            Edge::Left => Anchor::LEFT,
            Edge::Right => Anchor::RIGHT,
        };
        let (anchor, margins, size, exclusive_zone) = if bar.position.is_vertical() {
            let anchor = edge | Anchor::TOP | Anchor::BOTTOM;
            if bar.auto_hide {
                (anchor, (margin, 0, margin, 0), (auto_thick, 0), 0)
            } else {
                let margins = match bar.position {
                    Edge::Left => (margin, 0, margin, margin),
                    _ => (margin, margin, margin, 0),
                };
                (anchor, margins, (thick, 0), thick as i32)
            }
        } else {
            let anchor = edge | Anchor::LEFT | Anchor::RIGHT;
            if bar.auto_hide {
                (anchor, (0, margin, 0, margin), (0, auto_thick), 0)
            } else {
                let margins = match bar.position {
                    Edge::Top => (margin, margin, 0, margin),
                    _ => (0, margin, margin, margin),
                };
                (anchor, margins, (0, thick), thick as i32)
            }
        };
        let mut all: Vec<(Place, Spec)> = chosen(outputs, &bar.screens)
            .into_iter()
            .map(|output| {
                let spec = LayerSpec {
                    output: output.id,
                    layer: Layer::Top,
                    anchor,
                    size,
                    margin: margins,
                    exclusive_zone,
                    keyboard: KeyboardInteractivity::None,
                    namespace: "yokoso-bar".into(),
                    through: false,
                };
                (Place::Screen(output.id), Spec::Layer(spec))
            })
            .collect();
        // An open panel: split into a fullscreen click-catcher (no blur, active
        // only while open) and a tight card surface so the compositor only blurs
        // the card area.
        if let Some(open) = &self.popup
            && outputs.iter().any(|output| output.id == open.output)
        {
            if open.panel.open {
                let catcher = LayerSpec {
                    output: open.output,
                    layer: Layer::Overlay,
                    anchor: Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
                    size: (0, 0),
                    margin: (0, 0, 0, 0),
                    exclusive_zone: -1,
                    keyboard: KeyboardInteractivity::None,
                    namespace: "yokoso-catcher".into(),
                    through: false,
                };
                all.push((Place::Catcher(open.output, Catcher::Panel), Spec::Layer(catcher)));
            }
            let b = open.bounds;
            let spec = LayerSpec {
                output: open.output,
                layer: Layer::Overlay,
                anchor: Anchor::TOP | Anchor::LEFT,
                size: (b.w.max(1.0) as u32, b.h.max(1.0) as u32),
                margin: (b.y as i32, 0, 0, b.x as i32),
                exclusive_zone: -1,
                keyboard: if open.panel.open {
                    KeyboardInteractivity::Exclusive
                } else {
                    KeyboardInteractivity::None
                },
                namespace: "yokoso-panel".into(),
                through: false,
            };
            all.push((Place::Popup(open.output), Spec::Layer(spec)));
        }
        // The launcher: fullscreen click-catcher (no blur, active only while
        // open) + tight card surface.
        if let Some(output) = self
            .launcher_on
            .filter(|id| outputs.iter().any(|output| output.id == *id))
        {
            if self.launcher.panel.open {
                let catcher = LayerSpec {
                    output,
                    layer: Layer::Overlay,
                    anchor: Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
                    size: (0, 0),
                    margin: (0, 0, 0, 0),
                    exclusive_zone: -1,
                    keyboard: KeyboardInteractivity::None,
                    namespace: "yokoso-catcher".into(),
                    through: false,
                };
                all.push((Place::Catcher(output, Catcher::Modal), Spec::Layer(catcher)));
            }
            let b = self.launcher_bounds(output);
            let spec = LayerSpec {
                output,
                layer: Layer::Overlay,
                anchor: Anchor::TOP | Anchor::LEFT,
                size: (b.w.max(1.0) as u32, b.h.max(1.0) as u32),
                margin: (b.y as i32, 0, 0, b.x as i32),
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
            let (tip_anchor, tip_size) = if bar.position.is_vertical() {
                (edge | Anchor::TOP | Anchor::BOTTOM, (TIP_WIDE as u32, 0))
            } else {
                (edge | Anchor::LEFT | Anchor::RIGHT, (0, TIP_TALL as u32))
            };
            let spec = LayerSpec {
                output,
                layer: Layer::Overlay,
                anchor: tip_anchor,
                size: tip_size,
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
        if let Place::Catcher(_, kind) = key {
            if matches!(input, Input::Press { .. }) {
                match kind {
                    Catcher::Panel => self.close(ui),
                    Catcher::Modal => self.launcher_close(ui),
                }
            }
            return;
        }
        if let Place::Launcher(output) = key {
            let bounds = self.launcher_bounds(output);
            let shifted = popup::shifted(input, -bounds.x, -bounds.y);
            self.launcher_input(ui, key, &shifted);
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
        if let Place::Screen(output) = key
            && self.config.bar.auto_hide
        {
            match input {
                Input::PointerEnter { .. } | Input::PointerMove { .. } => {
                    self.auto_hide_hover.insert(output);
                    if !self.auto_hide_shown.contains(&output) || self.auto_hide_timers.contains_key(&output) {
                        self.reveal_bar(ui, output, true);
                    }
                }
                Input::PointerLeave => {
                    self.auto_hide_hover.remove(&output);
                    self.schedule_auto_hide(ui, output);
                }
                _ => {}
            }
        }
        let has_hover_label = self.has_hover_label();
        let stale_gen = self.generation.wrapping_sub(1);
        let Some(surface) = self.surfaces.get_mut(&key) else {
            return;
        };
        let was_hovered = surface.tree.hovered;
        let response = surface.tree.input(input);
        if surface.tree.hovered != was_hovered && has_hover_label {
            surface.built = stale_gen;
            ui.dirty(key);
        }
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
            if self.config.bar.hover_switch
                && self.popup.is_some()
                && let Input::PointerEnter { x, y } | Input::PointerMove { x, y } = input
                && let Some((ox, oy)) = self.bar_surface_origin(output)
                && let Some(msg) = self.switch_to(output, ox + *x, oy + *y)
            {
                self.act(ui, key, &msg);
            }
        }
        // Scroll wheel on empty bar space: configurable per start/center/end third.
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
                let vertical = self.config.bar.position.is_vertical();
                let (pos, span) = self
                    .surfaces
                    .get(&key)
                    .and_then(|surface| surface.tree.nodes().first())
                    .map_or((0.0, 0.0), |node| {
                        if vertical {
                            (scroll.y, node.rect.h)
                        } else {
                            (scroll.x, node.rect.w)
                        }
                    });
                if span > 0.0 {
                    let action = if pos < span / 3.0 {
                        self.config.bar.wheel.left
                    } else if pos > span * 2.0 / 3.0 {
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
        // Right-click on the bar where no widget consumed it: module + bar settings menu.
        if let (
            Place::Screen(output),
            Input::Release {
                button: BTN_RIGHT,
                x,
                y,
            },
        ) = (key, input)
            && response.messages.is_empty()
        {
            self.bar_menu(ui, output, *x, *y);
        }
    }

    fn update(&mut self, key: Place, time: &FrameTime) -> bool {
        if let Place::Catcher(..) = key {
            return false;
        }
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
        let reveal_target = match key {
            Place::Screen(output) => Some(if self.bar_revealed(output) { 1.0 } else { 0.0 }),
            _ => None,
        };
        let Some(surface) = self.surfaces.get_mut(&key) else {
            return false;
        };
        let dt = time.dt as f32;
        let mut moving = surface.tree.update(dt, time.now, &self.theme);
        if let Some(target) = reveal_target {
            surface.reveal.to(target);
            moving |= surface.reveal.step(dt, &self.theme.motion.feel(Part::Panels));
        }
        if let Some(frame) = &mut surface.frame {
            let feel = self.theme.motion.feel(Part::Micro);
            for spring in frame {
                moving |= spring.step(dt, &feel);
            }
        }
        moving
    }

    fn layout(&mut self, key: Place, view: &View, text: &mut Text) {
        if let Place::Catcher(..) = key {
            return;
        }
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
        if let Place::Launcher(output) = key {
            let screen = self
                .screens
                .borrow()
                .get(&output)
                .map_or((view.width, view.height), |&(_, w, h)| (w, h));
            let full = View {
                width: screen.0,
                height: screen.1,
                scale: view.scale,
            };
            self.launcher.layout(&full, text, &self.theme);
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
        if let Place::Toasts(output) = key {
            use crate::config::Corner;
            self.toasts.left = matches!(self.config.notifications.position, Corner::TopLeft | Corner::BottomLeft);
            self.toasts.bottom = matches!(
                self.config.notifications.position,
                Corner::BottomLeft | Corner::BottomRight
            );
            let (notes, drafts, theme) = (&self.toast_notes, &self.drafts, &self.theme);
            self.toasts.layout(view, text, theme, |id| {
                let draft = drafts.get(&id).map_or("", String::as_str);
                notes.get(&id).map(|n| toasts::view(n, draft, theme))
            });
            let screen_h = self.screens.borrow().get(&output).map_or(view.height, |&(_, _, h)| h);
            let reserved_h = if self.config.bar.position.is_vertical() {
                0.0
            } else {
                self.config.bar.height
            };
            let max_h = (screen_h - reserved_h - self.config.bar.margin * 2.0).max(180.0) as u32;
            let wanted = (self.toasts.stack_height().ceil() as u32).clamp(120, max_h);
            let should_resize = wanted > self.toasts_height || (wanted < self.toasts_height && !self.toasts.moving());
            if should_resize {
                self.toasts_height = wanted;
                if let Some(sender) = &self.ui_sender {
                    let _ = sender.send(Message::RefreshSurfaces);
                }
            }
            return;
        }
        if let Place::Popup(output) = key {
            let screen = self
                .screens
                .borrow()
                .get(&output)
                .map_or((view.width, view.height), |&(_, w, h)| (w, h));
            let content = self
                .popup
                .as_ref()
                .filter(|open| open.stale)
                .map(|open| match &open.shows {
                    popup::Shows::Calendar { shown, selected } => calendar::view(
                        *shown,
                        clock::now().date_naive(),
                        *selected,
                        self.config.bar.clock.week_numbers,
                        (!self.config.bar.clock.calendars.is_empty()).then_some(&self.cal_events),
                        &self.cal_timer,
                        &self.theme,
                    ),
                    popup::Shows::Media => {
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
                    popup::Shows::History => {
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
                    popup::Shows::Units => units::view(
                        &self.units,
                        &self.unit_logs_open,
                        &self.unit_logs,
                        &self.unit_errors,
                        &self.theme,
                    ),
                    popup::Shows::System => system::view(&self.system, &self.theme),
                    popup::Shows::Weather => weather::view(
                        self.weather.as_ref(),
                        self.config.bar.weather.unit == crate::config::TempUnit::Fahrenheit,
                        self.config.weather_coords().is_some(),
                        &self.theme,
                    ),
                    popup::Shows::Control { page, .. } => control::view(self, *page),
                });
            if let Some(open) = &mut self.popup {
                if let Some(content) = content {
                    open.panel.set(content);
                    open.stale = false;
                    let edge = self.config.bar.position;
                    let max_h = if edge.is_vertical() {
                        (screen.1 - self.config.bar.margin * 2.0).max(80.0)
                    } else {
                        (screen.1 - self.config.bar.height - self.config.bar.margin * 3.0).max(80.0)
                    };
                    open.panel.fit_height(
                        max_h,
                        edge,
                        (self.config.bar.margin, screen.1 - self.config.bar.margin),
                        view.scale,
                        text,
                        &self.theme,
                    );
                    let wanted = popup::tight_box(open.button.union(&open.panel.target()), screen);
                    if wanted != open.bounds
                        && let Some(sender) = &self.ui_sender
                    {
                        let _ = sender.send(Message::ResizePopup(output, wanted));
                    }
                }
                let full = View {
                    width: screen.0,
                    height: screen.1,
                    scale: view.scale,
                };
                open.panel.layout(&full, text, &self.theme);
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
        let initial_reveal = match key {
            Place::Screen(output) if self.config.bar.auto_hide && !self.bar_revealed(output) => 0.0,
            _ => 1.0,
        };
        let surface = self.surfaces.entry(key).or_insert_with(|| Surface {
            reveal: Spring::new(initial_reveal),
            ..Surface::default()
        });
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
        if let Place::Catcher(..) = key {
            return;
        }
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
        if let Place::Launcher(output) = key {
            let bounds = self.launcher_bounds(output);
            frame.set_offset(-bounds.x, -bounds.y);
            self.launcher.render(frame, theme, self.panel_alpha());
            frame.set_offset(0.0, 0.0);
            return;
        }
        if let Place::Session(_) = key {
            self.session.render(frame, theme);
            return;
        }
        if let Place::Toasts(_) = key {
            self.toasts.render(frame, theme, self.toast_alpha());
            return;
        }
        if let Place::Osd(_) = key {
            self.osd.render(frame, theme, self.panel_alpha());
            return;
        }
        if let Place::Popup(_) = key {
            if let Some(open) = &self.popup {
                frame.set_offset(-open.bounds.x, -open.bounds.y);
                open.panel.render_with_opacity(frame, theme, self.panel_alpha());
                frame.set_offset(0.0, 0.0);
            }
            return;
        }
        if let Place::Tip(output) = key {
            // The bar's tooltips, from where the bar is to where the strip
            // is: its side margin across, its edge along.
            if let Some(surface) = self.surfaces.get(&Place::Screen(output)) {
                let bar = &self.config.bar;
                match bar.position {
                    Edge::Top => surface.tree.paint_tips(frame, theme, bar.margin, -bar.height),
                    Edge::Bottom => surface.tree.paint_tips(frame, theme, bar.margin, TIP_TALL),
                    Edge::Left => surface.tree.paint_tips_side(frame, theme, true, bar.margin),
                    Edge::Right => surface.tree.paint_tips_side(frame, theme, false, bar.margin),
                }
            }
            return;
        }
        let Some(surface) = self.surfaces.get(&key) else {
            return;
        };
        let reveal = match key {
            Place::Screen(_) if self.config.bar.auto_hide => surface.reveal.value.clamp(0.0, 1.0),
            _ => 1.0,
        };
        if reveal <= 0.001 {
            return;
        }
        let view = frame.view();
        let rect = self.rect(key, &view);
        if reveal < 0.999 {
            let travel = self.config.bar.height + self.config.bar.margin;
            let (dx, dy) = match self.config.bar.position {
                Edge::Top => (0.0, -(1.0 - reveal) * travel),
                Edge::Bottom => (0.0, (1.0 - reveal) * travel),
                Edge::Left => (-(1.0 - reveal) * travel, 0.0),
                Edge::Right => ((1.0 - reveal) * travel, 0.0),
            };
            frame.set_offset(dx, dy);
            frame.alpha(reveal);
        }
        let bg = theme.colors.surface_container.alpha(self.bar_alpha());
        for pill in self.bar_rects(key, rect) {
            frame.fill(pill, theme.sizes.radius.min(pill.h / 2.0).min(pill.w / 2.0), bg);
        }
        surface.tree.paint(frame, theme);
        if let Some(springs) = &surface.frame {
            let [x, y, w, h] = springs.map(|spring| spring.value);
            let at = Rect::new(x, y, w, h);
            let min_half = (h / 2.0).min(w / 2.0);
            match self.config.bar.workspaces.shape {
                crate::config::WorkspaceShape::Round => {
                    frame.ring(at, min_half.min(theme.sizes.radius), 1.5, theme.colors.primary);
                }
                crate::config::WorkspaceShape::Pill => {
                    frame.ring(at, min_half, 1.5, theme.colors.primary);
                }
                crate::config::WorkspaceShape::Bar => {
                    let line = match self.config.bar.position {
                        Edge::Left => {
                            let inset = 4.0f32.min(h * 0.25);
                            Rect::new(x, y + inset, 2.5, (h - 2.0 * inset).max(2.0))
                        }
                        Edge::Right => {
                            let inset = 4.0f32.min(h * 0.25);
                            Rect::new(x + w - 2.5, y + inset, 2.5, (h - 2.0 * inset).max(2.0))
                        }
                        Edge::Top | Edge::Bottom => {
                            let inset = 4.0f32.min(w * 0.25);
                            Rect::new(x + inset, y + h - 2.5, (w - 2.0 * inset).max(2.0), 2.5)
                        }
                    };
                    frame.fill(line, 1.25, theme.colors.primary);
                }
            }
        }
        if reveal < 0.999 {
            frame.set_offset(0.0, 0.0);
            frame.alpha(1.0);
        }
    }

    fn damage(&mut self, key: Place) -> Option<Vec<Rect>> {
        match key {
            Place::Wallpaper(output) => self.wallpaper.damage(output),
            Place::Backdrop(output) => self.backdrop.damage(output),
            Place::Popup(_) => {
                let open = self.popup.as_ref()?;
                let shape = open.panel.shape();
                let pad = popup::SHADOW_PAD;
                let cur = Rect::new(
                    (shape.x - open.bounds.x - pad).max(0.0),
                    (shape.y - open.bounds.y - pad).max(0.0),
                    shape.w + 2.0 * pad,
                    shape.h + 2.0 * pad,
                );
                let dirty = self.last_damage.insert(key, cur).map_or(cur, |prev| prev.union(&cur));
                Some(vec![dirty])
            }
            Place::Launcher(output) => {
                let bounds = self.launcher_bounds(output);
                let shape = self.launcher.panel.shape();
                let pad = popup::SHADOW_PAD;
                let cur = Rect::new(
                    (shape.x - bounds.x - pad).max(0.0),
                    (shape.y - bounds.y - pad).max(0.0),
                    shape.w + 2.0 * pad,
                    shape.h + 2.0 * pad,
                );
                let dirty = self.last_damage.insert(key, cur).map_or(cur, |prev| prev.union(&cur));
                Some(vec![dirty])
            }
            _ => None,
        }
    }

    fn opaque_region(&self, key: Place) -> Option<Vec<Rect>> {
        let Place::Screen(output) = key else {
            return None;
        };
        if self.bar_alpha() < 0.999 {
            return None;
        }
        let surface = self.surfaces.get(&key)?;
        if self.config.bar.auto_hide && (!self.bar_revealed(output) || surface.reveal.value < 0.999) {
            return None;
        }
        let bar_rect = self.bar_local_rect(output)?;
        let mut out = Vec::new();
        for pill in self.bar_rects(key, bar_rect) {
            let r = self.theme.sizes.radius.min(pill.h / 2.0).min(pill.w / 2.0).ceil();
            if pill.w > 2.0 * r {
                out.push(Rect::new(pill.x + r, pill.y, pill.w - 2.0 * r, pill.h));
            }
            if pill.h > 2.0 * r {
                out.push(Rect::new(pill.x, pill.y + r, pill.w, pill.h - 2.0 * r));
            }
        }
        (!out.is_empty()).then_some(out)
    }

    fn input_region(&self, key: Place) -> Option<Vec<Rect>> {
        match key {
            Place::Toasts(_) => Some(self.toasts.rects()),
            Place::Catcher(output, Catcher::Panel) => {
                let (_, width, height) = self.screens.borrow().get(&output).cloned()?;
                let hole = self.popup.as_ref().map_or(Rect::default(), |open| open.bounds);
                let band = match self.bar_on_screen(output) {
                    Some(bar) if self.bar_revealed(output) => match self.config.bar.position {
                        Edge::Top => Rect::new(0.0, bar.bottom(), width, (height - bar.bottom()).max(0.0)),
                        Edge::Bottom => Rect::new(0.0, 0.0, width, bar.y.max(0.0)),
                        Edge::Left => Rect::new(bar.right(), 0.0, (width - bar.right()).max(0.0), height),
                        Edge::Right => Rect::new(0.0, 0.0, bar.x.max(0.0), height),
                    },
                    _ => Rect::new(0.0, 0.0, width, height),
                };
                Some(popup::outside_rects(band, hole))
            }
            Place::Catcher(output, Catcher::Modal) => {
                let (_, width, height) = self.screens.borrow().get(&output).cloned()?;
                let hole = self.launcher_bounds(output);
                Some(popup::outside_rects(Rect::new(0.0, 0.0, width, height), hole))
            }
            Place::Screen(output) if self.config.bar.auto_hide && !self.bar_revealed(output) => {
                let (width, height) = self
                    .screens
                    .borrow()
                    .get(&output)
                    .map_or((10_000.0, 10_000.0), |(_, w, h)| (*w, *h));
                let strip = self.config.bar.height + self.config.bar.margin;
                let trigger = match self.config.bar.position {
                    Edge::Top => Rect::new(0.0, 0.0, width, 2.0),
                    Edge::Bottom => Rect::new(0.0, (strip - 2.0).max(0.0), width, 2.0),
                    Edge::Left => Rect::new(0.0, 0.0, 2.0, height),
                    Edge::Right => Rect::new((strip - 2.0).max(0.0), 0.0, 2.0, height),
                };
                Some(vec![trigger])
            }
            _ => None,
        }
    }

    fn blur_region(&self, key: Place) -> Blur {
        // Opaque glass and game mode turn blur off. A whole bar is rounded by
        // a niri rule, so it has to send an empty region to cancel that rule.
        // The other surfaces only blur when they send a region.
        let blocked = self.theme.opacity >= 0.999 || self.blur_suppressed();
        if blocked {
            return if matches!(key, Place::Screen(_)) && self.config.bar_blur_radius().is_some() {
                Blur::Off
            } else {
                Blur::Rule
            };
        }
        let radius = self.theme.sizes.radius;
        match key {
            Place::Screen(output) => {
                if !self.config.look.bar_blur || self.config.bar_blur_radius().is_some() {
                    return Blur::Rule;
                }
                let Some(surface) = self.surfaces.get(&key) else {
                    return Blur::Rule;
                };
                if self.config.bar.auto_hide && (!self.bar_revealed(output) || surface.reveal.value < 0.99) {
                    return Blur::Rule;
                }
                let Some(bar_rect) = self.bar_local_rect(output) else {
                    return Blur::Rule;
                };
                let pills: Vec<(Rect, f32)> = self
                    .bar_rects(key, bar_rect)
                    .into_iter()
                    .map(|pill| (pill, radius.min(pill.h / 2.0).min(pill.w / 2.0)))
                    .collect();
                if pills.is_empty() {
                    Blur::Rule
                } else {
                    Blur::Region(pills)
                }
            }
            // The panel surface stays the box the card travels through, shadow
            // included. Resizing it to the card when the spring stops moves
            // the layer and the picture jumps. The blur is a region of the card
            // only while it is open. Closing clears it at once: an empty region,
            // not dropping the protocol object, so niri does not keep the last
            // blur until the layer goes away a second later.
            Place::Popup(_) => {
                if !self.config.look.blur {
                    return Blur::Rule;
                }
                let Some(open) = self.popup.as_ref() else {
                    return Blur::Rule;
                };
                if !open.panel.open {
                    return if open.panel.visible() { Blur::Off } else { Blur::Rule };
                }
                let shape = open.panel.shape();
                let local = Rect::new(shape.x - open.bounds.x, shape.y - open.bounds.y, shape.w, shape.h);
                if local.w >= 4.0 && local.h >= 4.0 {
                    Blur::Region(vec![(local, radius)])
                } else {
                    Blur::Rule
                }
            }
            Place::Launcher(output) => {
                if !self.config.look.blur {
                    return Blur::Rule;
                }
                if !self.launcher.panel.open {
                    return if self.launcher.panel.visible() {
                        Blur::Off
                    } else {
                        Blur::Rule
                    };
                }
                let bounds = self.launcher_bounds(output);
                let shape = self.launcher.panel.shape();
                let local = Rect::new(shape.x - bounds.x, shape.y - bounds.y, shape.w, shape.h);
                if local.w >= 4.0 && local.h >= 4.0 {
                    Blur::Region(vec![(local, radius)])
                } else {
                    Blur::Rule
                }
            }
            Place::Toasts(_) => {
                if !self.config.look.toast_blur {
                    return Blur::Rule;
                }
                if self.toasts.moving() {
                    return Blur::Off;
                }
                let rects: Vec<(Rect, f32)> = self.toasts.rects().into_iter().map(|r| (r, radius)).collect();
                if rects.is_empty() {
                    Blur::Rule
                } else {
                    Blur::Region(rects)
                }
            }
            Place::Osd(_) => {
                if !self.config.look.blur || self.osd_on.is_none() {
                    return Blur::Rule;
                }
                if !self.osd.settled() {
                    return Blur::Off;
                }
                Blur::Region(vec![(
                    Rect::new(osd::PAD, osd::PAD, osd::WIDTH, osd::HEIGHT),
                    osd::HEIGHT / 2.0,
                )])
            }
            _ => Blur::Rule,
        }
    }

    fn wake(&self, key: Place) -> Option<Duration> {
        if let Place::Catcher(..) = key {
            return None;
        }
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
        assert_eq!(
            names(chosen(&outputs, &["*".into()])),
            ["HDMI-A-1", "eDP-1"],
            "wildcard matches every connected output"
        );
        assert_eq!(
            names(chosen(&outputs, &["DP-9".into()])),
            ["eDP-1"],
            "falls back to primary output when configured screens are disconnected"
        );
    }
}
