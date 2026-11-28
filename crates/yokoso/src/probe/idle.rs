//! The probe's idle timers: with `--idle SECONDS` two of them, one that
//! inhibitors hold off and one of input alone. Each is said on stdout as it
//! goes off and as the user is back, and shown on the card.

use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

use serde_json::{Value, json};
use yokoso_ui::{
    Color, Rect,
    app::{Frame, Ui},
    idle::{IdleEvent, IdleId, IdleSupport, IdleTimer},
    text::{Paragraph, Style, Text},
};

use super::{Place, Probe};

/// The timer inhibitors hold off: `idle` and `resumed` on stdout.
const HELD: IdleId = IdleId(0);
/// The one of input alone: `input idle` and `input resumed`.
const INPUT: IdleId = IdleId(1);

#[derive(Default)]
pub struct Idle {
    /// Seconds the timers are set to; None for no timers.
    after: Option<f64>,
    /// What the card says of them; empty with no timers.
    says: String,
    /// Each place's line of that, laid out; dropped when it changes.
    lines: HashMap<Place, Paragraph>,
    /// The places whose line changed since their last frame.
    pub changed: HashSet<Place>,
}

impl Idle {
    /// Sets both timers to `seconds`, or drops them.
    pub fn set(&mut self, ui: &mut Ui<Probe>, seconds: Option<f64>) {
        self.after = seconds;
        let after = seconds.map(Duration::from_secs_f64);
        ui.set_idle_timer(HELD, after.map(IdleTimer::new));
        ui.set_idle_timer(INPUT, after.map(IdleTimer::input_only));
        if seconds.is_some() {
            tracing::info!(seconds, support = ?ui.idle_support(), "idle timers");
        }
        self.say(ui);
    }

    /// A timer went off, or the user is back: a line on stdout, for whoever
    /// reads the log, and the card says it.
    pub fn heard(&mut self, ui: &mut Ui<Probe>, id: IdleId, event: IdleEvent) {
        let which = if id == INPUT { "input " } else { "" };
        match event {
            IdleEvent::Idled => println!("{which}idle"),
            IdleEvent::Resumed => println!("{which}resumed"),
        }
        self.say(ui);
    }

    /// Words the card's line anew, from the timers as they are now.
    fn say(&mut self, ui: &mut Ui<Probe>) {
        let state = |id| match ui.idle_timers().iter().find(|timer| timer.id == id) {
            Some(timer) if timer.idle => "idle",
            Some(timer) if timer.watched => "active",
            _ => "not told",
        };
        let says = match self.after {
            Some(after) => format!("After {after} s: {} \u{b7} input alone: {}", state(HELD), state(INPUT)),
            None => String::new(),
        };
        if says != self.says {
            self.says = says;
            self.changed.extend(self.lines.drain().map(|(place, _)| place));
            ui.dirty_all();
        }
    }

    /// Lays the line out for `key`, where it has none, or anew at a `fresh`
    /// scale.
    pub fn layout(&mut self, key: Place, fresh: bool, scale: f32, text: &mut Text) {
        if fresh {
            self.lines.remove(&key);
        }
        if !self.says.is_empty() && !self.lines.contains_key(&key) {
            let style = Style {
                size: 13.0,
                ..Style::default()
            };
            let line = text.layout(&self.says, &style, scale, None, false);
            self.lines.insert(key, line);
            self.changed.insert(key);
        }
    }

    /// The line, on `card` between its text and its field.
    pub fn render(&self, key: Place, frame: &mut Frame, card: Rect) {
        if let Some(line) = self.lines.get(&key) {
            frame.text(line, card.x + 16.0, card.bottom() - 130.0, Color::WHITE.alpha(0.75));
        }
    }

    /// `msg idle [seconds|off]`: the timers set anew, or dropped.
    pub fn answer(&mut self, ui: &mut Ui<Probe>, word: Option<&String>) -> Result<Value, String> {
        let seconds = match word.map(String::as_str) {
            Some("off") => None,
            Some(text) => Some(seconds(text)?),
            None => return Err("idle: seconds, or off".into()),
        };
        self.set(ui, seconds);
        Ok(json!(null))
    }

    /// For `msg dump`: what the compositor can tell, and each timer.
    pub fn dump(&self, ui: &Ui<Probe>) -> Value {
        let support = match ui.idle_support() {
            IdleSupport::None => "none",
            IdleSupport::Inhibited => "inhibited",
            IdleSupport::Full => "full",
        };
        let timers: Vec<Value> = ui
            .idle_timers()
            .iter()
            .map(|timer| {
                json!({
                    "id": timer.id.0,
                    "after_ms": timer.timer.millis(),
                    "respects_inhibitors": timer.timer.respects_inhibitors,
                    "idle": timer.idle,
                    "watched": timer.watched,
                })
            })
            .collect();
        json!({ "support": support, "says": self.says, "timers": timers })
    }
}

/// The seconds `text` says, for a timer: a number, none below zero, a day at
/// most.
pub fn seconds(text: &str) -> Result<f64, String> {
    match text.parse::<f64>() {
        Ok(seconds) if (0.0..=86400.0).contains(&seconds) => Ok(seconds),
        _ => Err(format!("not seconds: {text}")),
    }
}

#[cfg(test)]
mod tests {
    use super::seconds;

    #[test]
    fn seconds_are_a_number_a_timer_can_take() {
        assert_eq!(seconds("2"), Ok(2.0));
        assert_eq!(seconds("0.5"), Ok(0.5));
        assert_eq!(seconds("0"), Ok(0.0));
        // What a duration cannot be, or what no one waits for.
        assert!(seconds("-1").is_err());
        assert!(seconds("NaN").is_err());
        assert!(seconds("inf").is_err());
        assert!(seconds("1e9").is_err());
        assert!(seconds("soon").is_err());
    }
}
