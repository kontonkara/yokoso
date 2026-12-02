//! The idle steps in the shell: the compositor's timers set as the config
//! has the steps, each step done as it is due, the dimming over every
//! screen until input is back, and logind's word acted on: lock now, the
//! machine is about to sleep.

use serde_json::{Value, json};
use yokoso_ui::{
    Color, Rect,
    app::{Anchor, Frame, KeyboardInteractivity, Layer, LayerSpec, Output, Spec, Ui},
    idle::{IdleEvent, IdleId, IdleTimer},
};

use super::{Bar, Message, Place};
use crate::{idle::Step, logind, niri};

impl Bar {
    /// Listens to logind, and has the compositor count the steps.
    pub(super) fn idle_start(&mut self, ui: &mut Ui<Self>) {
        if self.window {
            return;
        }
        let sender = ui.sender();
        self.logind = Some(logind::listen(move |said| sender.send(Message::Logind(said)).is_ok()));
        self.idle_count(ui);
    }

    pub(super) fn on_battery(&self) -> bool {
        matches!(
            self.power,
            crate::upower::Power::Battery(b) if b.charge == crate::upower::Charge::Discharging
        )
    }

    /// The compositor's timers as the steps are wanted now: where that has
    /// changed all are set anew, and count from now.
    pub(super) fn idle_count(&mut self, ui: &mut Ui<Self>) {
        if self.window {
            return;
        }
        let effective = self.config.idle.effective(self.on_battery());
        let wanted = self.idle.wanted(&effective);
        if wanted == self.idle.watched {
            return;
        }
        // Held off by what keeps the screen awake, as a film playing: the
        // timers that respect inhibitors.
        for (step, _) in std::mem::take(&mut self.idle.watched) {
            ui.set_idle_timer(IdleId(step.number()), None);
        }
        for (step, after) in &wanted {
            ui.set_idle_timer(IdleId(step.number()), Some(IdleTimer::new(*after)));
        }
        self.idle.watched = wanted;
        self.idle_back(ui);
    }

    /// A step's timer went off, or input is back, as the compositor says.
    pub(super) fn idle_heard(&mut self, ui: &mut Ui<Self>, id: IdleId, event: IdleEvent) {
        let Some(step) = Step::numbered(id.0) else {
            return;
        };
        match event {
            IdleEvent::Idled => self.idle_due(ui, step),
            IdleEvent::Resumed => self.idle_back(ui),
        }
    }

    /// `step` is due: done once, until input is back.
    fn idle_due(&mut self, ui: &mut Ui<Self>, step: Step) {
        if self.config.idle.playing_holds && self.media.as_ref().is_some_and(|player| player.playing) {
            return;
        }
        let idling = self.idle.idle();
        if !self.idle.due(step) {
            return;
        }
        tracing::info!(step = step.name(), "idle");
        if !idling {
            self.ask_logind(logind::Ask::IdleHint(true));
        }
        match step {
            Step::Dim => {
                self.idle.dim(true);
                ui.refresh_surfaces();
            }
            Step::Lock => {
                self.lock();
            }
            // Input brings them back by itself: niri's doing.
            Step::ScreensOff => {
                self.idle.offs += 1;
                niri::act(json!({ "PowerOffMonitors": {} }));
            }
            Step::Suspend => logind::power(logind::Power::Suspend),
        }
    }

    /// Input is back, or the steps count anew: nothing is due, and the
    /// dimming goes at once.
    fn idle_back(&mut self, ui: &mut Ui<Self>) {
        if self.idle.back() {
            tracing::info!("idle no more");
            self.ask_logind(logind::Ask::IdleHint(false));
        }
        if self.idle.dimmed() {
            self.idle.dim(false);
            ui.refresh_surfaces();
        }
    }

    /// Locks the session: what the config says does is run. A lock already
    /// there is its own to notice.
    /// Starts the lock, where the config has a command for one: whether it
    /// was started.
    pub(super) fn lock(&mut self) -> bool {
        self.idle.locks += 1;
        tracing::info!("locking");
        if let Some((program, args)) = self.config.idle.lock_command.split_first() {
            super::run(program, args);
            true
        } else {
            false
        }
    }

    fn ask_logind(&self, ask: logind::Ask) {
        if let Some(asks) = &self.logind {
            let _ = asks.try_send(ask);
        }
    }

    /// logind's word: lock; the machine is about to sleep, so lock first,
    /// and say the lock was started, for sleep to come a moment on.
    pub(super) fn logind_said(&mut self, _ui: &mut Ui<Self>, said: logind::Said) {
        match said {
            logind::Said::Session(session) => self.idle.session = session,
            logind::Said::Inhibitor(held) => self.idle.inhibitor = held,
            logind::Said::Lock => {
                self.lock();
            }
            logind::Said::Sleep(true) => {
                let started = self.config.idle.lock_before_sleep && self.lock();
                self.ask_logind(logind::Ask::Ready(started));
            }
            // Awake again: the first input says so to the steps.
            logind::Said::Sleep(false) => {}
        }
    }

    /// `msg idle [awake on|off|toggle]`: kept awake or not, and how the
    /// steps stand.
    pub(super) fn idle_ask(&mut self, ui: &mut Ui<Self>, words: &[String]) -> Result<Value, String> {
        match words.first().map(String::as_str) {
            None => {}
            Some("awake") => {
                let awake = match words.get(1).map(String::as_str) {
                    Some("on") => true,
                    Some("off") => false,
                    Some("toggle") | None => !self.idle.awake,
                    Some(other) => return Err(format!("on, off or toggle, not {other}")),
                };
                super::control::set_awake(self, ui, awake);
            }
            Some(other) => return Err(format!("awake [on|off|toggle], not {other}")),
        }
        Ok(self.idle.dump(&self.config.idle))
    }

    /// The dimming: over all of every screen while it is on, the pointer
    /// going through it and the keys never its own.
    pub(super) fn idle_surfaces(&self, outputs: &[Output]) -> Vec<(Place, Spec)> {
        if !self.idle.dimmed() || self.window {
            return Vec::new();
        }
        outputs
            .iter()
            .map(|output| {
                let spec = LayerSpec {
                    output: output.id,
                    layer: Layer::Overlay,
                    anchor: Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
                    size: (0, 0),
                    margin: (0, 0, 0, 0),
                    exclusive_zone: -1,
                    keyboard: KeyboardInteractivity::None,
                    namespace: "yokoso-dim".into(),
                    through: true,
                };
                (Place::Dim(output.id), Spec::Layer(spec))
            })
            .collect()
    }

    /// A screen as dark as the dimming is now.
    pub(super) fn idle_render(&self, frame: &mut Frame) {
        let view = frame.view();
        let dark = Color([0.0, 0.0, 0.0, 1.0]).alpha(self.idle.shade());
        frame.fill(Rect::new(0.0, 0.0, view.width, view.height), 0.0, dark);
    }
}
