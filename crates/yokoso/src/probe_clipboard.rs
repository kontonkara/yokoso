//! The probe's ear on the clipboard, for `yokoso probe --clipboard`: every
//! selection it is told of goes to the log and is kept for `msg dump`.

use serde_json::{Value, json};
use yokoso_ui::{
    app::{Shell, Ui},
    data_control::{Event, Selection},
};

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
}

impl Heard {
    pub fn watch<S: Shell>(&mut self, ui: &mut Ui<S>) {
        self.watched = ui.watch_clipboard();
        if !self.watched {
            tracing::warn!("the compositor lets no program watch the clipboard");
        }
    }

    /// Takes what the probe is told, and says it in a line for its card.
    pub fn event(&mut self, event: Event) -> String {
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
                self.last = Some(selection);
                says
            }
            Event::Cleared => {
                self.cleared += 1;
                self.last = None;
                tracing::info!("selection cleared");
                "clipboard: empty".into()
            }
            Event::Content(_) => String::new(),
        }
    }

    pub fn dump(&self) -> Value {
        json!({
            "watched": self.watched,
            "told": self.told,
            "cleared": self.cleared,
            "selection": self.last.as_ref().map(|selection| json!({
                "id": selection.id,
                "kinds": selection.kinds,
                "secret": selection.secret,
            })),
        })
    }
}
