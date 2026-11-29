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
/// The card, avatar, field and dots.
const CARD_W: f32 = 360.0;
const CARD_PAD: f32 = 24.0;
const AVATAR: f32 = 76.0;
const FIELD: (f32, f32) = (312.0, 48.0);
const DOT: f32 = 10.0;
const DOT_GAP: f32 = 8.0;
/// Entrance duration, dot pop duration, and wrong-password shake.
const INTRO_FOR: f64 = 0.42;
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
    Power(Power),
    Niri(niri::Event),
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
    /// Who is locked out, and their avatar/initials.
    user: String,
    initials: String,
    avatar: Option<Picture>,
    /// Blurred wallpaper behind the lock card, when configured.
    backdrop: Option<Picture>,
    /// Staggered entrance progress (0..=1) and start time.
    intro_from: Option<f64>,
    intro: f32,
    /// When each currently typed dot appeared, for pop-in scale.
    dot_times: Vec<f64>,
    now: f64,
    /// A shake asked for, and when it started.
    shake_due: bool,
    shake_from: Option<f64>,
    shake: f32,
}

impl Lock {
    pub fn new(config: Config, end: Rc<Cell<End>>) -> Self {
        let theme = config.theme();
        let user = std::env::var("USER")
            .ok()
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| "User".into());
        let initials = face::initials(&user);
        let intro = if theme.motion.mode == Mode::Off { 1.0 } else { 0.0 };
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
            user,
            initials,
            avatar: None,
            backdrop: None,
            intro_from: None,
            intro,
            dot_times: Vec::new(),
            now: 0.0,
            shake_due: false,
            shake_from: None,
            shake: 0.0,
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
        let sender = ui.sender();
        niri::listen(move |event| sender.send(Message::Niri(event)).is_ok());
        // Load avatar and blurred wallpaper off the main thread so locking is instant.
        let user = lock.user.clone();
        let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
        let wall = (!lock.config.wallpaper.path.is_empty()).then(|| files::root(&lock.config.wallpaper.path));
        let ground = lock.theme.colors.surface_container_lowest;
        let sender = ui.sender();
        let _ = std::thread::Builder::new().name("lock-art".into()).spawn(move || {
            let av = face::avatar(&user, home.as_deref());
            let _ = sender.send(Message::Avatar(av));
            if let Some(path) = wall {
                let bg = face::backdrop(&path, (1280, 720), ground);
                let _ = sender.send(Message::Backdrop(bg));
            }
        });
        Ok(())
    }

    /// The clock as it is written here: the bar's, unless the lock has its
    /// own; the date always under it.
    fn clock(&self) -> config::Clock {
        let (bar, own) = (&self.config.bar.clock, &self.config.lock);
        let or = |own: &String, bar: &String| if own.is_empty() { bar.clone() } else { own.clone() };
        config::Clock {
            format: or(&own.clock_format, &bar.format),
            date: true,
            date_format: or(&own.date_format, &bar.date_format),
        }
    }

    /// The place with the field: where the keyboard is, else the first.
    fn field_on(&self) -> Option<Place> {
        self.input
            .filter(|place| self.places.contains(place))
            .or(self.places.first().copied())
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
        match (self.entry.says(), caps) {
            (Some(said), Some(caps)) => Some(format!("{said} \u{b7} {caps}")),
            (said, caps) => said.or(caps),
        }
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
            "says": self.status(),
            "time": self.says.0,
            "date": self.says.1,
            "layout": self.layout_name(),
            "battery": self.battery(),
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

    fn message(&mut self, ui: &mut Ui<Self>, message: Message) {
        match message {
            Message::Pam(outcome) => {
                if self.entry.answered(outcome) {
                    tracing::info!("unlocked");
                    ui.unlock();
                    return;
                }
                if matches!(self.entry.state, State::Wrong | State::Error(_)) {
                    tracing::warn!(failed = self.entry.failed, "a password refused");
                    self.shake_due = self.theme.motion.mode == Mode::Normal;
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
            Message::Avatar(avatar) => {
                if avatar.is_some() {
                    self.avatar = avatar;
                    ui.dirty_all();
                }
            }
            Message::Backdrop(backdrop) => {
                if backdrop.is_some() {
                    self.backdrop = backdrop;
                    ui.dirty_all();
                }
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
                crate::logind::locked_hint(false);
                self.end.set(End::Denied);
                ui.quit();
            }
            LockEvent::Lost => {
                crate::logind::locked_hint(false);
                self.end.set(End::Lost);
                ui.quit();
            }
            // Heard by the compositor: only now may it go.
            LockEvent::Unlocked => {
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
            Input::Key(pressed) => {
                let before = (self.entry.len(), self.entry.state.clone(), self.entry.caps_lock);
                if let Some(password) = self.entry.key(pressed) {
                    let sent = self.passwords.as_ref().is_some_and(|to| to.send(password).is_ok());
                    if !sent {
                        // No thread to ask: a no, as any failure is.
                        self.entry
                            .answered(Outcome::Error("The password cannot be checked".into()));
                    }
                }
                let len = self.entry.len();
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
        if self.intro < 1.0 {
            let from = *self.intro_from.get_or_insert(time.now);
            let at = ((time.now - from) * speed / INTRO_FOR).clamp(0.0, 1.0);
            self.intro = at as f32;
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
        let wanted: [(&'static str, Option<String>, f32, f32); 8] = [
            ("time", Some(self.says.0.clone()), 108.0, 300.0),
            ("date", Some(self.says.1.clone()), 21.0, 400.0),
            ("user", field.then(|| self.user.clone()), 19.0, 600.0),
            ("initials", field.then(|| self.initials.clone()), 28.0, 600.0),
            ("empty", field.then(|| empty.to_owned()), 15.0, 400.0),
            ("status", self.status().filter(|_| field), 14.0, 400.0),
            ("layout", self.layout_name().filter(|_| field), 13.0, 600.0),
            ("battery", self.battery(), 13.0, 500.0),
        ];
        let laid = self.laid.entry(key).or_default();
        if laid.scale != view.scale {
            laid.lines.clear();
            laid.scale = view.scale;
        }
        for (name, says, size, weight) in wanted {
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
                tabular: name == "time",
                ..Style::default()
            };
            let width = Some((view.width - 48.0).max(0.0));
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
            frame.picture(backdrop, full);
            frame.fill(full, 0.0, ground.alpha(0.45));
        }
        let Some(laid) = self.laid.get(&key) else {
            return;
        };
        let line = |name: &str| laid.lines.get(name).map(|(_, paragraph)| paragraph);
        let centered = |paragraph: &Paragraph| ((view.width - paragraph.width()) / 2.0).round();

        // Staggered entrance: clock first, then the login card, then corner status.
        let (clock_a, clock_lift) = face::part(self.intro, 0.0, 0.65, 18.0);
        let (card_a, card_lift) = face::part(self.intro, 0.14, 0.78, 22.0);
        let (bat_a, _) = face::part(self.intro, 0.25, 0.75, 0.0);

        let mut y = (view.height * 0.16).round() + clock_lift;
        if let Some(time) = line("time") {
            frame.text(time, centered(time), y, colors.on_surface.alpha(clock_a));
            y += time.height() + 4.0;
        }
        if let Some(date) = line("date") {
            frame.text(date, centered(date), y, colors.on_surface_variant.alpha(clock_a));
        }
        if let Some(battery) = line("battery") {
            let bw = battery.width() + 24.0;
            let bh = battery.height() + 12.0;
            let pill = Rect::new(view.width - bw - 24.0, view.height - bh - 20.0, bw, bh);
            frame.fill(pill, bh / 2.0, colors.surface_container_high.alpha(0.78 * bat_a));
            frame.ring(pill, bh / 2.0, 1.0, colors.outline_variant.alpha(0.5 * bat_a));
            frame.text(
                battery,
                pill.x + 12.0,
                pill.y + (bh - battery.height()) / 2.0,
                colors.on_surface_variant.alpha(bat_a),
            );
        }
        if Some(key) != self.field_on() {
            return;
        }

        // Elevated centered card: avatar, username, password field, and status.
        let status = line("status");
        let user_line = line("user");
        let user_h = user_line.map_or(24.0, |p| p.height());
        let status_h = status.map_or(0.0, |p| p.height() + 12.0);
        let card_h = CARD_PAD + AVATAR + 12.0 + user_h + 18.0 + FIELD.1 + status_h + CARD_PAD;
        let card_x = ((view.width - CARD_W) / 2.0).round();
        let card_y = (view.height * 0.44)
            .round()
            .min(view.height - card_h - 48.0)
            .max(y + 28.0)
            + card_lift;
        let card = Rect::new(card_x, card_y, CARD_W, card_h);
        let card_bg = if self.backdrop.is_some() {
            colors.surface_container.alpha(0.88 * card_a)
        } else {
            colors.surface_container.alpha(card_a)
        };
        frame.fill(card, 24.0, card_bg);
        frame.ring(card, 24.0, 1.0, colors.outline_variant.alpha(0.65 * card_a));

        let refused = matches!(self.entry.state, State::Wrong | State::Error(_)) || self.broken.is_some();
        let checking = matches!(self.entry.state, State::Checking);

        // Circular avatar or initials badge.
        let av = Rect::new(
            card.x + ((card.w - AVATAR) / 2.0).round(),
            card.y + CARD_PAD,
            AVATAR,
            AVATAR,
        );
        if let Some(pic) = &self.avatar {
            frame.picture(pic, av);
        } else {
            frame.fill(av, AVATAR / 2.0, colors.primary_container.alpha(card_a));
            if let Some(init) = line("initials") {
                frame.text(
                    init,
                    av.x + ((av.w - init.width()) / 2.0).round(),
                    av.y + ((av.h - init.height()) / 2.0).round(),
                    colors.on_primary_container.alpha(card_a),
                );
            }
        }
        let av_ring = if refused {
            colors.error
        } else if checking {
            colors.primary
        } else {
            colors.outline_variant
        };
        frame.ring(
            av,
            AVATAR / 2.0,
            if refused || checking { 2.0 } else { 1.5 },
            av_ring.alpha(card_a),
        );

        let mut cy = av.bottom() + 12.0;
        if let Some(user) = user_line {
            frame.text(user, centered(user), cy, colors.on_surface.alpha(card_a));
            cy += user.height();
        }
        cy += 18.0;

        let field = Rect::new(
            card.x + ((card.w - FIELD.0) / 2.0).round() + self.shake,
            cy,
            FIELD.0,
            FIELD.1,
        );
        frame.fill(field, field.h / 2.0, colors.surface_container_high.alpha(card_a));
        let edge = if refused {
            colors.error
        } else if checking {
            colors.primary
        } else {
            colors.outline_variant
        };
        frame.ring(
            field,
            field.h / 2.0,
            if refused || checking { 2.0 } else { 1.0 },
            edge.alpha(card_a),
        );

        let layout = line("layout");
        let room = field.w - 48.0 - layout.map_or(0.0, |layout| layout.width() + 12.0);
        if let Some(layout) = layout {
            let x = field.right() - 20.0 - layout.width();
            frame.text(
                layout,
                x,
                field.y + (field.h - layout.height()) / 2.0,
                colors.on_surface_variant.alpha(card_a),
            );
        }
        let typed = self.entry.len();
        if typed == 0 {
            if let Some(empty) = line("empty") {
                let x = field.x + ((field.w - empty.width()) / 2.0).round();
                frame.text(
                    empty,
                    x,
                    field.y + (field.h - empty.height()) / 2.0,
                    colors.on_surface_variant.alpha(card_a),
                );
            }
        } else {
            // As many dots as fit; newly typed dots pop in, checking pulses in a wave.
            let fit = ((room + DOT_GAP) / (DOT + DOT_GAP)).floor().max(1.0) as usize;
            let shown = typed.min(fit);
            let across = shown as f32 * (DOT + DOT_GAP) - DOT_GAP;
            let mut x = field.x + 24.0 + ((room - across) / 2.0).round();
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
                frame.fill(dot, d / 2.0, colors.on_surface.alpha(card_a * alpha));
                x += DOT + DOT_GAP;
            }
        }
        if let Some(status) = status {
            let color = if refused {
                colors.error
            } else {
                colors.on_surface_variant
            };
            frame.text(status, centered(status), field.bottom() + 12.0, color.alpha(card_a));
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
}
