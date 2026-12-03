//! The greeter: the login screen greetd runs, `yokoso greeter`, a window
//! over the whole screen of a kiosk compositor. The clock, who logs in, what
//! greetd asks (a password, as a rule), the session to start, and suspend,
//! restart and power off. A wrong answer shakes it, says so and starts over;
//! the right one starts the session and the greeter is gone.

use std::{
    cell::Cell,
    path::{Path, PathBuf},
    sync::mpsc,
    time::Duration,
};

use serde_json::{Value, json};
use yokoso_ui::{
    Color, Rect,
    app::{Frame, FrameTime, Output, Shell, Spec, Ui, View, WindowSpec},
    calloop::{
        channel,
        timer::{TimeoutAction, Timer},
    },
    el::{Align, Edges, El, Ink, Size, Type, tree::Tree},
    image::Image,
    input::{Input, KeyState, Keysym},
    motion::Mode,
    picture::Picture,
    text::{Paragraph, Style, Text},
    theme::Theme,
};

use crate::{
    face, files,
    greetd::{Ask, Failure, Request, Response},
    upower::{Charge, Power},
};

/// Its socket for `yokoso msg --greeter`, and its window's app id.
pub const SOCKET: &str = "yokoso-greeter";
pub const APP_ID: &str = "yokoso-greeter";

/// Its one surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    Screen,
}

/// What its threads send it.
pub enum Message {
    /// greetd's answer to what was asked last, or why none came.
    Greetd(Result<Response, String>),
    /// What logind lets be done: suspend, restart, power off, UEFI firmware, and boot entries.
    Power(power::Capabilities),
    /// Battery state from UPower for the top-right status strip.
    Battery(Power),
    /// Blurred wallpaper backdrop, when configured and readable.
    Backdrop(Option<Picture>),
    /// Circular avatar for the currently selected user.
    Avatar(String, Option<Picture>),
}

/// What its elements tell it.
#[derive(Clone, Debug)]
pub enum Msg {
    /// Click on the displayed username to edit or switch users.
    EditUser,
    User(String),
    /// Return on the user: the login starts over for who is typed.
    Begin,
    /// A user chosen from the list.
    Pick(usize),
    Answer(String),
    /// Return on the answer: it goes to greetd.
    Send,
    Session(usize),
    /// Suspend, restart or power off, by its place.
    Power(usize),
    /// Reboot to UEFI firmware setup (two-click confirmed).
    Firmware,
    /// Select a systemd-boot entry to arm for one-shot reboot.
    BootEntry(usize),
    /// Confirm rebooting into the armed systemd-boot entry.
    BootEntryConfirm,
}

/// A session to start: an entry of a `wayland-sessions` directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    /// The file's name without `.desktop`.
    pub id: String,
    pub name: String,
    /// Its Exec, in words.
    pub exec: Vec<String>,
    /// Its DesktopNames, for `XDG_CURRENT_DESKTOP`.
    pub desktops: Vec<String>,
}

impl Session {
    /// What is added to its environment.
    fn env(&self) -> Vec<String> {
        let mut env = vec![
            "XDG_SESSION_TYPE=wayland".to_owned(),
            format!("XDG_SESSION_DESKTOP={}", self.id),
        ];
        if !self.desktops.is_empty() {
            env.push(format!("XDG_CURRENT_DESKTOP={}", self.desktops.join(":")));
        }
        env
    }
}

/// A session of the entry `text`, the file `id`.desktop; none for one
/// hidden, or with no command.
pub fn session(id: &str, text: &str) -> Option<Session> {
    let (mut name, mut exec, mut desktops, mut hidden) = (None, None, Vec::new(), false);
    let mut entry = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            entry = line == "[Desktop Entry]";
            continue;
        }
        let Some((key, value)) = line.split_once('=').filter(|_| entry) else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "Name" => name = Some(value.to_owned()),
            "Exec" => exec = Some(value.to_owned()),
            "DesktopNames" => {
                desktops = value
                    .split(';')
                    .filter(|name| !name.is_empty())
                    .map(str::to_owned)
                    .collect();
            }
            "NoDisplay" | "Hidden" => hidden |= value == "true",
            _ => {}
        }
    }
    let name = name.unwrap_or_else(|| id.to_owned());
    let exec = crate::apps::exec(&exec?, &name, None, Path::new(""));
    (!hidden && !exec.is_empty()).then(|| Session {
        id: id.to_owned(),
        name,
        exec,
        desktops,
    })
}

/// Where sessions are looked for: `wayland-sessions` in the data home and
/// the data directories, then `more`, as the config names them.
pub fn session_dirs(more: &[String]) -> Vec<PathBuf> {
    let home = std::env::var_os("XDG_DATA_HOME")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")));
    let dirs = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|dirs| !dirs.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    home.into_iter()
        .chain(dirs.split(':').filter(|dir| !dir.is_empty()).map(PathBuf::from))
        .map(|dir| dir.join("wayland-sessions"))
        .chain(more.iter().map(PathBuf::from))
        .collect()
}

/// The sessions in `dirs`, by name; of two with one id the first found.
pub fn sessions(dirs: &[PathBuf]) -> Vec<Session> {
    let mut found: Vec<Session> = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let id = path.file_stem().map(|stem| stem.to_string_lossy().into_owned());
            let Some(id) = id.filter(|_| path.extension().is_some_and(|ext| ext == "desktop")) else {
                continue;
            };
            if found.iter().any(|known| known.id == id) {
                continue;
            }
            if let Some(session) = std::fs::read_to_string(&path).ok().and_then(|text| session(&id, &text)) {
                found.push(session);
            }
        }
    }
    found.sort_by_key(|session| session.name.to_lowercase());
    found
}

/// The people of a passwd file: those numbered as people are, with a shell
/// to log in to.
pub fn users(passwd: &str) -> Vec<String> {
    passwd
        .lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split(':').collect();
            let uid: u32 = fields.get(2)?.parse().ok()?;
            let shell = fields.get(6)?.trim();
            let person = (1000..60000).contains(&uid)
                && !shell.is_empty()
                && !shell.ends_with("/nologin")
                && !shell.ends_with("/false");
            (person && !fields[0].is_empty()).then(|| fields[0].to_owned())
        })
        .collect()
}

/// Who logged in last and into what: `$XDG_STATE_HOME/yokoso/greeter.json`.
fn state_path() -> PathBuf {
    let state = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state")))
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    state.join("yokoso/greeter.json")
}

/// The user and the session's id kept there.
fn remembered() -> (Option<String>, Option<String>) {
    let kept: Value = std::fs::read_to_string(state_path())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let word = |key: &str| kept.get(key).and_then(Value::as_str).map(str::to_owned);
    (word("user"), word("session"))
}

/// logind's part: what may be done to the machine, and doing it.
mod power {
    use zbus::{Connection, Proxy};

    /// What asks whether each may be done, and what does it.
    const WORDS: [(&str, &str); 3] = [
        ("CanSuspend", "Suspend"),
        ("CanReboot", "Reboot"),
        ("CanPowerOff", "PowerOff"),
    ];

    /// What logind and systemd-boot allow on this machine.
    #[derive(Clone, Debug, Default)]
    pub struct Capabilities {
        pub actions: [bool; 3],
        pub firmware: bool,
        pub boot_entries: Vec<(String, String)>,
    }

    async fn manager(bus: &Connection) -> zbus::Result<Proxy<'static>> {
        Proxy::new(
            bus,
            "org.freedesktop.login1",
            "/org/freedesktop/login1",
            "org.freedesktop.login1.Manager",
        )
        .await
    }

    /// Parses `bootctl list --json=short` into `(id, title)` entries.
    pub fn parse_boot_entries(raw: &str) -> Vec<(String, String)> {
        let Ok(serde_json::Value::Array(items)) = serde_json::from_str::<serde_json::Value>(raw) else {
            return Vec::new();
        };
        items
            .into_iter()
            .filter_map(|item| {
                let id = item.get("id")?.as_str()?.trim().to_owned();
                if id.is_empty() {
                    return None;
                }
                let title = item
                    .get("showTitle")
                    .or_else(|| item.get("title"))
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map_or_else(|| id.clone(), str::to_owned);
                Some((id, title))
            })
            .collect()
    }

    fn read_boot_entries() -> Vec<(String, String)> {
        let Ok(out) = std::process::Command::new("bootctl")
            .args(["list", "--json=short"])
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
        else {
            return Vec::new();
        };
        if !out.status.success() {
            return Vec::new();
        }
        parse_boot_entries(&String::from_utf8_lossy(&out.stdout))
    }

    /// Whether logind lets each be done, without asking who it is.
    pub fn can(want_firmware: bool, want_entries: bool) -> Capabilities {
        zbus::block_on(async {
            let mut caps = Capabilities::default();
            let Ok(bus) = Connection::system().await else {
                return caps;
            };
            let Ok(manager) = manager(&bus).await else {
                return caps;
            };
            for (at, (ask, _)) in WORDS.iter().enumerate() {
                let answer: zbus::Result<String> = manager.call(*ask, &()).await;
                caps.actions[at] = answer.is_ok_and(|answer| answer == "yes");
            }
            if want_firmware {
                let answer: zbus::Result<String> = manager.call("CanRebootToFirmwareSetup", &()).await;
                caps.firmware = answer.is_ok_and(|answer| answer == "yes");
            }
            if want_entries {
                let answer: zbus::Result<String> = manager.call("CanRebootToBootLoaderEntry", &()).await;
                if answer.is_ok_and(|answer| answer == "yes") {
                    caps.boot_entries = read_boot_entries();
                }
            }
            caps
        })
    }

    pub fn act(at: usize) -> zbus::Result<()> {
        zbus::block_on(async {
            let bus = Connection::system().await?;
            manager(&bus).await?.call_method(WORDS[at].1, &(false,)).await?;
            Ok(())
        })
    }

    pub fn act_firmware() -> zbus::Result<()> {
        zbus::block_on(async {
            let bus = Connection::system().await?;
            let mgr = manager(&bus).await?;
            mgr.call_method("SetRebootToFirmwareSetup", &(true,)).await?;
            mgr.call_method("Reboot", &(false,)).await?;
            Ok(())
        })
    }

    pub fn act_boot_entry(id: &str) -> zbus::Result<()> {
        zbus::block_on(async {
            let bus = Connection::system().await?;
            let mgr = manager(&bus).await?;
            mgr.call_method("SetRebootToBootLoaderEntry", &(id,)).await?;
            mgr.call_method("Reboot", &(false,)).await?;
            Ok(())
        })
    }
}

/// Armed power or reboot target waiting for a confirming second click.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Armed {
    Power(usize),
    Firmware,
    BootEntry(String, String),
}

/// What was asked of greetd, its answer still to come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    Create,
    Answer,
    Cancel,
    Start,
}

pub struct Greeter {
    theme: Theme,
    tree: Tree<Msg>,
    /// The description is to be built anew before the next layout.
    stale: bool,
    show_users: bool,
    users: Vec<String>,
    user: String,
    sessions: Vec<Session>,
    session: Option<usize>,
    /// The way to greetd, while there is one.
    requests: Option<mpsc::Sender<Request>>,
    asked: Option<Asked>,
    /// The login is to start over once the answer awaited has come.
    again: bool,
    /// What greetd asks now, and how its answer is typed.
    question: Option<(Ask, String)>,
    answer: String,
    /// What was told on the way, greetd's words and its own; true for what
    /// went wrong.
    told: Vec<(bool, String)>,
    /// What logind lets be done: suspend, restart, power off.
    power: [bool; 3],
    /// Optional UEFI firmware reboot and systemd-boot entries.
    want_firmware: bool,
    want_boot_entries: bool,
    firmware: bool,
    boot_entries: Vec<(String, String)>,
    /// Remember last logged-in user and session.
    remember_last: bool,
    /// A wrong answer's shake: when it began, once a frame has seen it, and
    /// how far aside everything is now.
    shake: Option<Option<f64>>,
    aside: f32,
    /// Wrong answers so far, and whether the session was started.
    refused: u32,
    started: bool,
    /// The element the keys go to after the next layout.
    focus: Option<&'static str>,
    /// Whether the user field is open for typing/switching.
    editing_user: bool,
    /// Configured wallpaper path and its blurred backdrop.
    wallpaper_path: String,
    backdrop: Option<Image>,
    backdrop_ready: bool,
    backdrop_from: Option<f64>,
    backdrop_alpha: f32,
    /// Entrance curtain fade-in and login outro.
    started_at: Option<f64>,
    curtain_from: Option<f64>,
    curtain: f32,
    outro_from: Option<f64>,
    outro: f32,
    /// Avatar of the active user, if readable from AccountsService or /etc/yokoso.
    avatar: Option<Picture>,
    /// Top-right status strip: hostname and battery, matching the lock screen.
    host: Option<String>,
    battery: Power,
    status_scale: f32,
    host_line: Option<Paragraph>,
    bat_line: Option<(String, Paragraph)>,
    /// Password reveal toggle and clickable field controls.
    reveal: bool,
    eye_rect: Cell<Option<Rect>>,
    submit_rect: Cell<Option<Rect>>,
    /// Armed power button (action, monotonic timestamp) waiting for second click.
    armed: Option<(Armed, f64)>,
    now: f64,
    /// Idle screen cover: fades to black after inactivity (`None` disables), wakes on input.
    idle_after: Option<f64>,
    last_activity: Option<f64>,
    idle: bool,
    idle_alpha: f32,
    /// User-switch horizontal slide/fade and sender for reloading per-user art.
    user_anim: Option<f64>,
    user_shift: f32,
    user_fade: f32,
    sender: Option<channel::Sender<Message>>,
    /// Preferred output connector/description and currently chosen output index (F4).
    preferred_output: String,
    screen_idx: usize,
    /// Configured UI scale multiplier (for kiosk compositors at 1x).
    scale: f32,
}

impl Greeter {
    pub fn new(config: &crate::config::Config) -> Self {
        let greeter = &config.greeter;
        let (last_user, last_session) = if greeter.remember { remembered() } else { (None, None) };
        let users = users(&std::fs::read_to_string("/etc/passwd").unwrap_or_default());
        let sessions = sessions(&session_dirs(&greeter.session_dirs));
        let by = |word: &str| {
            sessions
                .iter()
                .position(|session| session.id == word || session.name.eq_ignore_ascii_case(word))
        };
        let session = last_session
            .as_deref()
            .and_then(by)
            .or_else(|| by(&greeter.session))
            .or(if sessions.is_empty() { None } else { Some(0) });
        let user = last_user
            .or_else(|| Some(greeter.user.clone()).filter(|user| !user.is_empty()))
            .or_else(|| users.first().cloned().filter(|_| users.len() == 1))
            .unwrap_or_default();
        // Match the lock screen: 120px Light clock, 50px pill field, pill session menu,
        // and translucent frosted fills over the blurred wallpaper.
        let mut theme = config.theme();
        theme.sizes.headline = 120.0;
        theme.sizes.control = 42.0;
        theme.sizes.radius_inner = 14.0;
        theme.colors.surface_container_highest = theme.colors.surface_container_highest.alpha(0.55);
        theme.colors.surface_container_high = theme.colors.surface_container_high.alpha(0.88);
        theme.colors.secondary_container = theme.colors.on_surface.alpha(0.10);
        theme.colors.outline = theme.colors.on_surface.alpha(0.16);
        let off = theme.motion.mode == Mode::Off;
        let has_wall = !config.wallpaper.path.is_empty();
        let editing_user = user.is_empty();
        Self {
            theme,
            tree: Tree::default(),
            stale: true,
            show_users: greeter.show_users,
            users,
            focus: Some(if editing_user { "user" } else { "answer" }),
            user,
            sessions,
            session,
            requests: None,
            asked: None,
            again: false,
            question: None,
            answer: String::new(),
            told: Vec::new(),
            power: [false; 3],
            want_firmware: greeter.firmware,
            want_boot_entries: greeter.boot_entries,
            firmware: false,
            boot_entries: Vec::new(),
            remember_last: greeter.remember,
            shake: None,
            aside: 0.0,
            refused: 0,
            started: false,
            editing_user,
            wallpaper_path: config.wallpaper.path.clone(),
            backdrop: None,
            backdrop_ready: !has_wall,
            backdrop_from: None,
            backdrop_alpha: if off { 1.0 } else { 0.0 },
            started_at: None,
            curtain_from: None,
            curtain: if off { 0.0 } else { 1.0 },
            outro_from: None,
            outro: 0.0,
            avatar: None,
            host: face::hostname(),
            battery: Power::Unknown,
            status_scale: 0.0,
            host_line: None,
            bat_line: None,
            reveal: false,
            eye_rect: Cell::new(None),
            submit_rect: Cell::new(None),
            armed: None,
            now: 0.0,
            idle_after: (greeter.idle > 0).then_some(greeter.idle as f64),
            last_activity: None,
            idle: false,
            idle_alpha: 0.0,
            user_anim: None,
            user_shift: 0.0,
            user_fade: 1.0,
            sender: None,
            preferred_output: greeter.output.clone(),
            screen_idx: 0,
            scale: greeter.scale,
        }
    }

    /// Loads the active user's avatar and per-user (or configured) blurred
    /// backdrop off the main thread.
    fn load_user_art(&self) {
        let Some(sender) = self.sender.clone() else { return };
        let user = self.user.trim().to_owned();
        let wall = (!self.wallpaper_path.is_empty())
            .then(|| files::root(&self.wallpaper_path))
            .or_else(|| face::user_backdrop(&user));
        let bg = self.theme.colors.surface;
        let _ = std::thread::Builder::new().name("greeter-art".into()).spawn(move || {
            if let Some(path) = wall {
                let pic = face::backdrop(&path, (640, 360), bg);
                let _ = sender.send(Message::Backdrop(pic));
            }
            if !user.is_empty() {
                let av = face::avatar(&user, None);
                let _ = sender.send(Message::Avatar(user, av));
            }
        });
    }

    /// Its threads started: greetd's, logind asked once, and the clock's
    /// minute. The login begins for the user there is.
    pub fn start(ui: &mut Ui<Self>, shell: &mut Self) {
        if (shell.scale - 1.0).abs() > 1e-3 {
            ui.set_zoom(shell.scale);
        }
        let outputs = ui.outputs();
        if !shell.preferred_output.is_empty()
            && let Some((idx, out)) = outputs
                .iter()
                .enumerate()
                .find(|(_, o)| o.name == shell.preferred_output || o.description.contains(&shell.preferred_output))
        {
            shell.screen_idx = idx;
            ui.fullscreen_on(Place::Screen, out.id);
        } else {
            ui.fullscreen(Place::Screen);
        }
        let sender = ui.sender();
        match crate::greetd::connect(move |answer| sender.send(Message::Greetd(answer)).is_ok()) {
            Ok(requests) => shell.requests = Some(requests),
            Err(error) => shell.told.push((true, error)),
        }
        let sender = ui.sender();
        let want_fw = shell.want_firmware;
        let want_entries = shell.want_boot_entries;
        let asked = std::thread::Builder::new().name("logind".into()).spawn(move || {
            let _ = sender.send(Message::Power(power::can(want_fw, want_entries)));
        });
        if let Err(error) = asked {
            tracing::warn!(%error, "no thread for logind");
        }
        let sender = ui.sender();
        crate::upower::listen(move |power| sender.send(Message::Battery(power)).is_ok());
        let user = shell.user.trim().to_owned();
        let has_wall = !shell.wallpaper_path.is_empty() || face::user_backdrop(&user).is_some();
        shell.backdrop_ready = !has_wall;
        shell.sender = Some(ui.sender());
        shell.load_user_art();
        let minute = || Duration::from_millis(60_000 - (now_ms() % 60_000) + 20);
        let _ = ui
            .handle()
            .insert_source(Timer::from_duration(minute()), move |_, _, app| {
                app.shell.stale = true;
                app.ui.dirty_all();
                TimeoutAction::ToDuration(minute())
            });
        if shell.sessions.is_empty() {
            shell.told.push((true, "No sessions found to start".into()));
        }
        shell.create();
    }

    /// `request` to greetd, its answer awaited as `asked`.
    fn ask(&mut self, request: Request, asked: Asked) {
        match &self.requests {
            Some(requests) if requests.send(request).is_ok() => self.asked = Some(asked),
            _ => {
                self.requests = None;
                self.told = vec![(true, "greetd does not answer".into())];
            }
        }
    }

    /// A login begun for the user there is; with none, the user is asked for.
    fn create(&mut self) {
        self.question = None;
        self.answer.clear();
        if self.user.trim().is_empty() {
            self.focus = Some("user");
            return;
        }
        self.ask(
            Request::CreateSession {
                username: self.user.trim().to_owned(),
            },
            Asked::Create,
        );
    }

    /// The login starts over: what was begun given up, then begun anew.
    fn restart(&mut self) {
        if self.asked.is_some() {
            self.again = true;
        } else {
            self.question = None;
            self.ask(Request::CancelSession, Asked::Cancel);
        }
    }

    /// greetd answered what was asked last.
    fn answered(&mut self, ui: &mut Ui<Self>, response: Result<Response, String>) {
        let asked = self.asked.take();
        let response = match response {
            Ok(response) => response,
            Err(error) => {
                tracing::warn!(%error, "greetd");
                self.requests = None;
                self.question = None;
                self.told = vec![(true, "greetd does not answer".into())];
                return;
            }
        };
        if self.again && asked != Some(Asked::Start) {
            self.again = false;
            if asked == Some(Asked::Cancel) {
                self.create();
            } else {
                self.ask(Request::CancelSession, Asked::Cancel);
            }
            return;
        }
        match (asked, response) {
            (Some(Asked::Cancel), _) => self.create(),
            (Some(Asked::Start), Response::Success) => {
                self.remember();
                self.started = true;
                if self.theme.motion.mode == Mode::Off {
                    ui.quit();
                    return;
                }
                self.outro_from = None;
                self.outro = 0.0;
                let delay = Duration::from_secs_f64(OUTRO_FOR / f64::from(self.theme.motion.speed.max(0.1)));
                let _ = ui.handle().insert_source(Timer::from_duration(delay), |_, _, app| {
                    app.ui.quit();
                    TimeoutAction::Drop
                });
                ui.dirty_all();
            }
            (_, Response::Success) => match self.session.and_then(|at| self.sessions.get(at)) {
                Some(session) => {
                    let request = Request::StartSession {
                        cmd: session.exec.clone(),
                        env: session.env(),
                    };
                    self.ask(request, Asked::Start);
                }
                None => {
                    self.told = vec![(true, "No session to start".into())];
                    self.ask(Request::CancelSession, Asked::Cancel);
                }
            },
            (
                _,
                Response::AuthMessage {
                    auth_message_type: ask @ (Ask::Visible | Ask::Secret),
                    auth_message,
                },
            ) => {
                self.question = Some((ask, auth_message));
                self.answer.clear();
                self.focus = Some("answer");
            }
            (
                _,
                Response::AuthMessage {
                    auth_message_type,
                    auth_message,
                },
            ) => {
                self.told
                    .push((auth_message_type == Ask::Error, auth_message.trim().to_owned()));
                self.ask(Request::PostAuthMessageResponse { response: None }, Asked::Answer);
            }
            (
                _,
                Response::Error {
                    error_type,
                    description,
                },
            ) => {
                tracing::info!(?error_type, %description, "refused");
                self.refused += 1;
                if self.theme.motion.mode == Mode::Normal {
                    self.shake = Some(None);
                }
                let said = match error_type {
                    Failure::AuthError => "Wrong password. Try again.".to_owned(),
                    Failure::Error => description,
                };
                self.told = vec![(true, said)];
                self.question = None;
                self.answer.clear();
                // What was begun is given up before another begins.
                self.ask(Request::CancelSession, Asked::Cancel);
            }
        }
    }

    /// Who logged in and into what, kept for the next time.
    fn remember(&self) {
        if !self.remember_last {
            return;
        }
        let path = state_path();
        let session = self
            .session
            .and_then(|at| self.sessions.get(at))
            .map(|session| &session.id);
        let kept = json!({ "user": self.user.trim(), "session": session });
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(error) = std::fs::write(&path, kept.to_string()) {
            tracing::warn!(%error, path = %path.display(), "the last user is not kept");
        }
    }

    /// What the elements said, done.
    fn apply(&mut self, message: Msg) {
        match message {
            Msg::EditUser => {
                self.editing_user = true;
                self.focus = Some("user");
            }
            Msg::User(text) => self.user = text,
            Msg::Begin => {
                self.editing_user = self.user.trim().is_empty();
                self.reveal = false;
                self.told.clear();
                self.avatar = None;
                if self.theme.motion.mode != Mode::Off {
                    self.user_anim = Some(self.now);
                }
                self.load_user_art();
                self.restart();
            }
            Msg::Pick(at) => {
                if let Some(user) = self.users.get(at) {
                    self.user = user.clone();
                    self.editing_user = false;
                    self.reveal = false;
                    self.told.clear();
                    self.avatar = None;
                    if self.theme.motion.mode != Mode::Off {
                        self.user_anim = Some(self.now);
                    }
                    self.load_user_art();
                    self.restart();
                }
            }
            Msg::Answer(text) => self.answer = text,
            Msg::Send => {
                if self.question.is_some() && self.asked.is_none() {
                    self.reveal = false;
                    self.told.clear();
                    let response = Some(std::mem::take(&mut self.answer));
                    self.question = None;
                    self.ask(Request::PostAuthMessageResponse { response }, Asked::Answer);
                }
            }
            Msg::Session(at) => self.session = Some(at).filter(|at| *at < self.sessions.len()),
            Msg::Power(at) => {
                if self.power.get(at) == Some(&true) {
                    if matches!(&self.armed, Some((Armed::Power(who), _)) if *who == at) {
                        self.armed = None;
                        let done = std::thread::Builder::new().name("logind".into()).spawn(move || {
                            if let Err(error) = power::act(at) {
                                tracing::warn!(%error, "logind refused");
                            }
                        });
                        if let Err(error) = done {
                            tracing::warn!(%error, "no thread for logind");
                        }
                    } else {
                        self.armed = Some((Armed::Power(at), self.now));
                    }
                }
            }
            Msg::Firmware => {
                if self.firmware {
                    if matches!(&self.armed, Some((Armed::Firmware, _))) {
                        self.armed = None;
                        let _ = std::thread::Builder::new().name("logind".into()).spawn(move || {
                            if let Err(error) = power::act_firmware() {
                                tracing::warn!(%error, "logind refused firmware reboot");
                            }
                        });
                    } else {
                        self.armed = Some((Armed::Firmware, self.now));
                    }
                }
            }
            Msg::BootEntry(at) => {
                if let Some((id, title)) = self.boot_entries.get(at).cloned() {
                    self.armed = Some((Armed::BootEntry(id, title), self.now));
                }
            }
            Msg::BootEntryConfirm => {
                if let Some((Armed::BootEntry(id, _), _)) = self.armed.take() {
                    let _ = std::thread::Builder::new().name("logind".into()).spawn(move || {
                        if let Err(error) = power::act_boot_entry(&id) {
                            tracing::warn!(%error, "logind refused boot entry reboot");
                        }
                    });
                }
            }
        }
        self.stale = true;
    }

    fn view(&self) -> El<Msg> {
        let sizes = &self.theme.sizes;
        let now = chrono::Local::now();
        let user = if self.editing_user || self.user.trim().is_empty() {
            let field = El::field(&self.user, "User", Some(Msg::User))
                .on_submit(Msg::Begin)
                .width(Size::Fill(1.0))
                .key("user");
            if self.show_users && self.users.len() > 1 {
                let chosen = self.users.iter().position(|user| *user == self.user.trim());
                El::row(
                    sizes.gap,
                    vec![
                        field,
                        El::menu(self.users.clone(), chosen, "Users", Some(Msg::Pick)).key("users"),
                    ],
                )
            } else {
                field
            }
        } else if self.show_users && self.users.len() > 1 {
            let button = El::press(
                4.0,
                vec![
                    El::text(self.user.trim(), Type::Title).weight(600.0),
                    El::icon("chevron-down").ink(Ink::OnSurfaceVariant),
                ],
                Some(Msg::EditUser),
            )
            .padding(Edges::xy(10.0, 4.0))
            .key("user");
            El::row(0.0, vec![El::spacer(), button, El::spacer()]).width(Size::Fill(1.0))
        } else {
            let name = El::text(self.user.trim(), Type::Title).weight(600.0).key("user");
            El::row(0.0, vec![El::spacer(), name, El::spacer()]).width(Size::Fill(1.0))
        };
        // What greetd asks is the field's own words; between questions it waits.
        let (ask, secret) = match &self.question {
            Some((ask, text)) => (text.trim().trim_end_matches(':').to_owned(), *ask == Ask::Secret),
            None => ("Password".to_owned(), true),
        };
        let typed = self.question.is_some().then_some(Msg::Answer as fn(String) -> Msg);
        let answer = El::field(&self.answer, ask, typed)
            .on_submit(Msg::Send)
            .width(Size::Fill(1.0))
            .key("answer");
        let answer = if secret && !self.reveal {
            answer.password()
        } else {
            answer
        };
        let avatar = if let Some(pic) = &self.avatar {
            El::picture(pic.clone())
                .width(Size::Fixed(96.0))
                .height(Size::Fixed(96.0))
                .key("avatar")
        } else {
            let badge = El::row(
                0.0,
                vec![
                    El::spacer(),
                    El::text(face::initials(self.user.trim()), Type::Title)
                        .weight(600.0)
                        .ink(Ink::Primary),
                    El::spacer(),
                ],
            )
            .align(Align::Center)
            .width(Size::Fixed(96.0))
            .height(Size::Fixed(96.0));
            El::press(0.0, vec![badge], None)
                .selected(true)
                .pill()
                .width(Size::Fixed(96.0))
                .height(Size::Fixed(96.0))
                .key("avatar")
        };
        let avatar_row = El::row(0.0, vec![El::spacer(), avatar, El::spacer()]).width(Size::Fill(1.0));
        let mut lines = vec![avatar_row, user];
        if self.sessions.len() > 1 {
            let names = self.sessions.iter().map(|session| session.name.clone()).collect();
            let session_menu = El::menu(names, self.session, "No session", Some(Msg::Session))
                .height(Size::Fixed(32.0))
                .key("session");
            lines.push(El::row(0.0, vec![El::spacer(), session_menu, El::spacer()]).width(Size::Fill(1.0)));
        }
        lines.push(answer);
        lines.extend(self.told.iter().map(|(wrong, text)| {
            let text = El::text(text.clone(), Type::Small).ink(if *wrong { Ink::Error } else { Ink::OnSurfaceVariant });
            El::row(0.0, vec![El::spacer(), text, El::spacer()]).width(Size::Fill(1.0))
        }));
        let mut power: Vec<El<Msg>> = [("sleep", "Suspend"), ("restart", "Restart"), ("power", "Power off")]
            .into_iter()
            .enumerate()
            .filter(|(at, _)| self.power[*at])
            .map(|(at, (icon, name))| {
                El::press(
                    0.0,
                    vec![El::spacer(), El::icon(icon).ink(Ink::OnSurface), El::spacer()],
                    Some(Msg::Power(at)),
                )
                .align(Align::Center)
                .selected(true)
                .pill()
                .width(Size::Fixed(44.0))
                .height(Size::Fixed(44.0))
                .key(("power", at))
                .tooltip(name)
            })
            .collect();
        if self.firmware {
            power.push(
                El::press(
                    0.0,
                    vec![El::spacer(), El::icon("tune").ink(Ink::OnSurface), El::spacer()],
                    Some(Msg::Firmware),
                )
                .align(Align::Center)
                .selected(true)
                .pill()
                .width(Size::Fixed(44.0))
                .height(Size::Fixed(44.0))
                .key("power-firmware")
                .tooltip("Reboot to UEFI"),
            );
        }
        if !self.boot_entries.is_empty() {
            let titles: Vec<String> = self.boot_entries.iter().map(|(_, t)| t.clone()).collect();
            power.push(
                El::menu(titles, None, "Boot into…", Some(Msg::BootEntry))
                    .height(Size::Fixed(44.0))
                    .key("boot-entries"),
            );
        }
        let mut bottom = Vec::new();
        if !power.is_empty() {
            match self.armed.as_ref().map(|(what, _)| what) {
                Some(Armed::Power(0)) => bottom.push(El::text("Press again to suspend", Type::Small).ink(Ink::Primary)),
                Some(Armed::Power(1)) => bottom.push(El::text("Press again to restart", Type::Small).ink(Ink::Primary)),
                Some(Armed::Power(2)) => {
                    bottom.push(El::text("Press again to power off", Type::Small).ink(Ink::Primary));
                }
                Some(Armed::Firmware) => {
                    bottom.push(El::text("Press again to reboot to UEFI", Type::Small).ink(Ink::Primary));
                }
                Some(Armed::BootEntry(_, title)) => {
                    bottom.push(
                        El::press(
                            6.0,
                            vec![
                                El::icon("restart").ink(Ink::Primary),
                                El::text(format!("Click to reboot into {title}"), Type::Small).ink(Ink::Primary),
                            ],
                            Some(Msg::BootEntryConfirm),
                        )
                        .selected(true)
                        .pill()
                        .padding(Edges::xy(12.0, 6.0))
                        .key("boot-entry-confirm"),
                    );
                }
                _ => {}
            }
            bottom.push(El::row(sizes.gap, power).align(Align::Center).key("powers"));
        }
        let power_box = El::column(6.0, bottom).align(Align::Center);
        El::column(
            sizes.gap,
            vec![
                El::spacer(),
                El::text(now.format("%H:%M").to_string(), Type::Headline)
                    .weight(300.0)
                    .tabular()
                    .rolling()
                    .key("clock"),
                El::text(now.format("%A, %-d %B").to_string().to_uppercase(), Type::Label)
                    .weight(500.0)
                    .ink(Ink::OnSurfaceVariant),
                El::column(sizes.gap, lines)
                    .padding(Edges {
                        top: 24.0,
                        bottom: 12.0,
                        left: 0.0,
                        right: 0.0,
                    })
                    .width(Size::Fixed(340.0))
                    .key("card"),
                El::spacer(),
                power_box,
            ],
        )
        .stagger()
        .align(Align::Center)
        .padding(Edges::all(24.0))
        .fill()
    }
}

/// Milliseconds of the wall clock.
fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

/// How long a wrong answer shakes it, seconds, and how far, logical pixels.
const SHAKE: f64 = 0.45;
const SHAKE_FAR: f32 = 14.0;
/// Entrance curtain fade-in, late backdrop fade-in, login outro, and max
/// backdrop wait before lifting the curtain (matching `lock.rs`).
const CURTAIN_FOR: f64 = 0.40;
const BACKDROP_FOR: f64 = 0.30;
const OUTRO_FOR: f64 = 0.28;
const ART_WAIT: f64 = 0.25;
/// Seconds a power button stays armed waiting for a confirming second click.
const ARM_FOR: f64 = 4.0;
/// Idle cover: fade-in (asleep) and fade-out (wake) durations.
const IDLE_IN: f64 = 1.0;
const IDLE_OUT: f64 = 0.15;
/// User-switch horizontal slide/fade duration.
const USER_SWITCH_FOR: f64 = 0.22;

impl Shell for Greeter {
    type Key = Place;
    type Message = Message;

    fn surfaces(&self, _: &[Output]) -> Vec<(Place, Spec)> {
        let spec = WindowSpec {
            title: "Login".into(),
            app_id: APP_ID.into(),
            size: (1280, 720),
        };
        vec![(Place::Screen, Spec::Window(spec))]
    }

    fn message(&mut self, ui: &mut Ui<Self>, message: Message) {
        match message {
            Message::Greetd(response) => self.answered(ui, response),
            Message::Power(caps) => {
                self.power = caps.actions;
                self.firmware = caps.firmware;
                self.boot_entries = caps.boot_entries;
            }
            Message::Battery(battery) => {
                if self.battery == battery {
                    return;
                }
                self.battery = battery;
                ui.dirty_all();
                return;
            }
            Message::Backdrop(Some(pic)) => {
                self.backdrop_ready = true;
                match ui.image(&pic) {
                    Ok(image) => {
                        self.backdrop = Some(image);
                        if self.curtain_from.is_none() {
                            self.backdrop_alpha = 1.0;
                        } else if self.theme.motion.mode != Mode::Off {
                            self.backdrop_from = None;
                            self.backdrop_alpha = 0.0;
                        }
                    }
                    Err(error) => tracing::warn!(%error, "greeter backdrop not uploaded"),
                }
            }
            Message::Backdrop(None) => self.backdrop_ready = true,
            Message::Avatar(user, avatar) => {
                if user == self.user.trim() {
                    self.avatar = avatar;
                }
            }
        }
        self.stale = true;
        ui.dirty_all();
    }

    fn input(&mut self, ui: &mut Ui<Self>, key: Place, input: &Input) {
        if self.started {
            return;
        }
        self.last_activity = Some(self.now);
        if self.idle {
            self.idle = false;
            ui.dirty_all();
            if matches!(input, Input::Press { .. } | Input::Key(_)) {
                return;
            }
        }
        if let Input::Key(pressed) = input
            && pressed.state == KeyState::Pressed
            && pressed.keysym == Keysym::F4
        {
            let outputs = ui.outputs();
            if outputs.len() > 1 {
                self.screen_idx = (self.screen_idx + 1) % outputs.len();
                ui.fullscreen_on(Place::Screen, outputs[self.screen_idx].id);
            }
            return;
        }
        let menu_open = self.tree.state_of("session").is_some_and(|s| s.value.value > 0.01);
        if !menu_open && let Input::Press { button: 0x110, x, y } = input {
            if self.eye_rect.get().is_some_and(|r| r.contains(*x, *y)) {
                self.reveal = !self.reveal;
                self.stale = true;
                ui.dirty(key);
                return;
            }
            if self.submit_rect.get().is_some_and(|r| r.contains(*x, *y)) {
                self.apply(Msg::Send);
                ui.dirty(key);
                return;
            }
        }
        let response = self.tree.input(input);
        for message in response.messages {
            self.apply(message);
        }
        if response.redraw || self.stale {
            ui.dirty(key);
        }
        if let Some(wake) = response.wake {
            ui.wake_after(key, wake);
        }
        // Nothing is copied out of a login screen; what is pasted in is typed.
        if response.paste {
            ui.paste(key);
        }
    }

    fn wake(&self, _: Place) -> Option<Duration> {
        let tree_wake = self.tree.wake();
        let idle_wake = if !self.started
            && !self.idle
            && let Some(after) = self.idle_after
        {
            self.last_activity.map(|last| {
                let left = (after - (self.now - last)).max(0.05);
                Duration::from_secs_f64(left)
            })
        } else {
            None
        };
        match (tree_wake, idle_wake) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    fn update(&mut self, _: Place, time: &FrameTime) -> bool {
        self.now = time.now;
        let last = *self.last_activity.get_or_insert(time.now);
        let speed = f64::from(self.theme.motion.speed.max(0.1));
        let mut moving = false;
        if !self.started
            && !self.idle
            && let Some(after) = self.idle_after
            && (time.now - last) >= after
        {
            self.idle = true;
        }
        let target_idle = if self.idle { 1.0 } else { 0.0 };
        if (self.idle_alpha - target_idle).abs() > 1e-4 {
            if self.theme.motion.mode == Mode::Off {
                self.idle_alpha = target_idle;
            } else {
                let dur = if self.idle { IDLE_IN } else { IDLE_OUT };
                let step = (time.dt * speed / dur) as f32;
                self.idle_alpha = if self.idle {
                    (self.idle_alpha + step).min(1.0)
                } else {
                    (self.idle_alpha - step).max(0.0)
                };
                moving = true;
            }
        }
        if let Some(from) = self.user_anim {
            let at = ((time.now - from) * speed / USER_SWITCH_FOR).clamp(0.0, 1.0) as f32;
            let eased = face::ease_out(at);
            self.user_shift = 20.0 * (1.0 - eased);
            self.user_fade = eased;
            if at >= 1.0 {
                self.user_anim = None;
                self.user_shift = 0.0;
                self.user_fade = 1.0;
            } else {
                moving = true;
            }
        }
        if let Some((_, since)) = self.armed {
            if time.now - since >= ARM_FOR {
                self.armed = None;
                self.stale = true;
            } else {
                moving = true;
            }
        }
        if self.curtain > 0.0 {
            let started_at = *self.started_at.get_or_insert(time.now);
            if self.backdrop_ready || (time.now - started_at) >= ART_WAIT {
                let from = *self.curtain_from.get_or_insert(time.now);
                let ct = ((time.now - from) * speed / CURTAIN_FOR).clamp(0.0, 1.0) as f32;
                self.curtain = (1.0 - ct) * (1.0 - ct);
                moving |= ct < 1.0;
            } else {
                moving = true;
            }
        }
        if self.backdrop.is_some() && self.backdrop_alpha < 1.0 {
            let from = *self.backdrop_from.get_or_insert(time.now);
            let at = ((time.now - from) * speed / BACKDROP_FOR).clamp(0.0, 1.0);
            self.backdrop_alpha = face::ease_out(at as f32);
            moving |= at < 1.0;
        }
        if self.started && self.outro < 1.0 {
            let from = *self.outro_from.get_or_insert(time.now);
            let at = ((time.now - from) * speed / OUTRO_FOR).clamp(0.0, 1.0);
            self.outro = at as f32;
            moving |= at < 1.0;
        }
        let shaking = match self.shake {
            Some(from) => {
                let from = from.unwrap_or(time.now);
                let at = ((time.now - from) / SHAKE) as f32;
                if at >= 1.0 {
                    self.shake = None;
                    self.aside = 0.0;
                } else {
                    self.shake = Some(Some(from));
                    self.aside = (at * std::f32::consts::PI * 6.0).sin() * SHAKE_FAR * (1.0 - at);
                }
                true
            }
            None => false,
        };
        self.tree.update(time.dt as f32, time.now, &self.theme) | shaking | moving
    }

    fn layout(&mut self, _: Place, view: &View, text: &mut Text) {
        if self.stale {
            self.tree.set(self.view());
            self.stale = false;
        }
        if self.tree.needs_layout(view) {
            self.tree.layout(view, text, &self.theme);
        }
        if let Some(key) = self.focus.take() {
            self.tree.focus_key(key);
        }
        if self.status_scale != view.scale {
            self.status_scale = view.scale;
            self.host_line = None;
            self.bat_line = None;
        }
        if self.host_line.is_none()
            && let Some(host) = &self.host
        {
            let style = Style {
                size: 13.0,
                weight: 500.0,
                ..Style::default()
            };
            self.host_line = Some(text.layout(host, &style, view.scale, None, true));
        }
        match self.battery {
            Power::Battery(bat) => {
                let pct = format!("{:.0}%", bat.percentage);
                if self.bat_line.as_ref().is_none_or(|(old, _)| *old != pct) {
                    let style = Style {
                        size: 13.0,
                        weight: 500.0,
                        tabular: true,
                        ..Style::default()
                    };
                    let paragraph = text.layout(&pct, &style, view.scale, None, true);
                    self.bat_line = Some((pct, paragraph));
                }
            }
            _ => self.bat_line = None,
        }
    }

    fn render(&self, _: Place, frame: &mut Frame) {
        let view = frame.view();
        let full = Rect::new(0.0, 0.0, view.width, view.height);
        let ground = self.theme.colors.surface_container_lowest;
        frame.fill(full, 0.0, ground);
        if let Some(backdrop) = &self.backdrop {
            frame.alpha(self.backdrop_alpha);
            frame.image(backdrop, full, 0.0);
            frame.alpha(1.0);
            frame.fill(full, 0.0, ground.alpha(0.45 * self.backdrop_alpha));
        }
        let out_t = self.outro.clamp(0.0, 1.0);
        let out_e = out_t * out_t * (3.0 - 2.0 * out_t);
        frame.alpha((1.0 - out_e) * self.user_fade);
        frame.set_offset(self.aside + self.user_shift, -24.0 * out_e);
        self.tree.paint(frame, &self.theme);
        // Top-right status: hostname, charging bolt, battery gauge, and percentage.
        let top = 24.0;
        let mut rx = view.width - 28.0;
        let mut row_h = self.host_line.as_ref().map_or(16.0, Paragraph::height);
        if let (Some((_, bat_line)), Power::Battery(bat)) = (&self.bat_line, self.battery) {
            row_h = row_h.max(bat_line.height());
            let plugged = matches!(bat.charge, Charge::Charging | Charge::Full | Charge::Holding);
            let tint = if bat.percentage <= 15.0 && !plugged {
                self.theme.colors.error
            } else {
                self.theme.colors.on_surface_variant
            };
            rx -= bat_line.width();
            frame.text(bat_line, rx, top + (row_h - bat_line.height()) / 2.0, tint);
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
        if let Some(host) = &self.host_line {
            rx -= host.width();
            frame.text(
                host,
                rx,
                top + (row_h - host.height()) / 2.0,
                self.theme.colors.on_surface_variant,
            );
        }
        // Circular submit arrow and eye toggle inside the right end of the
        // password pill, matching the lock screen (hidden while the session
        // popup covers it).
        let menu_open = self.tree.state_of("session").is_some_and(|s| s.value.value > 0.01);
        if !menu_open && let Some(field) = self.tree.rect_of("answer") {
            let colors = &self.theme.colors;
            let submit = (field.h - 14.0).clamp(28.0, 36.0);
            let btn = Rect::new(
                field.right() - 7.0 - submit,
                field.y + (field.h - submit) / 2.0,
                submit,
                submit,
            );
            self.submit_rect.set(Some(btn));
            let active = !self.answer.is_empty() || self.asked.is_some();
            let bg = if active {
                colors.primary.alpha(0.88)
            } else {
                colors.on_surface.alpha(0.10)
            };
            let fg = if active {
                colors.on_primary
            } else {
                colors.on_surface_variant
            };
            frame.fill(btn, submit / 2.0, bg);
            let arrow = 18.0;
            frame.icon(
                "arrow-right",
                Rect::new(
                    btn.x + (btn.w - arrow) / 2.0,
                    btn.y + (btn.h - arrow) / 2.0,
                    arrow,
                    arrow,
                ),
                fg,
            );
            let secret = self.question.as_ref().is_none_or(|(ask, _)| *ask == Ask::Secret);
            if secret {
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
                    colors.on_surface_variant.alpha(if self.reveal { 0.95 } else { 0.65 }),
                );
            } else {
                self.eye_rect.set(None);
            }
        } else {
            self.submit_rect.set(None);
            self.eye_rect.set(None);
        }
        if let Some(av) = self.tree.rect_of("avatar") {
            let refused = self.told.iter().any(|(wrong, _)| *wrong);
            let checking = self.asked.is_some();
            let ring_color = if refused {
                self.theme.colors.error
            } else if checking {
                self.theme.colors.primary
            } else {
                self.theme.colors.on_surface.alpha(0.22)
            };
            frame.ring(av, av.h / 2.0, if refused || checking { 2.0 } else { 1.5 }, ring_color);
        }
        if let Some((what, since)) = &self.armed {
            let rect = match what {
                Armed::Power(at) => self.tree.rect_of(("power", *at)),
                Armed::Firmware => self.tree.rect_of("power-firmware"),
                Armed::BootEntry(..) => None,
            };
            if let Some(rect) = rect {
                let left = (1.0 - ((self.now - *since) / ARM_FOR) as f32).clamp(0.0, 1.0);
                let ring = rect.grow(3.0);
                frame.ring(
                    ring,
                    ring.h / 2.0,
                    2.0,
                    self.theme.colors.primary.alpha(0.35 + 0.65 * left),
                );
            }
        }
        frame.set_offset(0.0, 0.0);
        frame.alpha(1.0);
        let veil = self.curtain.max(out_e * out_e).max(self.idle_alpha);
        if veil > 0.001 {
            frame.fill(full, 0.0, Color([0.0, 0.0, 0.0, veil]));
        }
    }

    // The compositor closing it changes nothing: only a login ends it.
    fn closed(&mut self, _: &mut Ui<Self>, _: Place) {}
}

impl crate::ipc::Answer for Greeter {
    fn answer(&mut self, ui: &mut Ui<Self>, words: &[String]) -> Result<Value, String> {
        let rect = |key: &str| self.tree.rect_of(key).map(|r| [r.x, r.y, r.w, r.h]);
        match words.first().map(String::as_str) {
            Some("ping") => Ok(json!("pong")),
            Some("stats") => {
                let stats = ui.stats();
                Ok(json!({ "wakeups": stats.wakeups, "frames": stats.frames }))
            }
            Some("dump") => Ok(json!({
                "user": self.user,
                "users": self.users.len(),
                "sessions": self.sessions.iter().map(|session| json!({
                    "id": session.id,
                    "name": session.name,
                    "exec": session.exec,
                })).collect::<Vec<_>>(),
                "session": self.session.and_then(|at| self.sessions.get(at)).map(|session| session.id.clone()),
                "question": self.question.as_ref().map(|(ask, text)| json!({
                    "ask": format!("{ask:?}").to_lowercase(),
                    "text": text,
                })),
                "typed": self.answer.chars().count(),
                "told": self.told.iter().map(|(wrong, text)| json!({ "wrong": wrong, "text": text })).collect::<Vec<_>>(),
                "waiting": self.asked.is_some(),
                "connected": self.requests.is_some(),
                "refused": self.refused,
                "shaking": self.shake.is_some(),
                "started": self.started,
                "power": self.power,
                "size": ui.surface_info().first().map(|surface| surface.size),
                "rects": {
                    "clock": rect("clock"),
                    "card": rect("card"),
                    "user": rect("user"),
                    "answer": rect("answer"),
                    "session": rect("session"),
                    "powers": rect("powers"),
                },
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
    fn a_session_is_its_name_and_its_command_in_words() {
        let entry = "[Desktop Entry]\nName=Zyxw One\nExec=zyxw-session --flag \"two words\"\nDesktopNames=zyxw;other;\nType=Application\n\n[Other]\nName=Not this\n";
        let session = session("zyxw-one", entry).unwrap();
        assert_eq!(session.name, "Zyxw One");
        assert_eq!(session.exec, ["zyxw-session", "--flag", "two words"]);
        assert_eq!(
            session.env(),
            [
                "XDG_SESSION_TYPE=wayland",
                "XDG_SESSION_DESKTOP=zyxw-one",
                "XDG_CURRENT_DESKTOP=zyxw:other"
            ]
        );
    }

    #[test]
    fn a_session_hidden_or_with_no_command_is_none() {
        assert!(session("a", "[Desktop Entry]\nName=A\nExec=a\nNoDisplay=true\n").is_none());
        assert!(session("a", "[Desktop Entry]\nName=A\nExec=a\nHidden=true\n").is_none());
        assert!(session("a", "[Desktop Entry]\nName=A\n").is_none());
        // Nameless, it goes by its file's name.
        assert_eq!(session("a", "[Desktop Entry]\nExec=a\n").unwrap().name, "a");
    }

    #[test]
    fn people_are_those_numbered_so_with_a_shell() {
        let passwd = "root:x:0:0:root:/root:/bin/sh\n\
            ann:x:1000:100:Ann:/home/ann:/bin/sh\n\
            daemon:x:1001:100::/var/empty:/sbin/nologin\n\
            off:x:1002:100::/home/off:/bin/false\n\
            bob:x:1003:100::/home/bob:/run/current-system/sw/bin/fish\n\
            nobody:x:65534:65534::/var/empty:/bin/sh\n\
            broken line\n";
        assert_eq!(users(passwd), ["ann", "bob"]);
    }

    #[test]
    fn sessions_come_from_every_directory_by_name_the_first_of_an_id_kept() {
        let dir = std::env::temp_dir().join(format!("yokoso-greeter-test-{}", std::process::id()));
        let (first, second) = (dir.join("a/wayland-sessions"), dir.join("b/wayland-sessions"));
        std::fs::create_dir_all(&first).unwrap();
        std::fs::create_dir_all(&second).unwrap();
        std::fs::write(first.join("zyxw-b.desktop"), "[Desktop Entry]\nName=Beta\nExec=beta\n").unwrap();
        std::fs::write(
            second.join("zyxw-b.desktop"),
            "[Desktop Entry]\nName=Shadowed\nExec=no\n",
        )
        .unwrap();
        std::fs::write(
            second.join("zyxw-a.desktop"),
            "[Desktop Entry]\nName=alpha\nExec=alpha\n",
        )
        .unwrap();
        std::fs::write(second.join("notes.txt"), "[Desktop Entry]\nName=No\nExec=no\n").unwrap();
        let found = sessions(&[first, second, dir.join("none")]);
        let _ = std::fs::remove_dir_all(&dir);
        let names: Vec<&str> = found.iter().map(|session| session.name.as_str()).collect();
        assert_eq!(names, ["alpha", "Beta"]);
    }

    #[test]
    fn parses_bootctl_json_entries() {
        let raw = r#"[
            {"id":"nixos-generation-42.conf","title":"NixOS","showTitle":"NixOS (Gen 42)"},
            {"id":"windows.conf","title":"Windows Boot Manager"},
            {"id":"","title":"Ignored"}
        ]"#;
        assert_eq!(
            power::parse_boot_entries(raw),
            vec![
                ("nixos-generation-42.conf".into(), "NixOS (Gen 42)".into()),
                ("windows.conf".into(), "Windows Boot Manager".into()),
            ]
        );
    }
}
