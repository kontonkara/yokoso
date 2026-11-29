//! The clipboard's history in the shell: what is copied goes into it as it
//! is read, the launcher's rows and `msg clipboard` act on it, and its
//! file is written a moment after it last changed.

use std::{cell::RefCell, rc::Rc, time::Duration};

use serde_json::{Value, json};
use yokoso_ui::{
    app::Ui,
    calloop::timer::{TimeoutAction, Timer},
};

use super::{Bar, Place, launcher::ClipDo};
use crate::clip::{self, Bounds, History};

/// The file is written this long after a change: copies in a row make one
/// write.
const SAVE_AFTER: Duration = Duration::from_millis(300);
/// The dump shows this many of the newest.
const DUMPED: usize = 5;

/// The history, shared with the launcher that shows it.
#[derive(Default)]
pub struct Clips {
    history: Rc<RefCell<History>>,
    /// Read from where it is kept, once.
    opened: bool,
    /// A write is due already.
    saving: bool,
    /// The text the shell itself put on the clipboard last: not news when
    /// it is read back.
    own: Option<String>,
}

/// Seconds since the epoch.
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

impl Bar {
    fn clipboard_bounds(&self) -> Bounds {
        let config = &self.config.clipboard;
        Bounds {
            size: config.size,
            max_bytes: config.max_bytes,
        }
    }

    /// The history as the config has it now: read from where it is kept
    /// at the start, bounded anew after; forgotten where it is turned off.
    pub(super) fn clipboard_apply(&mut self, ui: &mut Ui<Self>) {
        let config = self.config.clipboard.clone();
        let bounds = self.clipboard_bounds();
        let path = (config.enabled && config.keep).then(History::path);
        if !std::mem::replace(&mut self.clips.opened, true) {
            *self.clips.history.borrow_mut() = History::load(path, bounds);
            self.launcher.clips = Rc::clone(&self.clips.history);
        } else {
            let mut history = self.clips.history.borrow_mut();
            history.keep_at(path);
            history.bound(bounds);
            if !config.enabled {
                history.clear();
            }
        }
        self.launcher.clips_on = config.enabled;
        self.clipboard_changed(ui);
    }

    /// Text copied somewhere, a `secret` if its owner said so: into the
    /// history, unless it is what the shell put there itself.
    #[allow(dead_code, reason = "fed once the clipboard is watched")]
    pub(super) fn clipboard_copied(&mut self, ui: &mut Ui<Self>, text: String, secret: bool) {
        if !self.config.clipboard.enabled {
            return;
        }
        if self.clips.own.as_deref() == Some(text.as_str()) {
            return;
        }
        self.clips.own = None;
        let bounds = self.clipboard_bounds();
        let taken = self.clips.history.borrow_mut().take(text, secret, now(), bounds);
        if taken {
            self.clipboard_changed(ui);
        }
    }

    /// The history changed: the launcher shows it as it is, and the file
    /// is written in a moment.
    fn clipboard_changed(&mut self, ui: &mut Ui<Self>) {
        self.launcher.clips_changed();
        if let Some(output) = self.launcher_on {
            ui.dirty(Place::Launcher(output));
        }
        if self.clips.history.borrow().unsaved() && !self.clips.saving {
            self.clips.saving = true;
            let _ = ui
                .handle()
                .insert_source(Timer::from_duration(SAVE_AFTER), |_, _, app| {
                    app.shell.clips.saving = false;
                    app.shell.clips.history.borrow_mut().save();
                    TimeoutAction::Drop
                });
        }
    }

    /// The entry `id` on the clipboard again, and first in the history.
    /// False where there is none.
    fn clipboard_put(&mut self, ui: &mut Ui<Self>, id: u64) -> bool {
        let text = self
            .clips
            .history
            .borrow_mut()
            .first(id, now())
            .map(|entry| entry.text.clone());
        let Some(text) = text else { return false };
        self.clips.own = Some(text.clone());
        ui.copy(text);
        self.clipboard_changed(ui);
        true
    }

    fn clipboard_pause(&mut self, ui: &mut Ui<Self>, paused: bool) {
        self.clips.history.borrow_mut().paused = paused;
        self.clipboard_changed(ui);
    }

    /// What a row of the launcher asked for.
    pub(super) fn clipboard_done(&mut self, ui: &mut Ui<Self>, what: ClipDo) {
        match what {
            ClipDo::Use(id) => {
                self.clipboard_put(ui, id);
                self.launcher_close(ui);
            }
            ClipDo::Drop(id) => {
                self.clips.history.borrow_mut().remove(id);
                self.clipboard_changed(ui);
            }
            ClipDo::Clear => {
                self.clips.history.borrow_mut().clear();
                self.clipboard_changed(ui);
            }
            ClipDo::Pause => {
                let paused = self.clips.history.borrow().paused;
                self.clipboard_pause(ui, !paused);
            }
        }
    }

    /// `yokoso msg clipboard …`: list, clear, pause [on|off|toggle],
    /// copy <n> with 1 the newest.
    pub(super) fn clipboard_ask(&mut self, ui: &mut Ui<Self>, words: &[String]) -> Result<Value, String> {
        match words.first().map(String::as_str) {
            Some("list") => {
                let history = self.clips.history.borrow();
                let list: Vec<Value> = history
                    .list
                    .iter()
                    .enumerate()
                    .map(|(at, entry)| {
                        json!({
                            "n": at + 1,
                            "line": clip::line(&entry.text),
                            "bytes": entry.text.len(),
                            "at": entry.at,
                        })
                    })
                    .collect();
                return Ok(json!(list));
            }
            Some("clear") => {
                self.clips.history.borrow_mut().clear();
                self.clipboard_changed(ui);
            }
            Some("pause") => {
                let paused = match words.get(1).map(String::as_str) {
                    Some("on") => true,
                    Some("off") => false,
                    Some("toggle") | None => !self.clips.history.borrow().paused,
                    Some(other) => return Err(format!("on, off or toggle, not {other}")),
                };
                self.clipboard_pause(ui, paused);
            }
            Some("copy") => {
                let n: usize = words
                    .get(1)
                    .and_then(|n| n.parse().ok())
                    .filter(|n| *n > 0)
                    .ok_or("copy <n>, 1 the newest")?;
                let id = self.clips.history.borrow().list.get(n - 1).map(|entry| entry.id);
                let id = id.ok_or_else(|| format!("no entry {n}"))?;
                self.clipboard_put(ui, id);
            }
            Some(other) => {
                return Err(format!("list, clear, pause [on|off|toggle] or copy <n>, not {other}"));
            }
            None => {}
        }
        let history = self.clips.history.borrow();
        Ok(json!({ "count": history.list.len(), "paused": history.paused }))
    }

    /// What `msg dump` says of it.
    pub(super) fn clipboard_dump(&self) -> Value {
        let history = self.clips.history.borrow();
        json!({
            "enabled": self.config.clipboard.enabled,
            "count": history.list.len(),
            "paused": history.paused,
            "first": history.list.iter().take(DUMPED).map(|entry| clip::line(&entry.text)).collect::<Vec<_>>(),
        })
    }
}
