//! The probe's ear on the clipboard, for `yokoso probe --clipboard`: every
//! selection it is told of goes to the log with the start of its text, and
//! is kept for `msg dump`; `msg clipboard set TEXT` puts text there.

use std::time::Duration;

use serde_json::{Value, json};
use yokoso_ui::{
    app::{Shell, Ui},
    data_control::{Clip, Content, Event, Selection},
};

/// The kind the probe reads a selection's text as.
const TEXT: &str = "text/plain;charset=utf-8";

/// The most of a selection the probe reads, and how long it waits for it.
const LIMIT: usize = 1 << 20;
const TIMEOUT: Duration = Duration::from_secs(2);

/// How much of the text goes to the log.
const HEAD: usize = 200;

/// What the probe heard of the clipboard.
#[derive(Default)]
pub struct Heard {
    /// The compositor lets the clipboard be watched.
    watched: bool,
    /// How many selections it was told of, and how often that there was
    /// none any more.
    told: u64,
    cleared: u64,
    /// The last selection it was told of.
    last: Option<Selection>,
    /// What was read of the last selection's text.
    content: Option<Content>,
}

impl Heard {
    pub fn watch<S: Shell>(&mut self, ui: &mut Ui<S>) {
        self.watched = ui.watch_clipboard();
        if !self.watched {
            tracing::warn!("the compositor lets no program watch the clipboard");
        }
    }

    /// Takes what the probe is told, and says it in a line for its card.
    pub fn event<S: Shell>(&mut self, ui: &mut Ui<S>, event: Event) -> Option<String> {
        match event {
            Event::Selection(selection) => {
                self.told += 1;
                tracing::info!(
                    id = selection.id,
                    kinds = ?selection.kinds,
                    secret = selection.secret,
                    "selection"
                );
                let says = format!(
                    "clipboard: {} kinds{}",
                    selection.kinds.len(),
                    if selection.secret { ", a secret" } else { "" }
                );
                if !selection.secret && selection.has(TEXT) {
                    ui.read_clipboard(TEXT, LIMIT, TIMEOUT);
                }
                self.last = Some(selection);
                self.content = None;
                Some(says)
            }
            Event::Cleared => {
                self.cleared += 1;
                self.last = None;
                self.content = None;
                tracing::info!("selection cleared");
                Some("clipboard: empty".into())
            }
            Event::Content(content) => {
                let head = String::from_utf8_lossy(&content.data[..content.data.len().min(HEAD)]).into_owned();
                tracing::info!(
                    selection = content.selection,
                    bytes = content.data.len(),
                    end = ?content.end,
                    head,
                    "content"
                );
                let fresh = self.last.as_ref().is_some_and(|last| last.id == content.selection);
                fresh.then(|| {
                    let says = format!("clipboard: {head}");
                    self.content = Some(content);
                    says
                })
            }
        }
    }

    /// `msg clipboard set TEXT`.
    pub fn answer<S: Shell>(&mut self, ui: &mut Ui<S>, words: &[String]) -> Result<Value, String> {
        match words.first().map(String::as_str) {
            Some("set") => Ok(json!(ui.set_clipboard(Clip::text(&words[1..].join(" "))))),
            _ => Err("clipboard set TEXT".into()),
        }
    }

    pub fn dump<S: Shell>(&self, ui: &Ui<S>) -> Value {
        json!({
            "watched": self.watched,
            "told": self.told,
            "cleared": self.cleared,
            "selection": self.last.as_ref().map(|selection| json!({
                "id": selection.id,
                "kinds": selection.kinds,
                "secret": selection.secret,
            })),
            "content": self.content.as_ref().map(|content| json!({
                "bytes": content.data.len(),
                "end": format!("{:?}", content.end),
                "head": String::from_utf8_lossy(&content.data[..content.data.len().min(HEAD)]),
            })),
            "own": ui.selection().is_some_and(|selection| selection.own),
        })
    }
}
