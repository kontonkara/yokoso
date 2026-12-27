//! The lock screen: `yokoso lock`, a process of its own, so the lock
//! outlives the shell and the shell the lock. It asks the compositor to
//! lock the session, covers every output, takes the password and asks PAM
//! on a thread of its own; it unlocks on PAM's yes and on nothing else.
//! Should it die, the compositor keeps the session locked, and starting it
//! again takes the lock over.

use std::{cell::Cell, collections::HashMap, rc::Rc, sync::mpsc, time::Duration};

use serde_json::{Value, json};
use yokoso_ui::{
    Color, Rect,
    app::{Frame, FrameTime, Output, OutputId, Shell, Spec, Ui, View},
    calloop::timer::{TimeoutAction, Timer},
    image::Image,
    input::{Input, Key, KeyState, Keysym},
    lock::LockEvent,
    motion::Mode,
    picture::Picture,
    text::{Paragraph, Style, Text},
    theme::Theme,
};

use crate::{
    bar::{clock, keyboard},
    config::{self, Config},
    face, files, niri,
    pam::{self, Outcome, Secret},
    upower::{Charge, Power},
};

/// The socket it answers on: asked whether one is there, and by tests.
pub const SOCKET: &str = "yokoso-lock";

/// The most a password is long, in bytes: its buffer never grows, so no
/// copy of it is left behind unwiped.
const LONGEST: usize = 1024;
/// The avatar, field, submit button and dots.
const AVATAR: f32 = 96.0;
const FIELD: (f32, f32) = (340.0, 50.0);
const SUBMIT: f32 = 36.0;
const DOT: f32 = 9.0;
const DOT_GAP: f32 = 8.0;
/// Staggered entrance (4 * 70ms + 450ms), curtain fade-in, backdrop fade-in,
/// unlock outro, max wait for backdrop before revealing, dot pop, and shake.
const INTRO_FOR: f64 = 0.73;
const CURTAIN_FOR: f64 = 0.40;
const BACKDROP_FOR: f64 = 0.30;
const OUTRO_FOR: f64 = 0.28;
const ART_WAIT: f64 = 0.25;
const DOT_POP: f64 = 0.16;
const SHAKE: f32 = 14.0;
const SHAKE_FOR: f64 = 0.45;
/// The evdev code of U: Ctrl+U empties the field.
const KEY_U: u32 = 22;

/// How it ended, for the process to say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum End {
    /// Not by the lock: the loop stopped for another reason.
    #[default]
    Other,
    Unlocked,
    /// The compositor would not lock.
    Denied,
    /// The compositor took the lock away.
    Lost,
}

/// Starts `yokoso lock` as a process of its own, in a scope of its own: the
/// lock outlives the shell that asked for it.
pub fn spawn() -> Result<(), String> {
    let own = std::env::current_exe().map_err(|error| format!("yokoso has no path of its own: {error}"))?;
    let app = crate::apps::App {
        id: "yokoso-lock".into(),
        exec: vec![own.to_string_lossy().into_owned(), "lock".into()],
        ..Default::default()
    };
    crate::launch::start(&app, None, &[], None)
}

/// What its services send it.
pub enum Message {
    Pam(Outcome),
    Fingerprint(crate::fprint::Said),
    Power(Power),
    Niri(niri::Event),
    Media(Vec<crate::mpris::Playing>),
    Backdrop(Option<Picture>),
    Avatar(Option<Picture>),
}

/// Its surfaces: one on every output.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Place(pub OutputId);

/// Where the password stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Idle,
    /// PAM is asked.
    Checking,
    Wrong,
    /// PAM could not say: its words.
    Error(String),
}

impl State {
    fn word(&self) -> &'static str {
        match self {
            State::Idle => "idle",
            State::Checking => "checking",
            State::Wrong => "wrong",
            State::Error(_) => "error",
        }
    }
}

/// The password being typed, and how its tries went.
pub struct Entry {
    typed: String,
    pub state: State,
    /// Tries that failed since it locked.
    pub failed: u32,
    pub caps_lock: bool,
}

impl Default for Entry {
    fn default() -> Self {
        Self {
            typed: String::with_capacity(LONGEST + 8),
            state: State::Idle,
            failed: 0,
            caps_lock: false,
        }
    }
}

impl Entry {
    /// Characters typed so far.
    pub fn len(&self) -> usize {
        self.typed.chars().count()
    }

    fn clear(&mut self) {
        pam::wipe_text(&mut self.typed);
        self.typed = String::with_capacity(LONGEST + 8);
    }

    /// Takes what is typed for PAM, if idle/wrong and non-empty.
    pub fn submit(&mut self) -> Option<Secret> {
        if self.state != State::Checking && !self.typed.is_empty() {
            self.state = State::Checking;
            let password = Secret::take(&mut self.typed);
            self.typed = String::with_capacity(LONGEST + 8);
            return Some(password);
        }
        None
    }

    /// The typed password when explicitly revealed by the user.
    fn revealed(&self) -> &str {
        &self.typed
    }

    /// A key: what it does to what is typed. Return gives the password to
    /// check, and leaves the field empty.
    pub fn key(&mut self, key: &Key) -> Option<Secret> {
        self.caps_lock = key.mods.caps_lock;
        if key.state == KeyState::Released {
            return None;
        }
        match key.keysym {
            Keysym::Escape => self.clear(),
            Keysym::BackSpace if key.mods.ctrl => self.clear(),
            Keysym::BackSpace => {
                self.typed.pop();
            }
            Keysym::Return | Keysym::KP_Enter => {
                // One at a time; a held Return asks nothing.
                if key.state == KeyState::Pressed && self.state != State::Checking && !self.typed.is_empty() {
                    self.state = State::Checking;
                    let password = Secret::take(&mut self.typed);
                    self.typed = String::with_capacity(LONGEST + 8);
                    return Some(password);
                }
            }
            _ if key.mods.ctrl && key.code == KEY_U => self.clear(),
            _ if key.mods.ctrl || key.mods.alt || key.mods.logo => {}
            _ => {
                for typed in key.text.iter().flat_map(|text| text.chars()) {
                    if !typed.is_control() && self.typed.len() + typed.len_utf8() <= LONGEST {
                        self.typed.push(typed);
                    }
                }
            }
        }
        None
    }

    /// PAM's answer to the password given. True when it opens: only for a
    /// yes to a question that was asked.
    pub fn answered(&mut self, outcome: Outcome) -> bool {
        if self.state != State::Checking {
            return false;
        }
        match outcome {
            Outcome::Ok => {
                self.state = State::Idle;
                self.clear();
                true
            }
            Outcome::Wrong => {
                self.failed += 1;
                self.state = State::Wrong;
                false
            }
            Outcome::Error(said) => {
                self.failed += 1;
                self.state = State::Error(said);
                false
            }
        }
    }

    /// What is said under the field.
    pub fn says(&self) -> Option<String> {
        let tries = match self.failed {
            0 => None,
            1 => Some("1 failed try".to_owned()),
            many => Some(format!("{many} failed tries")),
        };
        let said = match &self.state {
            State::Idle => return tries,
            State::Checking => return Some("Checking\u{2026}".into()),
            State::Wrong => "Wrong password".to_owned(),
            State::Error(said) => said.clone(),
        };
        Some(match tries {
            Some(tries) => format!("{said} \u{b7} {tries}"),
            None => said,
        })
    }
}

impl Drop for Entry {
    fn drop(&mut self) {
        pam::wipe_text(&mut self.typed);
    }
}

/// The texts of one surface, laid out at its scale.
#[derive(Default)]
struct Laid {
    scale: f32,
    lines: HashMap<&'static str, (String, Paragraph)>,
}

pub struct Lock {
    config: Config,
    theme: Theme,
    entry: Entry,
    /// Passwords go to PAM's thread by it; None when the thread never
    /// started, and then nothing unlocks.
    passwords: Option<mpsc::Sender<Secret>>,
    /// Why PAM cannot be asked, if it can't.
    broken: Option<String>,
    power: Power,
    niri: niri::State,
    /// The compositor said the session is locked.
    locked: bool,
    /// How it ended, read by the process once the loop is done.
    end: Rc<Cell<End>>,
    /// The surface with the keyboard: the one with the field.
    input: Option<Place>,
    places: Vec<Place>,
    views: HashMap<Place, View>,
    laid: HashMap<Place, Laid>,
    /// The time and the date it says now.
    says: (String, String),
    /// Who is locked out, their host, and their avatar/initials.
    user: String,
    host: Option<String>,
    initials: String,
    avatar: Option<Picture>,
    /// Blurred wallpaper behind the lock screen, when configured, and its fade-in.
    backdrop: Option<Image>,
    backdrop_ready: bool,
    backdrop_from: Option<f64>,
    backdrop_alpha: f32,
    /// Staggered entrance progress (0..=1), start time, and black curtain fade-in.
    locked_at: Option<f64>,
    intro_from: Option<f64>,
    intro: f32,
    curtain: f32,
    /// Unlock outro progress (0..=1): elements rise and fade before `ui.unlock()`.
    unlocking: bool,
    outro_from: Option<f64>,
    outro: f32,
    /// When each currently typed dot appeared, for pop-in scale.
    dot_times: Vec<f64>,
    now: f64,
    /// A shake asked for, and when it started.
    shake_due: bool,
    shake_from: Option<f64>,
    shake: f32,
    /// Password reveal toggle and clickable field controls.
    reveal: bool,
    eye_rect: Cell<Option<Rect>>,
    submit_rect: Cell<Option<Rect>>,
    /// Active MPRIS track and controls when `lock.show_media` is enabled.
    media: Option<crate::mpris::Playing>,
    media_asks: Option<async_channel::Sender<crate::mpris::Ask>>,
    media_prev_rect: Cell<Option<Rect>>,
    media_play_rect: Cell<Option<Rect>>,
    media_next_rect: Cell<Option<Rect>>,
    /// Optional `fprintd` fingerprint verifier handle and UI state.
    fprint: Option<crate::fprint::Guard>,
    fp_ready: bool,
    fp_status: Option<(String, bool)>,
    /// Screen reader tree. Absent when the accessibility bus cannot start.
    a11y: Option<crate::a11y::Bridge>,
}

impl Lock {
    pub fn new(config: Config, end: Rc<Cell<End>>) -> Self {
        let theme = config.theme();
        let user = std::env::var("USER")
            .ok()
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| "User".into());
        let initials = face::initials(&user);
        let off = theme.motion.mode == Mode::Off;
        let intro = if off { 1.0 } else { 0.0 };
        let curtain = if off { 0.0 } else { 1.0 };
        let has_wall = !config.wallpaper.path.is_empty();
        Self {
            config,
            theme,
            entry: Entry::default(),
            passwords: None,
            broken: None,
            power: Power::Unknown,
            niri: niri::State::default(),
            locked: false,
            end,
            input: None,
            places: Vec::new(),
            views: HashMap::new(),
            laid: HashMap::new(),
            says: Default::default(),
            host: face::hostname(),
            user,
            initials,
            avatar: None,
            backdrop: None,
            backdrop_ready: !has_wall,
            backdrop_from: None,
            backdrop_alpha: if off { 1.0 } else { 0.0 },
            locked_at: None,
            intro_from: None,
            intro,
            curtain,
            unlocking: false,
            outro_from: None,
            outro: 0.0,
            dot_times: Vec::new(),
            now: 0.0,
            shake_due: false,
            shake_from: None,
            shake: 0.0,
            reveal: false,
            eye_rect: Cell::new(None),
            submit_rect: Cell::new(None),
            media: None,
            media_asks: None,
            media_prev_rect: Cell::new(None),
            media_play_rect: Cell::new(None),
            media_next_rect: Cell::new(None),
            fprint: None,
            fp_ready: false,
            fp_status: None,
            a11y: None,
        }
    }

    /// Starts what it listens to: PAM's thread, the battery, the layout, and
    /// background loading of avatar + blurred wallpaper.
    /// The lock is asked for first: an error where the compositor has no
    /// way to lock.
    pub fn start(ui: &mut Ui<Self>, lock: &mut Self) -> Result<(), String> {
        ui.lock()?;
        let sender = ui.sender();
        match pam::checker(&lock.config.lock.pam_service, move |outcome| {
            sender.send(Message::Pam(outcome)).is_ok()
        }) {
            Ok(passwords) => lock.passwords = Some(passwords),
            Err(error) => {
                tracing::error!(%error, "PAM cannot be asked: it stays locked");
                lock.broken = Some(error);
            }
        }
        if lock.config.lock.show_battery {
            let sender = ui.sender();
            crate::upower::listen(move |power| sender.send(Message::Power(power)).is_ok());
        }
        if lock.config.lock.show_media {
            let sender = ui.sender();
            lock.media_asks = Some(crate::mpris::listen(move |players| {
                sender.send(Message::Media(players)).is_ok()
            }));
        }
        if lock.config.lock.fingerprint {
            let sender = ui.sender();
            lock.fprint = crate::fprint::start(lock.user.clone(), move |said| {
                sender.send(Message::Fingerprint(said)).is_ok()
            });
        }
        let sender = ui.sender();
        niri::listen(move |event| sender.send(Message::Niri(event)).is_ok());
        // Load avatar and blurred wallpaper off the main thread so locking is instant.
        let user = lock.user.clone();
        let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
        let wall = (!lock.config.wallpaper.path.is_empty())
            .then(|| files::root(&lock.config.wallpaper.path))
            .or_else(|| face::user_backdrop(&user));
        lock.backdrop_ready = wall.is_none();
        let ground = lock.theme.colors.surface_container_lowest;
        let sender = ui.sender();
        let _ = std::thread::Builder::new().name("lock-art".into()).spawn(move || {
            if let Some(path) = wall {
                // Heavily blurred, so 640x360 is visually identical and 4x faster.
                let bg = face::backdrop(&path, (640, 360), ground);
                let _ = sender.send(Message::Backdrop(bg));
            }
            let av = face::avatar(&user, home.as_deref());
            let _ = sender.send(Message::Avatar(av));
        });
        lock.a11y = crate::a11y::Bridge::start(lock.a11y_snap());
        Ok(())
    }

    fn a11y_snap(&self) -> crate::a11y::Snap {
        crate::a11y::Snap {
            user: self.user.clone(),
            typed: self.entry.len(),
            checking: matches!(self.entry.state, State::Checking),
            status: self.status(),
        }
    }

    fn publish_a11y(&mut self) {
        let snap = self.a11y_snap();
        if let Some(bridge) = &mut self.a11y {
            bridge.publish(snap);
        }
    }

    /// The clock as it is written here: the bar's, unless the lock has its
    /// own; the date always under it.
    fn clock(&self) -> config::Clock {
        let (bar, own) = (&self.config.bar.clock, &self.config.lock);
        let or = |own: &String, bar: &String| if own.is_empty() { bar.clone() } else { own.clone() };
        config::Clock {
            format: or(&own.clock_format, &bar.format),
            seconds: own.clock_format.is_empty() && bar.seconds,
            date: true,
            date_format: or(&own.date_format, &bar.date_format),
            week_numbers: bar.week_numbers,
            calendars: Vec::new(),
        }
    }

    /// The place with the field: where the keyboard is, else the first.
    fn field_on(&self) -> Option<Place> {
        self.input
            .filter(|place| self.places.contains(place))
            .or(self.places.first().copied())
    }

    /// Prunes disconnected outputs and tracks newly added ones so the password
    /// field never stays bound to a removed output across suspend or hotplug.
    pub(crate) fn sync_outputs(&mut self, outputs: &[Output]) -> bool {
        let before_field = self.field_on();
        let before_len = self.places.len();
        let live: Vec<Place> = outputs.iter().map(|output| Place(output.id)).collect();
        self.places.retain(|place| live.contains(place));
        for place in &live {
            if !self.places.contains(place) {
                self.places.push(*place);
            }
        }
        self.views.retain(|place, _| live.contains(place));
        self.laid.retain(|place, _| live.contains(place));
        if self.input.is_some_and(|place| !live.contains(&place)) {
            self.input = None;
        }
        self.field_on() != before_field || self.places.len() != before_len
    }

    /// The layout's short name, where there is more than one.
    fn layout_name(&self) -> Option<String> {
        let layouts = &self.niri.layouts;
        if layouts.names.len() < 2 {
            return None;
        }
        layouts.names.get(layouts.current_idx).map(|name| keyboard::short(name))
    }

    /// The battery's charge, where it is shown and there is one.
    fn battery(&self) -> Option<String> {
        let Power::Battery(battery) = self.power else {
            return None;
        };
        if !self.config.lock.show_battery {
            return None;
        }
        let charging = match battery.charge {
            Charge::Charging => ", charging",
            Charge::Full | Charge::Holding => ", plugged in",
            _ => "",
        };
        Some(format!("Battery {:.0}%{charging}", battery.percentage))
    }

    /// The line under the field.
    fn status(&self) -> Option<String> {
        if let Some(broken) = &self.broken {
            return Some(broken.clone());
        }
        let caps = self.entry.caps_lock.then(|| "Caps Lock is on".to_owned());
        let main = self
            .entry
            .says()
            .or_else(|| self.fp_status.as_ref().map(|(msg, _)| msg.clone()))
            .or_else(|| self.fp_ready.then(|| "Touch fingerprint sensor".to_owned()));
        match (main, caps) {
            (Some(said), Some(caps)) => Some(format!("{said} \u{b7} {caps}")),
            (said, caps) => said.or(caps),
        }
    }

    fn begin_unlock(&mut self, ui: &mut Ui<Self>) {
        if self.unlocking {
            return;
        }
        self.fprint = None;
        self.fp_ready = false;
        self.entry.clear();
        if self.theme.motion.mode == Mode::Off {
            ui.unlock();
            return;
        }
        self.unlocking = true;
        self.outro_from = None;
        self.outro = 0.0;
        let delay = Duration::from_secs_f64(OUTRO_FOR / f64::from(self.theme.motion.speed.max(0.1)));
        let _ = ui.handle().insert_source(Timer::from_duration(delay), |_, _, app| {
            app.ui.unlock();
            TimeoutAction::Drop
        });
        ui.dirty_all();
    }

    /// For `yokoso msg`-like questions on its socket: what it shows, never
    /// what was typed.
    fn dump(&self, ui: &Ui<Self>) -> Value {
        let surfaces: Vec<Value> = ui
            .surface_info()
            .iter()
            .map(|surface| {
                json!({
                    "key": surface.key,
                    "size": [surface.size.0, surface.size.1],
                    "frames": surface.frames,
                    "moving": surface.moving,
                })
            })
            .collect();
        json!({
            "locked": self.locked,
            "state": self.entry.state.word(),
            "typed": self.entry.len(),
            "failed": self.entry.failed,
            "caps_lock": self.entry.caps_lock,
            "fingerprint": self.fp_ready,
            "says": self.status(),
            "time": self.says.0,
            "date": self.says.1,
            "layout": self.layout_name(),
            "battery": self.battery(),
            "media": self.media.as_ref().map(|m| json!({
                "title": m.title,
                "artist": m.artist,
                "playing": m.playing,
            })),
            "input": self.field_on().map(|place| format!("{place:?}")),
            "shaking": self.shake_due || self.shake_from.is_some(),
            "surfaces": surfaces,
        })
    }
}

impl Shell for Lock {
    type Key = Place;
    type Message = Message;

    fn surfaces(&self, outputs: &[Output]) -> Vec<(Place, Spec)> {
        outputs
            .iter()
            .map(|output| (Place(output.id), Spec::Lock(output.id)))
            .collect()
    }

    fn outputs_changed(&mut self, ui: &mut Ui<Self>, outputs: &[Output]) {
        if self.sync_outputs(outputs) {
            ui.dirty_all();
        }
    }

    fn message(&mut self, ui: &mut Ui<Self>, message: Message) {
        match message {
            Message::Pam(outcome) => {
                if self.entry.answered(outcome) {
                    tracing::info!("unlocked");
                    self.begin_unlock(ui);
                    return;
                }
                if matches!(self.entry.state, State::Wrong | State::Error(_)) {
                    tracing::warn!(failed = self.entry.failed, "a password refused");
                    self.shake_due = self.theme.motion.mode == Mode::Normal;
                }
                ui.dirty_all();
            }
            Message::Fingerprint(said) => {
                match said {
                    crate::fprint::Said::Ready => {
                        self.fp_ready = true;
                        self.fp_status = None;
                    }
                    crate::fprint::Said::Matched => {
                        tracing::info!("unlocked via fingerprint");
                        self.begin_unlock(ui);
                        return;
                    }
                    crate::fprint::Said::Retry { message, wrong } => {
                        self.fp_status = Some((message, wrong));
                        if wrong {
                            self.shake_due = self.theme.motion.mode == Mode::Normal;
                        }
                    }
                    crate::fprint::Said::Unavailable(reason) => {
                        self.fp_ready = false;
                        self.fprint = None;
                        if let Some(msg) = reason {
                            self.fp_status = Some((msg, true));
                        }
                    }
                }
                ui.dirty_all();
            }
            Message::Power(power) => {
                let before = self.battery();
                self.power = power;
                if self.battery() != before {
                    ui.dirty_all();
                }
            }
            Message::Niri(event) => {
                let before = self.layout_name();
                self.niri.apply(event);
                if self.layout_name() != before {
                    ui.dirty_all();
                }
            }
            Message::Media(players) => {
                let next = players.into_iter().find(|p| p.playing || !p.title.is_empty());
                let changed = match (&self.media, &next) {
                    (Some(a), Some(b)) => {
                        a.name != b.name || a.title != b.title || a.artist != b.artist || a.playing != b.playing
                    }
                    (None, None) => false,
                    _ => true,
                };
                self.media = next;
                if changed {
                    ui.dirty_all();
                }
            }
            Message::Avatar(avatar) => {
                if avatar.is_some() {
                    self.avatar = avatar;
                    ui.dirty_all();
                }
            }
            Message::Backdrop(Some(pic)) => {
                self.backdrop_ready = true;
                match ui.image(&pic) {
                    Ok(image) => {
                        self.backdrop = Some(image);
                        // If the backdrop arrived before the curtain started
                        // lifting, show it at full opacity so there is no
                        // black -> solid -> wallpaper double-fade.
                        if self.intro_from.is_none() {
                            self.backdrop_alpha = 1.0;
                        }
                        ui.dirty_all();
                    }
                    Err(error) => tracing::warn!(%error, "lock backdrop not uploaded"),
                }
            }
            Message::Backdrop(None) => {
                self.backdrop_ready = true;
                ui.dirty_all();
            }
        }
    }

    fn lock_event(&mut self, ui: &mut Ui<Self>, event: LockEvent) {
        match event {
            LockEvent::Locked => {
                tracing::info!("locked");
                self.locked = true;
                // Said to logind, for the sleep held back to go, and only now.
                crate::logind::locked_hint(true);
                ui.dirty_all();
            }
            LockEvent::Denied => {
                self.fprint = None;
                crate::logind::locked_hint(false);
                self.end.set(End::Denied);
                ui.quit();
            }
            LockEvent::Lost => {
                self.fprint = None;
                crate::logind::locked_hint(false);
                self.end.set(End::Lost);
                ui.quit();
            }
            // Heard by the compositor: only now may it go.
            LockEvent::Unlocked => {
                self.fprint = None;
                crate::logind::locked_hint(false);
                self.end.set(End::Unlocked);
                ui.quit();
            }
        }
    }

    fn input(&mut self, ui: &mut Ui<Self>, key: Place, input: &Input) {
        match input {
            Input::KeyboardEnter => {
                if self.input != Some(key) {
                    self.input = Some(key);
                    ui.dirty_all();
                }
            }
            Input::Press { .. } if Some(key) != self.field_on() && !self.unlocking => {
                self.input = Some(key);
                ui.dirty_all();
            }
            Input::Press { button: 0x110, x, y } if Some(key) == self.field_on() && !self.unlocking => {
                if self.eye_rect.get().is_some_and(|r| r.contains(*x, *y)) {
                    self.reveal = !self.reveal;
                    ui.dirty_all();
                } else if self.submit_rect.get().is_some_and(|r| r.contains(*x, *y))
                    && let Some(password) = self.entry.submit()
                {
                    self.reveal = false;
                    self.dot_times.clear();
                    let sent = self.passwords.as_ref().is_some_and(|to| to.send(password).is_ok());
                    if !sent {
                        self.entry
                            .answered(Outcome::Error("The password cannot be checked".into()));
                    }
                    ui.dirty_all();
                } else if let (Some(media), Some(asks)) = (&self.media, &self.media_asks) {
                    if self.media_prev_rect.get().is_some_and(|r| r.contains(*x, *y)) {
                        let _ = asks.try_send(crate::mpris::Ask::Previous(media.name.clone()));
                    } else if self.media_play_rect.get().is_some_and(|r| r.contains(*x, *y)) {
                        let _ = asks.try_send(crate::mpris::Ask::PlayPause(media.name.clone()));
                    } else if self.media_next_rect.get().is_some_and(|r| r.contains(*x, *y)) {
                        let _ = asks.try_send(crate::mpris::Ask::Next(media.name.clone()));
                    }
                }
            }
            Input::Key(pressed) => {
                if self.unlocking {
                    return;
                }
                if pressed.state != KeyState::Released {
                    self.fp_status = None;
                }
                let before = (self.entry.len(), self.entry.state.clone(), self.entry.caps_lock);
                if let Some(password) = self.entry.key(pressed) {
                    self.reveal = false;
                    let sent = self.passwords.as_ref().is_some_and(|to| to.send(password).is_ok());
                    if !sent {
                        // No thread to ask: a no, as any failure is.
                        self.entry
                            .answered(Outcome::Error("The password cannot be checked".into()));
                    }
                }
                let len = self.entry.len();
                if len == 0 {
                    self.reveal = false;
                }
                if len > self.dot_times.len() {
                    let now = self.now;
                    self.dot_times.resize(len, now);
                } else {
                    self.dot_times.truncate(len);
                }
                if before != (len, self.entry.state.clone(), self.entry.caps_lock) {
                    ui.dirty_all();
                }
            }
            _ => {}
        }
    }

    fn update(&mut self, key: Place, time: &FrameTime) -> bool {
        self.now = time.now;
        let (said, date) = clock::says(&clock::now(), &self.clock());
        self.says = (said, date.unwrap_or_default());
        let speed = f64::from(self.theme.motion.speed.max(0.1));
        let mut moving = false;
        // Hold the black curtain briefly until the blurred backdrop is ready
        // (capped at ART_WAIT), so the wallpaper never flickers in mid-fade.
        if self.locked && (self.intro < 1.0 || self.curtain > 0.0) {
            let locked_at = *self.locked_at.get_or_insert(time.now);
            if self.backdrop_ready || (time.now - locked_at) >= ART_WAIT {
                let from = *self.intro_from.get_or_insert(time.now);
                let elapsed = (time.now - from) * speed;
                let at = (elapsed / INTRO_FOR).clamp(0.0, 1.0);
                self.intro = at as f32;
                let ct = (elapsed / CURTAIN_FOR).clamp(0.0, 1.0) as f32;
                self.curtain = (1.0 - ct) * (1.0 - ct);
                moving |= at < 1.0 || ct < 1.0;
            } else {
                moving = true;
            }
        }
        if self.unlocking && self.outro < 1.0 {
            let from = *self.outro_from.get_or_insert(time.now);
            let at = ((time.now - from) * speed / OUTRO_FOR).clamp(0.0, 1.0);
            self.outro = at as f32;
            moving |= at < 1.0;
        }
        if self.backdrop.is_some() && self.backdrop_alpha < 1.0 {
            let from = *self.backdrop_from.get_or_insert(time.now);
            let at = ((time.now - from) * speed / BACKDROP_FOR).clamp(0.0, 1.0);
            self.backdrop_alpha = face::ease_out(at as f32);
            moving |= at < 1.0;
        }
        if Some(key) != self.field_on() {
            return moving;
        }
        if std::mem::take(&mut self.shake_due) {
            self.shake_from = Some(time.now);
        }
        if let Some(from) = self.shake_from {
            let at = (time.now - from) * speed / SHAKE_FOR;
            if at >= 1.0 {
                self.shake_from = None;
                self.shake = 0.0;
            } else {
                // Three swings, dying away.
                self.shake = SHAKE * ((at * 3.0 * std::f64::consts::TAU).sin() * (1.0 - at)) as f32;
                moving = true;
            }
        }
        if self.theme.motion.mode != Mode::Off
            && (matches!(self.entry.state, State::Checking)
                || self.dot_times.last().is_some_and(|&t| (time.now - t) * speed < DOT_POP))
        {
            moving = true;
        }
        moving
    }

    fn layout(&mut self, key: Place, view: &View, text: &mut Text) {
        self.views.insert(key, *view);
        if !self.places.contains(&key) {
            self.places.push(key);
        }
        let field = Some(key) == self.field_on();
        let empty = match self.entry.state {
            State::Checking => "Checking\u{2026}",
            _ => "Password",
        };
        let pct = match self.power {
            Power::Battery(battery) if self.config.lock.show_battery => Some(format!("{:.0}%", battery.percentage)),
            _ => None,
        };
        let revealed = (field && self.reveal && self.entry.len() > 0).then(|| self.entry.revealed().to_owned());
        let media_title = (field && self.config.lock.show_media)
            .then(|| self.media.as_ref().map(|m| m.title.clone()).filter(|s| !s.is_empty()))
            .flatten();
        let media_artist = (field && self.config.lock.show_media)
            .then(|| self.media.as_ref().map(|m| m.artist.clone()).filter(|s| !s.is_empty()))
            .flatten();
        let wanted = [
            ("time", Some(self.says.0.clone()), 120.0, 300.0, None),
            ("date", Some(self.says.1.to_uppercase()), 15.0, 500.0, None),
            ("user", field.then(|| self.user.clone()), 20.0, 600.0, None),
            ("initials", field.then(|| self.initials.clone()), 32.0, 600.0, None),
            ("empty", field.then(|| empty.to_owned()), 16.0, 400.0, None),
            ("revealed", revealed, 16.0, 400.0, None),
            ("status", self.status().filter(|_| field), 14.0, 400.0, None),
            ("layout", self.layout_name().filter(|_| field), 13.0, 600.0, None),
            ("battery", pct, 13.0, 500.0, None),
            ("host", self.host.clone(), 13.0, 500.0, None),
            ("media-title", media_title, 13.5, 600.0, Some(200.0)),
            ("media-artist", media_artist, 12.0, 400.0, Some(200.0)),
        ];
        self.publish_a11y();
        let laid = self.laid.entry(key).or_default();
        if laid.scale != view.scale {
            laid.lines.clear();
            laid.scale = view.scale;
        }
        for (name, says, size, weight, max_w) in wanted {
            let Some(says) = says else {
                laid.lines.remove(name);
                continue;
            };
            if laid.lines.get(name).is_some_and(|(old, _)| *old == says) {
                continue;
            }
            let style = Style {
                size,
                weight,
                tabular: matches!(name, "time" | "battery"),
                ..Style::default()
            };
            let width = Some(max_w.unwrap_or_else(|| (view.width - 48.0).max(0.0)));
            let paragraph = text.layout(&says, &style, view.scale, width, true);
            laid.lines.insert(name, (says, paragraph));
        }
    }

    fn render(&self, key: Place, frame: &mut Frame) {
        let view = frame.view();
        let colors = &self.theme.colors;
        // Never see-through: what is under it must not show.
        let ground = Color([
            colors.surface_container_lowest.0[0],
            colors.surface_container_lowest.0[1],
            colors.surface_container_lowest.0[2],
            1.0,
        ]);
        let full = Rect::new(0.0, 0.0, view.width, view.height);
        frame.fill(full, 0.0, ground);
        if let Some(backdrop) = &self.backdrop {
            frame.alpha(self.backdrop_alpha);
            frame.image(backdrop, full, 0.0);
            frame.alpha(1.0);
            frame.fill(full, 0.0, ground.alpha(0.45 * self.backdrop_alpha));
        }
        let Some(laid) = self.laid.get(&key) else {
            if self.curtain > 0.001 {
                frame.fill(full, 0.0, Color([0.0, 0.0, 0.0, self.curtain]));
            }
            return;
        };
        let line = |name: &str| laid.lines.get(name).map(|(_, paragraph)| paragraph);
        let centered = |paragraph: &Paragraph| ((view.width - paragraph.width()) / 2.0).round();

        // Staggered entrance matching yokoso-qml: 70ms step, 450ms cubic ease-out, 16px lift.
        // On unlock (`outro`), every part rises 24px and fades out smoothly.
        let step = (0.07 / INTRO_FOR) as f32;
        let span = (0.45 / INTRO_FOR) as f32;
        let out_t = self.outro.clamp(0.0, 1.0);
        let out_e = out_t * out_t * (3.0 - 2.0 * out_t);
        let out_fade = 1.0 - out_e;
        let out_lift = -24.0 * out_e;
        let part = |delay: f32| {
            let (a, lift) = face::part(self.intro, delay, span, 16.0);
            (a * out_fade, lift + out_lift)
        };
        let (clock_a, clock_lift) = part(0.0);
        let (av_a, av_lift) = part(step);
        let (user_a, user_lift) = part(2.0 * step);
        let (field_a, field_lift) = part(3.0 * step);

        let status = line("status");
        let user_line = line("user");
        let user_h = user_line.map_or(24.0, |p| p.height());
        let status_h = status.map_or(0.0, |p| p.height() + 12.0);
        let form_h = AVATAR + 14.0 + user_h + 18.0 + FIELD.1 + status_h;
        let form_top = ((view.height - form_h) / 2.0 + 40.0)
            .round()
            .min(view.height - form_h - 48.0);

        let time_line = line("time");
        let date_line = line("date");
        let clock_h = time_line.map_or(0.0, |p| p.height()) + date_line.map_or(0.0, |p| p.height() + 2.0);
        let mut cy_clock = (form_top - clock_h - 72.0).max(48.0).round() + clock_lift;
        if let Some(time) = time_line {
            frame.text(time, centered(time), cy_clock, colors.on_surface.alpha(clock_a));
            cy_clock += time.height() + 2.0;
        }
        if let Some(date) = date_line {
            frame.text(date, centered(date), cy_clock, colors.on_surface_variant.alpha(clock_a));
        }

        // Top-right status: hostname, charging bolt, battery gauge, and percentage.
        let top = 24.0 + clock_lift;
        let mut rx = view.width - 28.0;
        let mut row_h = line("host").map_or(16.0, Paragraph::height);
        if let (Some(battery_line), Power::Battery(bat)) = (line("battery"), self.power) {
            row_h = row_h.max(battery_line.height());
            let plugged = matches!(bat.charge, Charge::Charging | Charge::Full | Charge::Holding);
            let tint = if bat.percentage <= 15.0 && !plugged {
                colors.error
            } else {
                colors.on_surface_variant
            }
            .alpha(clock_a);
            rx -= battery_line.width();
            frame.text(battery_line, rx, top + (row_h - battery_line.height()) / 2.0, tint);
            let gauge_w = 26.0;
            let gauge_h = 13.0;
            rx -= gauge_w + 6.0;
            face::paint_battery(
                frame,
                Rect::new(rx, top + (row_h - gauge_h) / 2.0, gauge_w, gauge_h),
                (bat.percentage / 100.0) as f32,
                tint,
            );
            if plugged {
                rx -= 14.0 + 4.0;
                frame.icon("bolt", Rect::new(rx, top + (row_h - 14.0) / 2.0, 14.0, 14.0), tint);
            }
            rx -= 18.0;
        }
        if let Some(host) = line("host") {
            rx -= host.width();
            frame.text(
                host,
                rx,
                top + (row_h - host.height()) / 2.0,
                colors.on_surface_variant.alpha(clock_a),
            );
        }

        if Some(key) == self.field_on() {
            let refused = matches!(self.entry.state, State::Wrong | State::Error(_)) || self.broken.is_some();
            let checking = matches!(self.entry.state, State::Checking);
            let typed = self.entry.len();

            // Circular avatar or initials badge.
            let av = Rect::new(
                ((view.width - AVATAR) / 2.0).round(),
                form_top + av_lift,
                AVATAR,
                AVATAR,
            );
            if let Some(pic) = &self.avatar {
                frame.alpha(av_a);
                frame.picture(pic, av);
                frame.alpha(1.0);
            } else {
                frame.fill(av, AVATAR / 2.0, colors.primary_container.alpha(av_a));
                if let Some(init) = line("initials") {
                    frame.text(
                        init,
                        av.x + ((av.w - init.width()) / 2.0).round(),
                        av.y + ((av.h - init.height()) / 2.0).round(),
                        colors.on_primary_container.alpha(av_a),
                    );
                }
            }
            let av_ring = if refused {
                colors.error.alpha(av_a)
            } else if checking {
                colors.primary.alpha(av_a)
            } else {
                colors.on_surface.alpha(0.22 * av_a)
            };
            frame.ring(av, AVATAR / 2.0, if refused || checking { 2.0 } else { 1.5 }, av_ring);

            let user_y = form_top + AVATAR + 14.0 + user_lift;
            if let Some(user) = user_line {
                frame.text(user, centered(user), user_y, colors.on_surface.alpha(user_a));
            }

            let field_y = form_top + AVATAR + 14.0 + user_h + 18.0 + field_lift;
            let field = Rect::new(
                ((view.width - FIELD.0) / 2.0).round() + self.shake,
                field_y,
                FIELD.0,
                FIELD.1,
            );
            frame.fill(
                field,
                field.h / 2.0,
                colors.surface_container_high.alpha(0.75 * field_a),
            );
            let edge = if refused {
                colors.error.alpha(field_a)
            } else if checking {
                colors.primary.alpha(field_a)
            } else if typed > 0 {
                colors.primary.alpha(0.9 * field_a)
            } else {
                colors.primary.alpha(0.4 * field_a)
            };
            frame.ring(field, field.h / 2.0, 2.0, edge);

            // Right-end circular submit button.
            let btn = Rect::new(
                field.right() - 7.0 - SUBMIT,
                field.y + (field.h - SUBMIT) / 2.0,
                SUBMIT,
                SUBMIT,
            );
            self.submit_rect.set(Some(btn));
            let active = typed > 0 || checking;
            let btn_bg = if active {
                colors.primary.alpha(0.88 * field_a)
            } else {
                colors.on_surface.alpha(0.10 * field_a)
            };
            let btn_fg = if active {
                colors.on_primary.alpha(field_a)
            } else {
                colors.on_surface_variant.alpha(field_a)
            };
            frame.fill(btn, SUBMIT / 2.0, btn_bg);
            let arrow_s = 18.0;
            frame.icon(
                "arrow-right",
                Rect::new(
                    btn.x + (btn.w - arrow_s) / 2.0,
                    btn.y + (btn.h - arrow_s) / 2.0,
                    arrow_s,
                    arrow_s,
                ),
                btn_fg,
            );

            // Eye toggle to reveal/hide the typed password, just left of submit.
            let eye_box = 28.0;
            let eye = Rect::new(
                btn.x - 4.0 - eye_box,
                field.y + (field.h - eye_box) / 2.0,
                eye_box,
                eye_box,
            );
            self.eye_rect.set(Some(eye));
            let eye_s = 18.0;
            frame.icon(
                if self.reveal { "eye-off" } else { "eye" },
                Rect::new(
                    eye.x + (eye.w - eye_s) / 2.0,
                    eye.y + (eye.h - eye_s) / 2.0,
                    eye_s,
                    eye_s,
                ),
                colors
                    .on_surface_variant
                    .alpha((if self.reveal { 0.95 } else { 0.65 }) * field_a),
            );

            let layout = line("layout");
            let right_edge = if let Some(layout) = layout {
                let lx = eye.x - 8.0 - layout.width();
                frame.text(
                    layout,
                    lx,
                    field.y + (field.h - layout.height()) / 2.0,
                    colors.on_surface_variant.alpha(field_a),
                );
                lx - 10.0
            } else {
                eye.x - 8.0
            };
            let left_x = field.x + 22.0;
            let room = (right_edge - left_x).max(0.0);

            if typed == 0 {
                if let Some(empty) = line("empty") {
                    frame.text(
                        empty,
                        left_x,
                        field.y + (field.h - empty.height()) / 2.0,
                        colors.on_surface_variant.alpha(0.75 * field_a),
                    );
                }
            } else if self.reveal
                && let Some(shown) = line("revealed")
            {
                let clip = frame.clip_within(Rect::new(left_x, field.y, room, field.h));
                let tx = if shown.width() > room {
                    left_x + room - shown.width()
                } else {
                    left_x
                };
                frame.text(
                    shown,
                    tx,
                    field.y + (field.h - shown.height()) / 2.0,
                    colors.on_surface.alpha(field_a),
                );
                frame.clip(clip);
            } else {
                // Left-aligned dots; newly typed dots pop in, checking pulses in a wave.
                let fit = ((room + DOT_GAP) / (DOT + DOT_GAP)).floor().max(1.0) as usize;
                let shown = typed.min(fit);
                let mut x = left_x;
                let speed = f64::from(self.theme.motion.speed.max(0.1));
                let animate = self.theme.motion.mode != Mode::Off;
                for i in 0..shown {
                    let pop = if animate {
                        self.dot_times
                            .get(i)
                            .map_or(1.0, |&t| face::ease_out(((self.now - t) * speed / DOT_POP) as f32))
                    } else {
                        1.0
                    };
                    let (scale, alpha) = if checking && animate {
                        let wave = ((self.now * 6.0 - i as f64 * 0.45).sin() as f32) * 0.5 + 0.5;
                        (0.78 + 0.28 * wave, 0.5 + 0.5 * wave)
                    } else {
                        (0.35 + 0.65 * pop, 1.0)
                    };
                    let d = DOT * scale;
                    let dot = Rect::new(x + (DOT - d) / 2.0, field.y + (field.h - d) / 2.0, d, d);
                    frame.fill(dot, d / 2.0, colors.on_surface.alpha(field_a * alpha));
                    x += DOT + DOT_GAP;
                }
            }
            if let Some(status) = status {
                let fp_err = self.entry.says().is_none() && self.fp_status.as_ref().is_some_and(|(_, wrong)| *wrong);
                let color = if refused || fp_err {
                    colors.error
                } else {
                    colors.on_surface_variant
                };
                if self.fp_ready {
                    let icon_s = 16.0;
                    let gap = 6.0;
                    let total_w = icon_s + gap + status.width();
                    let sx = ((view.width - total_w) / 2.0).round();
                    let sy = field.bottom() + 12.0;
                    let icon_tint = if refused || fp_err {
                        colors.error
                    } else {
                        colors.primary
                    };
                    frame.icon(
                        "fingerprint",
                        Rect::new(sx, sy + (status.height() - icon_s) / 2.0, icon_s, icon_s),
                        icon_tint.alpha(field_a),
                    );
                    frame.text(status, sx + icon_s + gap, sy, color.alpha(field_a));
                } else {
                    frame.text(status, centered(status), field.bottom() + 12.0, color.alpha(field_a));
                }
            }

            if self.config.lock.show_media
                && let Some(media) = &self.media
                && let Some(title_p) = line("media-title")
            {
                let card_w = FIELD.0;
                let card_h = 56.0;
                let card_y = (field.bottom() + 46.0).min(view.height - card_h - 28.0);
                let card = Rect::new(((view.width - card_w) / 2.0).round(), card_y, card_w, card_h);
                frame.fill(card, 16.0, colors.surface_container_high.alpha(0.72 * field_a));
                frame.ring(card, 16.0, 1.0, colors.outline_variant.alpha(0.5 * field_a));

                let btn_s = 30.0;
                let icon_s = 16.0;
                let next_r = Rect::new(
                    card.right() - 10.0 - btn_s,
                    card.y + (card_h - btn_s) / 2.0,
                    btn_s,
                    btn_s,
                );
                let play_r = Rect::new(next_r.x - 4.0 - btn_s, next_r.y, btn_s, btn_s);
                let prev_r = Rect::new(play_r.x - 4.0 - btn_s, play_r.y, btn_s, btn_s);
                self.media_prev_rect.set(Some(prev_r));
                self.media_play_rect.set(Some(play_r));
                self.media_next_rect.set(Some(next_r));

                let icon_box =
                    |r: Rect| Rect::new(r.x + (r.w - icon_s) / 2.0, r.y + (r.h - icon_s) / 2.0, icon_s, icon_s);
                frame.icon("skip-back", icon_box(prev_r), colors.on_surface_variant.alpha(field_a));
                frame.fill(play_r, btn_s / 2.0, colors.primary_container.alpha(0.85 * field_a));
                frame.icon(
                    if media.playing { "pause" } else { "play" },
                    icon_box(play_r),
                    colors.on_primary_container.alpha(field_a),
                );
                frame.icon(
                    "skip-forward",
                    icon_box(next_r),
                    colors.on_surface_variant.alpha(field_a),
                );

                let text_x = card.x + 16.0;
                let text_w = (prev_r.x - text_x - 8.0).max(0.0);
                let clip = frame.clip_within(Rect::new(text_x, card.y, text_w, card.h));
                if let Some(artist_p) = line("media-artist") {
                    let block_h = title_p.height() + 2.0 + artist_p.height();
                    let ty = card.y + ((card_h - block_h) / 2.0).round();
                    frame.text(title_p, text_x, ty, colors.on_surface.alpha(field_a));
                    frame.text(
                        artist_p,
                        text_x,
                        ty + title_p.height() + 2.0,
                        colors.on_surface_variant.alpha(0.85 * field_a),
                    );
                } else {
                    let ty = card.y + ((card_h - title_p.height()) / 2.0).round();
                    frame.text(title_p, text_x, ty, colors.on_surface.alpha(field_a));
                }
                frame.clip(clip);
            } else {
                self.media_prev_rect.set(None);
                self.media_play_rect.set(None);
                self.media_next_rect.set(None);
            }
        }

        // Smooth fade-in from black when locking, and soft fade-out on unlock.
        let veil = self.curtain.max(out_e * out_e);
        if veil > 0.001 {
            frame.fill(full, 0.0, Color([0.0, 0.0, 0.0, veil]));
        }
    }

    fn wake(&self, _key: Place) -> Option<Duration> {
        Some(clock::next_change(&clock::now(), &self.clock()))
    }
}

impl crate::ipc::Answer for Lock {
    /// Questions only: nothing asked here unlocks, or ever will.
    fn answer(&mut self, ui: &mut Ui<Self>, words: &[String]) -> Result<Value, String> {
        match words.first().map(String::as_str) {
            Some("ping") => Ok(json!("pong")),
            Some("dump") => Ok(self.dump(ui)),
            Some(other) => Err(format!("the lock screen answers ping and dump, not {other}")),
            None => Err("no command".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yokoso_ui::input::Mods;

    fn key(keysym: Keysym, text: Option<&str>) -> Key {
        Key {
            keysym,
            code: 0,
            text: text.map(str::to_owned),
            state: KeyState::Pressed,
            mods: Mods::default(),
        }
    }

    fn typed(entry: &mut Entry, text: &str) {
        for letter in text.chars() {
            assert!(entry.key(&key(Keysym::a, Some(&letter.to_string()))).is_none());
        }
    }

    #[test]
    fn return_gives_the_password_and_empties_the_field() {
        let mut entry = Entry::default();
        // Nothing typed: nothing to ask.
        assert!(entry.key(&key(Keysym::Return, Some("\r"))).is_none());
        assert_eq!(entry.state, State::Idle);
        typed(&mut entry, "zyxw");
        assert_eq!(entry.len(), 4);
        assert!(entry.key(&key(Keysym::Return, Some("\r"))).is_some());
        assert_eq!((entry.len(), entry.state.clone()), (0, State::Checking));
        // While PAM is asked, what is typed waits, and Return asks nothing.
        typed(&mut entry, "ab");
        assert!(entry.key(&key(Keysym::Return, Some("\r"))).is_none());
        assert_eq!(entry.len(), 2);
    }

    #[test]
    fn only_a_yes_to_what_was_asked_opens() {
        let mut entry = Entry::default();
        // A yes nobody asked for is no yes.
        assert!(!entry.answered(Outcome::Ok));
        typed(&mut entry, "zyxw");
        entry.key(&key(Keysym::Return, None));
        assert!(!entry.answered(Outcome::Wrong));
        assert_eq!((entry.state.clone(), entry.failed), (State::Wrong, 1));
        assert_eq!(entry.says().as_deref(), Some("Wrong password \u{b7} 1 failed try"));
        assert!(!entry.answered(Outcome::Ok));
        typed(&mut entry, "zyxw");
        entry.key(&key(Keysym::Return, None));
        assert!(!entry.answered(Outcome::Error("PAM is away".into())));
        assert_eq!(entry.failed, 2);
        assert_eq!(entry.says().as_deref(), Some("PAM is away \u{b7} 2 failed tries"));
        typed(&mut entry, "zyxw");
        entry.key(&key(Keysym::Return, None));
        assert_eq!(entry.says().as_deref(), Some("Checking\u{2026}"));
        assert!(entry.answered(Outcome::Ok));
    }

    #[test]
    fn escape_and_backspace_take_back_what_was_typed() {
        let mut entry = Entry::default();
        typed(&mut entry, "zyxw");
        entry.key(&key(Keysym::BackSpace, Some("\u{8}")));
        assert_eq!(entry.len(), 3);
        entry.key(&key(Keysym::Escape, Some("\u{1b}")));
        assert_eq!(entry.len(), 0);
        typed(&mut entry, "zyxw");
        let mut all = key(Keysym::u, Some("\u{15}"));
        all.mods.ctrl = true;
        all.code = KEY_U;
        entry.key(&all);
        assert_eq!(entry.len(), 0);
        // Keys that type nothing, and shortcuts, add nothing.
        entry.key(&key(Keysym::Shift_L, None));
        let mut shortcut = key(Keysym::c, Some("c"));
        shortcut.mods.alt = true;
        entry.key(&shortcut);
        assert_eq!(entry.len(), 0);
    }

    #[test]
    fn caps_lock_is_known_from_any_key_and_a_password_has_an_end() {
        let mut entry = Entry::default();
        let mut shift = key(Keysym::Caps_Lock, None);
        shift.mods.caps_lock = true;
        entry.key(&shift);
        assert!(entry.caps_lock);
        typed(&mut entry, &"z".repeat(LONGEST + 50));
        assert_eq!(entry.len(), LONGEST);
    }

    #[test]
    fn output_hotplug_prunes_dead_outputs_and_moves_password_field() {
        let out = |id: u32, name: &str| Output {
            id: OutputId::for_tests(id),
            name: name.into(),
            description: String::new(),
            size: (1920, 1080),
        };
        let mut lock = Lock::new(Config::default(), Rc::new(Cell::new(End::default())));
        let first = out(1, "eDP-1");
        let second = out(2, "DP-1");
        let third = out(3, "eDP-1");
        assert!(lock.sync_outputs(&[first.clone(), second.clone()]));
        lock.input = Some(Place(first.id));
        lock.laid.insert(Place(first.id), Laid::default());
        assert_eq!(lock.field_on(), Some(Place(first.id)));

        // Simulate suspend/resume replacing eDP-1 (id 1 -> id 3) and dropping DP-1.
        assert!(lock.sync_outputs(std::slice::from_ref(&third)));
        assert_eq!(lock.places, vec![Place(third.id)]);
        assert!(!lock.laid.contains_key(&Place(first.id)));
        assert_eq!(lock.input, None);
        assert_eq!(lock.field_on(), Some(Place(third.id)));
    }
}
