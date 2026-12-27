//! The session menu: in the middle of a screen, a row of large buttons to
//! lock, log out, suspend, hibernate, restart or power off. The arrows and
//! Tab move the choice, an action's first letter goes to it, Return does
//! it, Escape closes. Logging out, restarting and powering off ask once in
//! place: a second Return within a few seconds does it; Escape, or moving
//! away, takes the question back. What logind can't do is greyed out, and
//! hibernating shows only where it can.

use std::time::{Duration, Instant};

use serde_json::json;
use yokoso_ui::{
    Rect,
    app::{Anchor, Frame, KeyboardInteractivity, Layer, LayerSpec, Output, Spec, Ui, View},
    calloop::timer::{TimeoutAction, Timer},
    el::{Align, Edges, El, Ink, Size, Type},
    input::{Input, KeyState, Keysym},
    text::Text,
    theme::Theme,
};

use super::{Bar, Message, Place};
pub use crate::config::SessionAction as Action;
use crate::{
    panel::Panel,
    power_actions::{self, Can, Power},
};

/// A button's width and height, the gap between two, the line under them,
/// and the room around it all.
const BUTTON: (f32, f32) = (116.0, 104.0);
const GAP: f32 = 8.0;
const LINE: f32 = 20.0;
const PAD: f32 = 16.0;
/// Icons are drawn this many pixels across.
const ICON: f32 = 36.0;

impl Action {
    pub const ALL: [Action; 6] = [
        Action::Lock,
        Action::Logout,
        Action::Suspend,
        Action::Hibernate,
        Action::Reboot,
        Action::Poweroff,
    ];

    /// As the config and `yokoso msg session` spell it.
    pub fn word(self) -> &'static str {
        match self {
            Action::Lock => "lock",
            Action::Logout => "logout",
            Action::Suspend => "suspend",
            Action::Hibernate => "hibernate",
            Action::Reboot => "reboot",
            Action::Poweroff => "poweroff",
        }
    }

    pub fn from_word(word: &str) -> Option<Action> {
        Action::ALL.into_iter().find(|action| action.word() == word)
    }

    /// As its button says it.
    pub fn label(self) -> &'static str {
        match self {
            Action::Lock => crate::lang::t(crate::lang::Phrase::Lock),
            Action::Logout => crate::lang::t(crate::lang::Phrase::LogOut),
            Action::Suspend => crate::lang::t(crate::lang::Phrase::Suspend),
            Action::Hibernate => crate::lang::t(crate::lang::Phrase::Hibernate),
            Action::Reboot => crate::lang::t(crate::lang::Phrase::Restart),
            Action::Poweroff => crate::lang::t(crate::lang::Phrase::PowerOff),
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Action::Lock => "lock",
            Action::Logout => "logout",
            Action::Suspend => "sleep",
            Action::Hibernate => "hibernate",
            Action::Reboot => "restart",
            Action::Poweroff => "power",
        }
    }

    /// Whether it ends the session, and so asks first.
    pub fn dangerous(self) -> bool {
        matches!(self, Action::Logout | Action::Reboot | Action::Poweroff)
    }

    /// What logind does for it; None for what is done here.
    pub fn power(self) -> Option<Power> {
        match self {
            Action::Lock | Action::Logout => None,
            Action::Suspend => Some(Power::Suspend),
            Action::Hibernate => Some(Power::Hibernate),
            Action::Reboot => Some(Power::Reboot),
            Action::Poweroff => Some(Power::Off),
        }
    }

    /// Its first letter, and where that key is, as the kernel numbers it:
    /// it goes by either, so it is found in any layout.
    fn letter(self) -> (char, u32) {
        match self {
            Action::Lock | Action::Logout => ('l', 38),
            Action::Suspend => ('s', 31),
            Action::Hibernate => ('h', 35),
            Action::Reboot => ('r', 19),
            Action::Poweroff => ('p', 25),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Pick(usize),
}

/// What an input came to.
#[derive(Debug, PartialEq)]
pub enum Done {
    Nothing,
    Redraw,
    Close,
    /// To be done, then closed.
    Act(Action),
}

pub struct Session {
    pub panel: Panel<Msg>,
    /// The actions as the config orders them.
    wanted: Vec<Action>,
    /// What logind says it can do.
    can: Can,
    pub chosen: usize,
    /// The action asked about, and until when a second press does it.
    asking: Option<(Action, Instant)>,
    /// Whether the dangerous ones ask, and for how long.
    confirm: bool,
    wait: Duration,
    stale: bool,
    /// The screen's size it was last laid out for.
    view: (f32, f32),
}

impl Default for Session {
    fn default() -> Self {
        Self {
            panel: Panel::default(),
            wanted: Vec::new(),
            can: Can::default(),
            chosen: 0,
            asking: None,
            confirm: true,
            wait: Duration::from_secs(5),
            stale: false,
            view: (0.0, 0.0),
        }
    }
}

impl Session {
    /// The actions it shows: those wanted, each once, hibernating only
    /// where logind says it can.
    pub fn actions(&self) -> Vec<Action> {
        let mut shown: Vec<Action> = Vec::new();
        for action in &self.wanted {
            let hidden = *action == Action::Hibernate && self.can.hibernate != Some(true);
            if !hidden && !shown.contains(action) {
                shown.push(*action);
            }
        }
        shown
    }

    /// Whether `action` can be done now: what logind refused can't.
    pub fn possible(&self, action: Action) -> bool {
        action.power().is_none_or(|power| self.can.of(power) != Some(false))
    }

    /// Where it opens on a screen `width` by `height`: what it grows out
    /// of, and all of it, a little above the middle.
    fn rects(&self, width: f32, height: f32) -> (Rect, Rect) {
        let count = self.actions().len().max(1) as f32;
        let wide = (count * BUTTON.0 + (count - 1.0) * GAP + 2.0 * PAD).min(width);
        let tall = BUTTON.1 + GAP + LINE + 2.0 * PAD;
        let x = ((width - wide) / 2.0).max(0.0);
        let y = ((height - tall) * 0.45).max(0.0);
        (
            Rect::new(x + wide / 4.0, y + tall / 4.0, wide / 2.0, tall / 2.0),
            Rect::new(x, y, wide, tall),
        )
    }

    /// Opens on a screen `size` across and down, as the config has it.
    pub fn open(&mut self, size: (f32, f32), config: &crate::config::Session) {
        self.view = size;
        self.wanted = config.actions.clone();
        self.confirm = config.confirm;
        self.wait = Duration::from_secs_f32(config.confirm_seconds.clamp(1.0, 60.0));
        self.asking = None;
        self.chosen = 0;
        if !self.panel.open {
            let (button, to) = self.rects(size.0, size.1);
            self.panel.toggle(button, to);
        }
        self.stale = true;
    }

    /// Closes back into its middle.
    pub fn close(&mut self) {
        self.asking = None;
        if self.panel.open {
            let (button, to) = self.rects(self.view.0, self.view.1);
            self.panel.toggle(button, to);
        }
    }

    /// What logind can do, as it answered: hibernating may come or go.
    pub fn set_can(&mut self, can: Can) {
        if can == self.can {
            return;
        }
        let before = self.actions();
        let chosen = before.get(self.chosen).copied();
        self.can = can;
        let shown = self.actions();
        self.chosen = chosen
            .and_then(|chosen| shown.iter().position(|action| *action == chosen))
            .unwrap_or(0);
        if self.panel.open {
            // One more or fewer: it grows or shrinks to them.
            if shown.len() != before.len() {
                let (button, to) = self.rects(self.view.0, self.view.1);
                self.panel.resize(button, to);
            }
            self.stale = true;
        }
    }

    /// The action being asked about at `now`, if its time is not up.
    fn asked(&self, now: Instant) -> Option<Action> {
        self.asking.filter(|(_, until)| now < *until).map(|(action, _)| action)
    }

    /// The choice goes to the action `to`: a question about another is
    /// taken back.
    fn choose(&mut self, to: usize) -> Done {
        if to != self.chosen {
            self.chosen = to;
            self.asking = None;
        }
        self.stale = true;
        Done::Redraw
    }

    /// The action `at` pressed at `now`: done, or asked about first.
    fn press(&mut self, at: usize, now: Instant) -> Done {
        let Some(action) = self.actions().get(at).copied() else {
            return Done::Nothing;
        };
        self.choose(at);
        if !self.possible(action) {
            return Done::Redraw;
        }
        if self.confirm && action.dangerous() && self.asked(now) != Some(action) {
            self.asking = Some((action, now + self.wait));
            return Done::Redraw;
        }
        self.asking = None;
        Done::Act(action)
    }

    /// A key at `now`: the choice moved, the action chosen done, or closed.
    fn key(&mut self, keysym: Keysym, code: u32, text: Option<&str>, back: bool, now: Instant) -> Option<Done> {
        let shown = self.actions();
        let count = shown.len().max(1);
        let done = match keysym {
            Keysym::Right | Keysym::Down => self.choose((self.chosen + 1) % count),
            Keysym::Left | Keysym::Up => self.choose((self.chosen + count - 1) % count),
            Keysym::Tab | Keysym::ISO_Left_Tab => {
                let back = back || keysym == Keysym::ISO_Left_Tab;
                self.choose((self.chosen + if back { count - 1 } else { 1 }) % count)
            }
            Keysym::Home => self.choose(0),
            Keysym::End => self.choose(count - 1),
            Keysym::Return | Keysym::KP_Enter | Keysym::space => self.press(self.chosen, now),
            Keysym::Escape if self.asked(now).is_some() => {
                self.asking = None;
                self.stale = true;
                Done::Redraw
            }
            Keysym::Escape => Done::Close,
            _ => {
                // A first letter: the next action of it after the one chosen.
                let typed = text
                    .and_then(|text| text.chars().next())
                    .map(|c| c.to_ascii_lowercase());
                let fits = |action: &Action| {
                    let (letter, key) = action.letter();
                    typed == Some(letter) || (typed.is_none_or(|c| !c.is_ascii_alphabetic()) && code == key)
                };
                let next = (1..=count)
                    .map(|step| (self.chosen + step) % count)
                    .find(|at| shown.get(*at).is_some_and(fits))?;
                self.choose(next)
            }
        };
        Some(done)
    }

    /// Input on its surface: the keys are its own, a press off it closes it.
    pub fn input(&mut self, input: &Input) -> Done {
        let now = Instant::now();
        if let Input::Key(key) = input {
            if key.state == KeyState::Released {
                return Done::Nothing;
            }
            let back = key.mods.shift;
            return self
                .key(key.keysym, key.code, key.text.as_deref(), back, now)
                .unwrap_or(Done::Nothing);
        }
        if let Input::Press { x, y, .. } = input
            && !self.panel.shape().contains(*x, *y)
        {
            return Done::Close;
        }
        let response = self.panel.tree.input(input);
        let mut done = if response.redraw { Done::Redraw } else { Done::Nothing };
        for message in response.messages {
            let Msg::Pick(at) = message;
            done = self.press(at, now);
        }
        done
    }

    /// The line under the buttons: the question, or how it is used.
    fn line(&self, now: Instant) -> String {
        match self.asked(now) {
            Some(action) => format!("{}? Return to confirm", action.label()),
            None => "Arrows or a first letter choose \u{b7} Return does it".into(),
        }
    }

    /// Its content: a button for each action, and the line under them.
    fn content(&self, now: Instant) -> El<Msg> {
        let asked = self.asked(now);
        let buttons = self
            .actions()
            .into_iter()
            .enumerate()
            .map(|(at, action)| {
                let possible = self.possible(action);
                let ink = if asked == Some(action) {
                    Ink::Error
                } else if possible {
                    Ink::OnSurface
                } else {
                    Ink::OnSurfaceVariant
                };
                let face = El::column(
                    10.0,
                    vec![
                        El::icon(action.icon())
                            .ink(if possible { ink } else { Ink::OnSurfaceVariant })
                            .width(Size::Fixed(ICON))
                            .height(Size::Fixed(ICON)),
                        El::text(action.label(), Type::Label).ink(ink),
                    ],
                )
                .align(Align::Center)
                .width(Size::Fill(1.0));
                El::press(0.0, vec![face], possible.then_some(Msg::Pick(at)))
                    .selected(at == self.chosen)
                    .align(Align::Center)
                    .width(Size::Fixed(BUTTON.0))
                    .height(Size::Fixed(BUTTON.1))
                    .key(("action", action.word()))
            })
            .collect();
        let line = El::text(self.line(now), Type::Small)
            .ink(if asked.is_some() {
                Ink::OnSurface
            } else {
                Ink::OnSurfaceVariant
            })
            .ellipsis();
        El::column(
            GAP,
            vec![
                El::row(GAP, buttons).height(Size::Fixed(BUTTON.1)),
                El::row(0.0, vec![line]).height(Size::Fixed(LINE)).align(Align::Center),
            ],
        )
        .align(Align::Center)
        .padding(Edges::all(PAD))
        .width(Size::Fill(1.0))
        .height(Size::Fill(1.0))
    }

    pub fn update(&mut self, dt: f32, now: f64, theme: &Theme) -> bool {
        // A question unanswered in time is taken back.
        if self.asking.is_some_and(|(_, until)| Instant::now() >= until) {
            self.asking = None;
            self.stale = true;
        }
        self.panel.update(dt, now, theme) || self.stale
    }

    /// A frame when the question's time is up, to take it back.
    pub fn wake(&self) -> Option<Duration> {
        let asking = self
            .asking
            .map(|(_, until)| until.saturating_duration_since(Instant::now()) + Duration::from_millis(5));
        match (self.panel.wake(), asking) {
            (Some(panel), Some(asking)) => Some(panel.min(asking)),
            (panel, asking) => panel.or(asking),
        }
    }

    pub fn layout(&mut self, view: &View, text: &mut Text, theme: &Theme) {
        self.view = (view.width, view.height);
        if self.stale {
            let content = self.content(Instant::now());
            self.panel.set(content);
            self.stale = false;
        }
        self.panel.layout(view, text, theme);
    }

    pub fn render(&self, frame: &mut Frame, theme: &Theme) {
        self.panel.render_with_opacity(frame, theme, 1.0);
    }

    /// What `msg dump` says of it.
    pub fn dump(&self) -> serde_json::Value {
        let now = Instant::now();
        let shown = self.actions();
        let shape = self.panel.shape();
        json!({
            "open": self.panel.open,
            "actions": shown.iter().map(|action| action.word()).collect::<Vec<_>>(),
            "possible": shown.iter().filter(|action| self.possible(**action)).map(|action| action.word()).collect::<Vec<_>>(),
            "chosen": shown.get(self.chosen).map(|action| action.word()),
            "asking": self.asked(now).map(Action::word),
            "line": self.line(now),
            "shape": [shape.x, shape.y, shape.w, shape.h],
            "buttons": shown.iter().map(|action| {
                self.panel.tree.rect_of(("action", action.word())).map(|r| [r.x, r.y, r.w, r.h])
            }).collect::<Vec<_>>(),
        })
    }
}

/// Its part of the bar: a power button the menu opens from.
pub fn part(pad: Edges, open: bool) -> El<super::Msg> {
    El::press(
        0.0,
        vec![El::icon("power").ink(Ink::OnSurface)],
        Some(super::Msg::Session),
    )
    .selected(open)
    .key("session")
    .padding(pad)
    .height(Size::Fill(1.0))
    .tooltip(crate::lang::t(crate::lang::Phrase::Session))
}

/// The program a command's first word names: this very one for `yokoso`,
/// wherever it was started from.
fn program(word: &str) -> String {
    if word == "yokoso" {
        std::env::current_exe().map_or_else(|_| word.to_owned(), |exe| exe.display().to_string())
    } else {
        word.to_owned()
    }
}

/// The hub's side of it: the menu asked for, its input, its closing, and
/// the actions done.
impl Bar {
    /// `yokoso session` and `yokoso msg session`: the menu toggled, opened
    /// or closed; or an action done at once, the dangerous ones only with
    /// `--yes` after them.
    pub(super) fn session_answer(&mut self, ui: &mut Ui<Self>, words: &[String]) -> Result<serde_json::Value, String> {
        let wants = match words.first().map(String::as_str) {
            None | Some("toggle") => None,
            Some("open") => Some(true),
            Some("close") => Some(false),
            Some(word) => {
                let action = Action::from_word(word).ok_or_else(|| {
                    format!("toggle, open, close, lock, logout, suspend, hibernate, reboot or poweroff, not {word}")
                })?;
                let yes = words.get(1).is_some_and(|word| word == "--yes");
                if action.dangerous() && !yes {
                    return Err(format!("{word} asks for --yes after it"));
                }
                self.session_do(action);
                return Ok(json!(word));
            }
        };
        self.session_ask(ui, wants);
        Ok(json!(self.session.panel.open))
    }

    /// The menu shown (`Some(true)`), put away, or the other of the two.
    pub(super) fn session_ask(&mut self, ui: &mut Ui<Self>, wants: Option<bool>) {
        if !wants.unwrap_or(!self.session.panel.open) {
            self.session_close(ui);
            return;
        }
        let Some(output) = self.session_on.or_else(|| self.focused_output()) else {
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
        self.session.open((size.0 as f32, size.1 as f32), &self.config.session);
        // What logind can do, asked each time it opens: never on a timer.
        let sender = ui.sender();
        power_actions::ask(move |can| {
            let _ = sender.send(Message::SessionCan(can));
        });
        if self.session_on != Some(output) {
            self.session_on = Some(output);
            ui.refresh_surfaces();
        }
        ui.dirty(Place::Session(output));
    }

    /// What logind can do, as it answered.
    pub(super) fn session_can(&mut self, ui: &mut Ui<Self>, can: Can) {
        self.session.set_can(can);
        if let Some(output) = self.session_on {
            ui.dirty(Place::Session(output));
        }
    }

    pub(super) fn session_input(&mut self, ui: &mut Ui<Self>, key: Place, input: &Input) {
        match self.session.input(input) {
            Done::Close => self.session_close(ui),
            Done::Act(action) => {
                self.session_close(ui);
                self.session_do(action);
            }
            Done::Redraw => ui.dirty(key),
            Done::Nothing => {}
        }
    }

    /// Does `action`: the lock and the logging out by their commands, or
    /// by niri; the rest by logind.
    pub(super) fn session_do(&mut self, action: Action) {
        tracing::info!(action = action.word(), "session");
        let config = &self.config.session;
        let command: &[String] = match action {
            Action::Lock => &config.lock_command,
            Action::Logout => &config.logout_command,
            _ => &[],
        };
        if let Some((first, rest)) = command.split_first() {
            super::run(&program(first), rest);
        } else if action == Action::Logout {
            crate::niri::act(json!({ "Quit": { "skip_confirmation": true } }));
        } else if let Some(power) = action.power() {
            power_actions::start(power);
        }
    }

    /// The menu closing: its surface goes once it has shrunk away.
    pub(super) fn session_close(&mut self, ui: &mut Ui<Self>) {
        self.session.close();
        ui.refresh_surfaces();
        let Some(output) = self.session_on else { return };
        ui.dirty(Place::Session(output));
        let _ = ui
            .handle()
            .insert_source(Timer::from_duration(Duration::from_millis(50)), move |_, _, app| {
                let session = &app.shell.session;
                if session.panel.open {
                    TimeoutAction::Drop
                } else if session.panel.visible() {
                    TimeoutAction::ToDuration(Duration::from_millis(50))
                } else {
                    app.shell.session_on = None;
                    app.ui.refresh_surfaces();
                    TimeoutAction::Drop
                }
            });
    }

    /// Its surface while it shows: over all of a screen, the keys its own.
    pub(super) fn session_surface(&self, outputs: &[Output]) -> Option<(Place, Spec)> {
        let output = self
            .session_on
            .filter(|id| outputs.iter().any(|output| output.id == *id))?;
        let spec = LayerSpec {
            output,
            layer: Layer::Overlay,
            anchor: Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
            size: (0, 0),
            margin: (0, 0, 0, 0),
            exclusive_zone: -1,
            keyboard: if self.session.panel.open {
                KeyboardInteractivity::Exclusive
            } else {
                // Closing, it gives the keys back at once.
                KeyboardInteractivity::None
            },
            namespace: "yokoso-session".into(),
            through: false,
        };
        Some((Place::Session(output), Spec::Layer(spec)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menu(confirm: bool) -> Session {
        let mut menu = Session::default();
        let config = crate::config::Session {
            confirm,
            ..crate::config::Session::default()
        };
        menu.open((1400.0, 900.0), &config);
        menu
    }

    fn at(menu: &Session, action: Action) -> usize {
        menu.actions().iter().position(|known| *known == action).expect("shown")
    }

    #[test]
    fn hibernating_shows_only_where_logind_can_and_the_refused_are_not_possible() {
        let mut menu = menu(true);
        assert!(!menu.actions().contains(&Action::Hibernate));
        // Not answered yet: the rest may be tried.
        assert!(menu.possible(Action::Poweroff));
        menu.set_can(Can {
            suspend: Some(false),
            hibernate: Some(true),
            reboot: Some(true),
            poweroff: Some(true),
        });
        assert!(menu.actions().contains(&Action::Hibernate));
        assert!(!menu.possible(Action::Suspend));
        assert!(menu.possible(Action::Lock));
        let now = Instant::now();
        let suspend = at(&menu, Action::Suspend);
        assert_eq!(menu.press(suspend, now), Done::Redraw);
    }

    #[test]
    fn the_dangerous_ask_once_and_a_second_press_in_time_does_it() {
        let mut menu = menu(true);
        let now = Instant::now();
        let off = at(&menu, Action::Poweroff);
        assert_eq!(menu.press(off, now), Done::Redraw);
        assert_eq!(menu.asked(now), Some(Action::Poweroff));
        assert_eq!(menu.line(now), "Power off? Return to confirm");
        assert_eq!(
            menu.press(off, now + Duration::from_secs(1)),
            Done::Act(Action::Poweroff)
        );
        // Too late, it asks again.
        assert_eq!(menu.press(off, now), Done::Redraw);
        assert_eq!(menu.press(off, now + Duration::from_secs(6)), Done::Redraw);
        // And the lock asks nothing.
        let lock = at(&menu, Action::Lock);
        assert_eq!(menu.press(lock, now), Done::Act(Action::Lock));
    }

    #[test]
    fn moving_away_or_escape_takes_the_question_back() {
        let mut menu = menu(true);
        let now = Instant::now();
        let off = at(&menu, Action::Poweroff);
        menu.press(off, now);
        assert_eq!(menu.key(Keysym::Left, 0, None, false, now), Some(Done::Redraw));
        assert_eq!(menu.asked(now), None);
        menu.press(off, now);
        assert_eq!(menu.key(Keysym::Escape, 0, None, false, now), Some(Done::Redraw));
        assert_eq!(menu.asked(now), None);
        assert_eq!(menu.key(Keysym::Escape, 0, None, false, now), Some(Done::Close));
    }

    #[test]
    fn without_confirming_the_dangerous_act_at_once() {
        let mut menu = menu(false);
        let off = at(&menu, Action::Poweroff);
        assert_eq!(menu.press(off, Instant::now()), Done::Act(Action::Poweroff));
    }

    #[test]
    fn a_first_letter_goes_to_its_action_and_on_to_the_next_of_it() {
        let mut menu = menu(true);
        let now = Instant::now();
        menu.key(Keysym::p, 0, Some("p"), false, now);
        assert_eq!(menu.actions()[menu.chosen], Action::Poweroff);
        menu.key(Keysym::l, 0, Some("l"), false, now);
        assert_eq!(menu.actions()[menu.chosen], Action::Lock);
        menu.key(Keysym::l, 0, Some("L"), false, now);
        assert_eq!(menu.actions()[menu.chosen], Action::Logout);
        // By where the key is, in a layout that types no such letter.
        menu.key(Keysym::NoSymbol, 19, Some("\u{3c1}"), false, now);
        assert_eq!(menu.actions()[menu.chosen], Action::Reboot);
        // The arrows go round.
        menu.key(Keysym::Home, 0, None, false, now);
        menu.key(Keysym::Left, 0, None, false, now);
        assert_eq!(menu.actions()[menu.chosen], Action::Poweroff);
    }

    #[test]
    fn actions_are_spelled_as_the_config_spells_them() {
        for action in Action::ALL {
            assert_eq!(Action::from_word(action.word()), Some(action));
        }
        assert_eq!(Action::from_word("shutdown"), None);
    }
}
