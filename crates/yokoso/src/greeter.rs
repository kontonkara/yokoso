//! The greeter: the login screen greetd runs, `yokoso greeter`, a window
//! over the whole screen of a kiosk compositor. The clock, who logs in, what
//! greetd asks (a password, as a rule), the session to start, and suspend,
//! restart and power off. A wrong answer shakes it, says so and starts over;
//! the right one starts the session and the greeter is gone.

use std::{
    path::{Path, PathBuf},
    sync::mpsc,
    time::Duration,
};

use serde_json::{Value, json};
use yokoso_ui::{
    Rect,
    app::{Frame, FrameTime, Output, Shell, Spec, Ui, View, WindowSpec},
    calloop::timer::{TimeoutAction, Timer},
    el::{Align, ButtonStyle, CardStyle, Edges, El, Ink, Size, Type, tree::Tree},
    image::Image,
    input::Input,
    motion::Mode,
    picture::Picture,
    text::Text,
    theme::Theme,
};

use crate::{
    face, files,
    greetd::{Ask, Failure, Request, Response},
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
    /// What logind lets be done: suspend, restart, power off.
    Power([bool; 3]),
    /// Blurred wallpaper backdrop, when configured and readable.
    Backdrop(Option<Picture>),
    /// Circular avatar for the currently selected user.
    Avatar(String, Option<Picture>),
}

/// What its elements tell it.
#[derive(Clone, Debug)]
pub enum Msg {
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

    async fn manager(bus: &Connection) -> zbus::Result<Proxy<'static>> {
        Proxy::new(
            bus,
            "org.freedesktop.login1",
            "/org/freedesktop/login1",
            "org.freedesktop.login1.Manager",
        )
        .await
    }

    /// Whether logind lets each be done, without asking who it is.
    pub fn can() -> [bool; 3] {
        zbus::block_on(async {
            let mut can = [false; 3];
            let Ok(bus) = Connection::system().await else {
                return can;
            };
            let Ok(manager) = manager(&bus).await else {
                return can;
            };
            for (at, (ask, _)) in WORDS.iter().enumerate() {
                let answer: zbus::Result<String> = manager.call(*ask, &()).await;
                can[at] = answer.is_ok_and(|answer| answer == "yes");
            }
            can
        })
    }

    pub fn act(at: usize) -> zbus::Result<()> {
        zbus::block_on(async {
            let bus = Connection::system().await?;
            manager(&bus).await?.call_method(WORDS[at].1, &(false,)).await?;
            Ok(())
        })
    }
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
    /// A wrong answer's shake: when it began, once a frame has seen it, and
    /// how far aside everything is now.
    shake: Option<Option<f64>>,
    aside: f32,
    /// Wrong answers so far, and whether the session was started.
    refused: u32,
    started: bool,
    /// The element the keys go to after the next layout.
    focus: Option<&'static str>,
    /// Configured wallpaper path and its blurred backdrop.
    wallpaper_path: String,
    backdrop: Option<Image>,
    /// Avatar of the active user, if readable from AccountsService.
    avatar: Option<Picture>,
}

impl Greeter {
    pub fn new(config: &crate::config::Config) -> Self {
        let greeter = &config.greeter;
        let (last_user, last_session) = remembered();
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
        // The clock is its headline, and larger than one elsewhere.
        let mut theme = config.theme();
        theme.sizes.headline = 72.0;
        Self {
            theme,
            tree: Tree::default(),
            stale: true,
            show_users: greeter.show_users,
            users,
            focus: Some(if user.is_empty() { "user" } else { "answer" }),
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
            shake: None,
            aside: 0.0,
            refused: 0,
            started: false,
            wallpaper_path: config.wallpaper.path.clone(),
            backdrop: None,
            avatar: None,
        }
    }

    /// Its threads started: greetd's, logind asked once, and the clock's
    /// minute. The login begins for the user there is.
    pub fn start(ui: &mut Ui<Self>, shell: &mut Self) {
        ui.fullscreen(Place::Screen);
        let sender = ui.sender();
        match crate::greetd::connect(move |answer| sender.send(Message::Greetd(answer)).is_ok()) {
            Ok(requests) => shell.requests = Some(requests),
            Err(error) => shell.told.push((true, error)),
        }
        let sender = ui.sender();
        let asked = std::thread::Builder::new().name("logind".into()).spawn(move || {
            let _ = sender.send(Message::Power(power::can()));
        });
        if let Err(error) = asked {
            tracing::warn!(%error, "no thread for logind");
        }
        let wall = (!shell.wallpaper_path.is_empty()).then(|| files::root(&shell.wallpaper_path));
        let user = shell.user.trim().to_owned();
        let bg = shell.theme.colors.surface;
        let sender = ui.sender();
        let _ = std::thread::Builder::new().name("greeter-art".into()).spawn(move || {
            if !user.is_empty() {
                let av = face::avatar(&user, None);
                let _ = sender.send(Message::Avatar(user, av));
            }
            if let Some(path) = wall {
                let pic = face::backdrop(&path, (1280, 720), bg);
                let _ = sender.send(Message::Backdrop(pic));
            }
        });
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
                ui.quit();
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
            Msg::User(text) => self.user = text,
            Msg::Begin => {
                self.told.clear();
                self.restart();
            }
            Msg::Pick(at) => {
                if let Some(user) = self.users.get(at) {
                    self.user = user.clone();
                    self.told.clear();
                    self.restart();
                }
            }
            Msg::Answer(text) => self.answer = text,
            Msg::Send => {
                if self.question.is_some() && self.asked.is_none() {
                    self.told.clear();
                    let response = Some(std::mem::take(&mut self.answer));
                    self.question = None;
                    self.ask(Request::PostAuthMessageResponse { response }, Asked::Answer);
                }
            }
            Msg::Session(at) => self.session = Some(at).filter(|at| *at < self.sessions.len()),
            Msg::Power(at) => {
                if self.power.get(at) == Some(&true) {
                    let done = std::thread::Builder::new().name("logind".into()).spawn(move || {
                        if let Err(error) = power::act(at) {
                            tracing::warn!(%error, "logind refused");
                        }
                    });
                    if let Err(error) = done {
                        tracing::warn!(%error, "no thread for logind");
                    }
                }
            }
        }
        self.stale = true;
    }

    fn view(&self) -> El<Msg> {
        let sizes = &self.theme.sizes;
        let now = chrono::Local::now();
        let user = El::field(&self.user, "User", Some(Msg::User))
            .on_submit(Msg::Begin)
            .width(Size::Fill(1.0))
            .key("user");
        let user = if self.show_users && self.users.len() > 1 {
            let chosen = self.users.iter().position(|user| *user == self.user.trim());
            El::row(
                sizes.gap,
                vec![
                    user,
                    El::menu(self.users.clone(), chosen, "Users", Some(Msg::Pick)).key("users"),
                ],
            )
        } else {
            user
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
        let answer = if secret { answer.password() } else { answer };
        let avatar = if let Some(pic) = &self.avatar {
            El::picture(pic.clone())
                .width(Size::Fixed(72.0))
                .height(Size::Fixed(72.0))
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
            .width(Size::Fixed(72.0))
            .height(Size::Fixed(72.0));
            El::card(CardStyle::Filled, None, 0.0, vec![badge])
                .width(Size::Fixed(72.0))
                .height(Size::Fixed(72.0))
        };
        let avatar_row = El::row(0.0, vec![El::spacer(), avatar, El::spacer()]).width(Size::Fill(1.0));
        let mut lines = vec![avatar_row, user, answer];
        lines.extend(self.told.iter().map(|(wrong, text)| {
            El::text(text.clone(), Type::Small).ink(if *wrong { Ink::Error } else { Ink::OnSurfaceVariant })
        }));
        let names = self.sessions.iter().map(|session| session.name.clone()).collect();
        lines.push(
            El::menu(names, self.session, "No session", Some(Msg::Session))
                .width(Size::Fill(1.0))
                .key("session"),
        );
        let power = ["Suspend", "Restart", "Power off"]
            .into_iter()
            .enumerate()
            .map(|(at, name)| {
                El::button(name, ButtonStyle::Text, self.power[at].then_some(Msg::Power(at))).key(("power", at))
            })
            .collect();
        El::column(
            sizes.gap,
            vec![
                El::spacer(),
                El::text(now.format("%H:%M").to_string(), Type::Headline)
                    .weight(600.0)
                    .tabular()
                    .rolling()
                    .key("clock"),
                El::text(now.format("%A, %-d %B").to_string(), Type::Title).ink(Ink::OnSurfaceVariant),
                El::column(sizes.gap, lines)
                    .padding(Edges::xy(0.0, sizes.pad))
                    .width(Size::Fixed(360.0))
                    .key("card"),
                El::spacer(),
                El::row(sizes.gap, power).key("powers"),
            ],
        )
        .stagger()
        .align(Align::Center)
        .padding(Edges::all(sizes.pad * 2.0))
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
            Message::Power(power) => self.power = power,
            Message::Backdrop(Some(pic)) => match ui.image(&pic) {
                Ok(image) => self.backdrop = Some(image),
                Err(error) => tracing::warn!(%error, "greeter backdrop not uploaded"),
            },
            Message::Backdrop(None) => {}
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
        self.tree.wake()
    }

    fn update(&mut self, _: Place, time: &FrameTime) -> bool {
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
        self.tree.update(time.dt as f32, time.now, &self.theme) | shaking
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
    }

    fn render(&self, _: Place, frame: &mut Frame) {
        let view = frame.view();
        let full = Rect::new(0.0, 0.0, view.width, view.height);
        frame.fill(full, 0.0, self.theme.colors.surface);
        if let Some(backdrop) = &self.backdrop {
            frame.image(backdrop, full, 0.0);
            frame.fill(full, 0.0, self.theme.colors.surface.alpha(0.45));
        }
        frame.set_offset(self.aside, 0.0);
        self.tree.paint(frame, &self.theme);
        frame.set_offset(0.0, 0.0);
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
}
