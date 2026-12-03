//! The authentication dialog: what polkit's authority asks to have someone
//! authenticated for, in the middle of a screen, over all of it, the keys
//! its own. It says what is asked and for which action, who authenticates
//! (a choice where several may), and takes what polkit's helper asks for:
//! a password, most of the time. Wrong, it says so and asks again; Escape
//! or Cancel gives the request up. Requests wait their turn, one shown at
//! a time.

use std::{collections::VecDeque, time::Duration};

use serde_json::{Value, json};
use yokoso_ui::{
    Rect,
    app::{Anchor, Frame, KeyboardInteractivity, Layer, LayerSpec, OutputId, Ui, View},
    calloop::timer::{TimeoutAction, Timer},
    el::{ButtonStyle, Edges, El, Ink, Size, Type},
    input::{Input, KeyState, Keysym},
    text::Text,
    theme::Theme,
};

use super::{Bar, Message, Place};
use crate::{
    panel::Panel,
    polkit::{self, Line, Reply, Request, Said, Session},
};

/// Its width, the strip it grows out of, and the room around its content.
const WIDTH: f32 = 440.0;
const STRIP: f32 = 56.0;
const PAD: f32 = 20.0;
/// How tall it is taken to be until it is laid out once and measured.
const TALL: f32 = 250.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Typed(String),
    Submit,
    Cancel,
    /// Who authenticates, by their place among those who may.
    User(usize),
}

/// A request and where its end is told.
struct Asked {
    request: Request,
    reply: Reply,
}

#[derive(Default)]
pub struct Auth {
    pub panel: Panel<Msg>,
    /// The requests there are: the first is the one shown.
    queue: VecDeque<Asked>,
    /// Who authenticates, among the first's users.
    user: usize,
    typed: String,
    /// The helper running for this try, and the number it was started
    /// with: lines of one before it are not for this try.
    session: Option<Session>,
    serial: u64,
    /// A helper is to be started: for the shell to do, as its lines come
    /// back to it.
    start: bool,
    /// What the helper asks for now, and whether it shows as typed.
    prompt: Option<(String, bool)>,
    /// What is said under the field, and whether it is an error.
    note: Option<(String, bool)>,
    /// Answered, the helper not heard of since.
    checking: bool,
    /// This try was answered at least once: failing, it was a wrong
    /// password, not a helper that won't ask.
    answered: bool,
    /// No helper to ask: only giving up is left.
    broken: bool,
    /// Each try's field is a new one, empty.
    round: u32,
    stale: bool,
    focus: bool,
    /// Laid out anew: its height is measured once more.
    measure: bool,
    tall: f32,
    view: (f32, f32),
}

impl Auth {
    /// Where it is on a screen `width` by `height`: the strip it grows out
    /// of, and all of it, a little above the middle.
    fn rects(&self) -> (Rect, Rect) {
        let (width, height) = self.view;
        let tall = if self.tall > 0.0 { self.tall } else { TALL };
        let x = ((width - WIDTH) / 2.0).max(0.0);
        let y = ((height - tall) * 0.4).max(0.0);
        (
            Rect::new(x, y, WIDTH.min(width), STRIP.min(tall)),
            Rect::new(x, y, WIDTH.min(width), tall),
        )
    }

    /// A request from the authority: shown now, or after those before it.
    pub fn begin(&mut self, request: Request, reply: Reply) {
        self.queue.push_back(Asked { request, reply });
        if self.queue.len() == 1 {
            self.show_first();
        }
    }

    /// The authority takes the request `cookie` names back.
    pub fn cancel(&mut self, cookie: &str) {
        let Some(at) = self.queue.iter().position(|asked| asked.request.cookie == cookie) else {
            return;
        };
        self.queue.remove(at);
        if at == 0 {
            self.show_first();
        }
    }

    /// Every request given up: there is nowhere to show them.
    pub fn give_up_all(&mut self) {
        while self.queue.front().is_some() {
            self.finish(false);
        }
    }

    /// The first request ends, authenticated or given up; the next shows.
    fn finish(&mut self, authenticated: bool) {
        if let Some(asked) = self.queue.pop_front() {
            let _ = asked.reply.try_send(authenticated);
        }
        self.show_first();
    }

    /// The first request anew, from its first user; none left, it closes.
    fn show_first(&mut self) {
        self.user = 0;
        self.note = None;
        self.again();
        if self.queue.is_empty() {
            self.start = false;
        }
    }

    /// A new try for the first request: a helper of its own, an empty field.
    fn again(&mut self) {
        self.session = None;
        self.serial += 1;
        self.start = !self.queue.is_empty();
        polkit::wipe(&mut self.typed);
        self.prompt = None;
        self.checking = false;
        self.answered = false;
        self.broken = false;
        self.round += 1;
        self.stale = true;
        self.focus = true;
        self.measure = true;
    }

    /// The helper to start, once: its number, the user, the cookie.
    pub fn take_start(&mut self) -> Option<(u64, String, String)> {
        if !std::mem::take(&mut self.start) {
            return None;
        }
        let request = &self.queue.front()?.request;
        let user = request.users.get(self.user)?.clone();
        Some((self.serial, user, request.cookie.clone()))
    }

    /// The helper started for the try numbered `serial`.
    pub fn started(&mut self, serial: u64, session: Session) {
        if serial == self.serial {
            self.session = Some(session);
        }
    }

    /// A line of the helper started with `serial`.
    pub fn heard(&mut self, serial: u64, line: Line) {
        if serial != self.serial || self.queue.is_empty() {
            return;
        }
        self.stale = true;
        self.measure = true;
        match line {
            Line::Prompt { text, echo } => {
                self.prompt = Some((text, echo));
                self.checking = false;
                self.focus = true;
            }
            Line::Info(text) => self.note = Some((text, false)),
            Line::Error(text) => self.note = Some((text, true)),
            Line::Success => self.finish(true),
            Line::Failure if self.answered => {
                self.again();
                self.note = Some(("Wrong password, try again".into(), true));
            }
            Line::Failure => {
                // It never asked: asking again would only fail again.
                self.session = None;
                self.broken = true;
                self.checking = false;
                if !self.note.as_ref().is_some_and(|(_, error)| *error) {
                    self.note = Some(("Authentication is not possible now".into(), true));
                }
            }
            Line::Gone(why) => {
                self.session = None;
                self.broken = true;
                self.checking = false;
                self.note = Some((why, true));
            }
        }
    }

    /// What is typed goes to the helper, where it waits for it.
    fn submit(&mut self) {
        if self.prompt.is_none() || self.checking || self.broken {
            return;
        }
        let Some(session) = &self.session else { return };
        session.answer(std::mem::take(&mut self.typed));
        self.checking = true;
        self.answered = true;
        self.prompt = None;
        self.note = None;
        self.round += 1;
        self.stale = true;
        self.measure = true;
    }

    /// Whether there is anything to show: its surface is wanted.
    pub fn wanted(&self) -> bool {
        !self.queue.is_empty()
    }

    /// Opens, or closes back into its strip, as there is something to show.
    pub fn settle(&mut self, size: (f32, f32)) {
        self.view = size;
        if self.wanted() != self.panel.open {
            let (button, to) = self.rects();
            self.panel.toggle(button, to);
            self.stale = true;
        }
    }

    /// What the field says while it is empty: what the helper asks for,
    /// without the colon it ends with.
    fn asks(&self) -> String {
        match &self.prompt {
            Some((text, _)) if !text.trim_end_matches([':', ' ']).is_empty() => {
                text.trim_end_matches([':', ' ']).to_owned()
            }
            _ => "Password".into(),
        }
    }

    fn view(&self) -> El<Msg> {
        let Some(asked) = self.queue.front() else {
            return El::column(0.0, vec![]);
        };
        let request = &asked.request;
        let head = El::row(
            12.0,
            vec![
                El::icon("shield")
                    .ink(Ink::Primary)
                    .width(Size::Fixed(28.0))
                    .height(Size::Fixed(28.0)),
                El::column(
                    6.0,
                    vec![
                        El::text("Authentication required", Type::Title),
                        El::text(&request.message, Type::Body).width(Size::Fill(1.0)),
                        El::text(&request.action, Type::Small)
                            .ink(Ink::OnSurfaceVariant)
                            .ellipsis()
                            .width(Size::Fill(1.0)),
                    ],
                )
                .width(Size::Fill(1.0)),
            ],
        )
        .width(Size::Fill(1.0));
        let who = if request.users.len() > 1 {
            El::row(
                6.0,
                request
                    .users
                    .iter()
                    .enumerate()
                    .map(|(at, user)| {
                        El::press(0.0, vec![El::text(user, Type::Label)], Some(Msg::User(at)))
                            .selected(at == self.user)
                            .padding(Edges::xy(12.0, 6.0))
                            .key(("user", at))
                    })
                    .collect(),
            )
        } else {
            El::text(
                format!("As {}", request.users.first().map_or("", String::as_str)),
                Type::Small,
            )
            .ink(Ink::OnSurfaceVariant)
        };
        let mut field = El::field(self.typed.clone(), self.asks(), Some(Msg::Typed))
            .on_submit(Msg::Submit)
            .invalid(self.note.as_ref().is_some_and(|(_, error)| *error) && !self.broken)
            .width(Size::Fill(1.0))
            .key(("answer", self.round));
        if !self.prompt.as_ref().is_some_and(|(_, echo)| *echo) {
            field = field.password();
        }
        let (says, error) = match &self.note {
            Some((text, error)) => (text.as_str(), *error),
            None if self.checking => ("Checking", false),
            None => ("", false),
        };
        let note = El::text(says, Type::Small)
            .ink(if error { Ink::Error } else { Ink::OnSurfaceVariant })
            .width(Size::Fill(1.0))
            .key("note");
        let ready = self.prompt.is_some() && !self.checking && !self.broken;
        let buttons = El::row(
            8.0,
            vec![
                El::spacer().height(Size::Fixed(1.0)),
                El::button("Cancel", ButtonStyle::Text, Some(Msg::Cancel)).key("cancel"),
                El::button("Authenticate", ButtonStyle::Filled, ready.then_some(Msg::Submit)).key("authenticate"),
            ],
        )
        .width(Size::Fill(1.0));
        let all = El::column(12.0, vec![head, who, field, note, buttons])
            .padding(Edges::all(PAD))
            .width(Size::Fill(1.0))
            .key("auth");
        // In a column that fills the panel, so that its own height is what it
        // holds: the panel is then made as tall.
        El::column(0.0, vec![all])
            .width(Size::Fill(1.0))
            .height(Size::Fill(1.0))
    }

    /// Input on its surface: true where it is to be drawn again. Escape
    /// gives the request up; a press beside it does nothing, as it is not
    /// to be lost to a stray click.
    pub fn input(&mut self, input: &Input) -> bool {
        if let Input::Key(key) = input
            && key.state != KeyState::Released
            && key.keysym == Keysym::Escape
        {
            self.finish(false);
            return true;
        }
        let response = self.panel.tree.input(input);
        let mut redraw = response.redraw;
        for message in response.messages {
            redraw = true;
            match message {
                Msg::Typed(mut text) => {
                    std::mem::swap(&mut self.typed, &mut text);
                    polkit::wipe(&mut text);
                    // The field is built again with what it holds now: its
                    // caret is kept within that.
                    self.stale = true;
                }
                Msg::Submit => self.submit(),
                Msg::Cancel => self.finish(false),
                Msg::User(at) => {
                    if at != self.user {
                        self.user = at;
                        self.note = None;
                        self.again();
                    }
                }
            }
        }
        redraw
    }

    pub fn update(&mut self, dt: f32, now: f64, theme: &Theme) -> bool {
        self.panel.update(dt, now, theme)
    }

    pub fn wake(&self) -> Option<Duration> {
        self.panel.wake()
    }

    pub fn layout(&mut self, view: &View, text: &mut Text, theme: &Theme) {
        self.view = (view.width, view.height);
        let field = ("answer", self.round);
        // Closing, it keeps what it showed till it is gone.
        if self.stale && self.wanted() {
            let content = self.view();
            self.panel.set(content);
        }
        self.stale = false;
        self.panel.layout(view, text, theme);
        // As tall as what it holds: known only once that is laid out.
        if std::mem::take(&mut self.measure)
            && self.panel.open
            && let Some(rect) = self.panel.tree.rect_of("auth")
            && (rect.h - self.tall).abs() > 0.5
        {
            self.tall = rect.h;
            let (button, to) = self.rects();
            self.panel.resize(button, to);
            self.panel.layout(view, text, theme);
        }
        if self.focus && self.panel.tree.rect_of(field).is_some() {
            self.panel.tree.focus_key(field);
            self.focus = false;
        }
    }

    pub fn render(&self, frame: &mut Frame, theme: &Theme) {
        self.panel.render_with_opacity(frame, theme, 1.0);
    }

    /// What `msg dump` says of it: never what is typed, only how much.
    pub fn dump(&self) -> Value {
        let shape = self.panel.shape();
        let request = self.queue.front().map(|asked| &asked.request);
        let rect = |key: &str| {
            self.panel
                .tree
                .rect_of(key)
                .map(|rect| json!([rect.x, rect.y, rect.w, rect.h]))
        };
        json!({
            "open": self.panel.open,
            "waiting": self.queue.len(),
            "cookie": request.map(|request| request.cookie.clone()),
            "action": request.map(|request| request.action.clone()),
            "message": request.map(|request| request.message.clone()),
            "users": request.map(|request| request.users.clone()),
            "user": request.and_then(|request| request.users.get(self.user).cloned()),
            "prompt": self.prompt.as_ref().map(|(text, _)| text.clone()),
            "echo": self.prompt.as_ref().is_some_and(|(_, echo)| *echo),
            "note": self.note.as_ref().map(|(text, _)| text.clone()),
            "error": self.note.as_ref().is_some_and(|(_, error)| *error),
            "checking": self.checking,
            "broken": self.broken,
            "typed": self.typed.chars().count(),
            "shape": [shape.x, shape.y, shape.w, shape.h],
            "cancel": rect("cancel"),
            "authenticate": rect("authenticate"),
            "users_at": request.map(|request| (0..request.users.len()).map(|at| {
                self.panel.tree.rect_of(("user", at)).map(|rect| json!([rect.x, rect.y, rect.w, rect.h]))
            }).collect::<Vec<_>>()),
        })
    }
}

/// The shell's side of it: what the authority and the helper say goes to
/// the dialog, and its surface comes and goes with what it has to show.
impl Bar {
    pub(super) fn polkit_said(&mut self, ui: &mut Ui<Self>, said: Said) {
        match said {
            Said::Begin(request, reply) => {
                // The keys are the dialog's from now on.
                if self.launcher.panel.open {
                    self.launcher_close(ui);
                }
                self.auth.begin(request, reply);
            }
            Said::Cancel(cookie) => self.auth.cancel(&cookie),
            Said::Helper(serial, line) => self.auth.heard(serial, line),
        }
        self.auth_settle(ui);
        if let Some(output) = self.auth_on {
            ui.dirty(Place::Auth(output));
        }
    }

    pub(super) fn auth_input(&mut self, ui: &mut Ui<Self>, key: Place, input: &Input) {
        if self.auth.input(input) {
            ui.dirty(key);
        }
        self.auth_settle(ui);
    }

    /// After anything that may have changed it: the helper it wants is
    /// started, its surface opened where there is a request and closed
    /// once there is none.
    fn auth_settle(&mut self, ui: &mut Ui<Self>) {
        if let Some((serial, user, cookie)) = self.auth.take_start() {
            match polkit::helper(&self.config.polkit.helper) {
                Some(source) => {
                    let sender = ui.sender();
                    let session = Session::start(source, user, cookie, move |line| {
                        sender.send(Message::Polkit(Said::Helper(serial, line))).is_ok()
                    });
                    self.auth.started(serial, session);
                }
                None => self.auth.heard(
                    serial,
                    Line::Gone("The system's authentication helper is not installed".into()),
                ),
            }
        }
        let output = self.auth_on.or_else(|| self.focused_output());
        let size = output.and_then(|output| {
            ui.outputs()
                .into_iter()
                .find(|known| known.id == output)
                .map(|known| (known.size.0 as f32, known.size.1 as f32))
        });
        let (Some(output), Some(size)) = (output, size) else {
            // No screen to ask on.
            self.auth.give_up_all();
            return;
        };
        let was = self.auth.panel.open;
        self.auth.settle(size);
        let open = self.auth.panel.open;
        if open {
            self.auth_on = Some(output);
        }
        if was != open {
            // The keys are its own while it is open, and no longer.
            ui.refresh_surfaces();
            ui.dirty(Place::Auth(output));
        }
        if was && !open {
            // Its surface goes once it has shrunk away.
            let _ = ui
                .handle()
                .insert_source(Timer::from_duration(Duration::from_millis(50)), move |_, _, app| {
                    let auth = &app.shell.auth;
                    if auth.panel.open {
                        TimeoutAction::Drop
                    } else if auth.panel.visible() {
                        TimeoutAction::ToDuration(Duration::from_millis(50))
                    } else {
                        app.shell.auth_on = None;
                        app.ui.refresh_surfaces();
                        TimeoutAction::Drop
                    }
                });
        }
    }
}

/// Its surface on `output`: over all of the screen, the keys its own while
/// it is open; closing, it gives them back at once.
pub fn layer(output: OutputId, open: bool) -> LayerSpec {
    LayerSpec {
        output,
        layer: Layer::Overlay,
        anchor: Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
        size: (0, 0),
        margin: (0, 0, 0, 0),
        exclusive_zone: -1,
        keyboard: if open {
            KeyboardInteractivity::Exclusive
        } else {
            KeyboardInteractivity::None
        },
        namespace: "yokoso-auth".into(),
        through: false,
    }
}
