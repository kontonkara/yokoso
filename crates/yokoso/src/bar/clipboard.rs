//! The clipboard's history in the shell: text and image selections go into it
//! as they are read, the launcher's rows and `msg clipboard` act on it, and
//! its file is written a moment after it last changed.

use std::{cell::RefCell, rc::Rc, time::Duration};

use serde_json::{Value, json};
use yokoso_ui::{
    app::Ui,
    calloop::timer::{TimeoutAction, Timer},
    data_control::{Clip, End, Event},
    el::{Edges, El, Ink, Size},
    picture::Picture,
    theme::Theme,
};

use super::{Bar, Message, Msg, Place, launcher::ClipDo};
use crate::clip::{self, Bounds, History};

/// The file is written this long after a change: copies in a row make one
/// write.
const SAVE_AFTER: Duration = Duration::from_millis(300);
/// The dump shows this many of the newest.
const DUMPED: usize = 5;
/// The most of a text or image selection read, and how long the read waits
/// for its owner.
const LIMIT: usize = 1 << 20;
const IMAGE_LIMIT: usize = 16 << 20;
const TIMEOUT: Duration = Duration::from_secs(2);
/// Delay after closing the launcher before synthesizing paste so focus returns
/// to the target window.
const PASTE_DELAY: Duration = Duration::from_millis(120);

/// Known terminal emulator `app_id` substrings that expect `Ctrl+Shift+V`.
const TERMINALS: [&str; 12] = [
    "kitty",
    "alacritty",
    "foot",
    "wezterm",
    "ghostty",
    "konsole",
    "gnome-terminal",
    "xfce4-terminal",
    "tilix",
    "terminator",
    "urxvt",
    "st-256color",
];

fn is_terminal(app_id: &str) -> bool {
    let lower = app_id.to_lowercase();
    TERMINALS.iter().any(|t| lower.contains(t))
}

/// Optional bar module for quick access to clipboard history.
pub fn part(paused: bool, theme: &Theme, pad: Edges) -> El<Msg> {
    let ink = if paused {
        Ink::Own(theme.colors.on_surface.alpha(0.45))
    } else {
        Ink::OnSurfaceVariant
    };
    El::press(0.0, vec![El::icon("clipboard").ink(ink)], Some(Msg::Clipboard))
        .on_middle(Msg::ClipboardPause)
        .key("clipboard")
        .padding(pad)
        .height(Size::Fill(1.0))
        .tooltip(if paused {
            "Clipboard history paused · Middle-click to resume"
        } else {
            "Clipboard history · Middle-click to pause"
        })
}

/// The history, shared with the launcher that shows it.
#[derive(Default)]
pub struct Clips {
    history: Rc<RefCell<History>>,
    /// Read from where it is kept, once.
    opened: bool,
    /// A write is due already.
    saving: bool,
    /// The clipboard is watched: told of every selection.
    watched: bool,
    /// The selection whose content is being read, and whether it is an image.
    asked: Option<(u64, bool)>,
    /// The text the shell itself put on the clipboard last: not news when
    /// it is read back.
    own: Option<String>,
    /// Hash of the image the shell itself put on the clipboard last.
    own_hash: Option<u64>,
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
        // Watched from the first time it is on: turned on later, it is
        // told of what is copied from then on.
        if config.enabled && !std::mem::replace(&mut self.clips.watched, true) && !ui.watch_clipboard() {
            tracing::warn!("the compositor lets no program watch the clipboard");
        }
        let bounds = self.clipboard_bounds();
        let path = (config.enabled && config.keep).then(History::path);
        if !std::mem::replace(&mut self.clips.opened, true) {
            let loaded = History::load(path, bounds);
            let pending = loaded.pending_thumbs();
            *self.clips.history.borrow_mut() = loaded;
            self.launcher.clips = Rc::clone(&self.clips.history);
            if !pending.is_empty() {
                let sender = ui.sender();
                let _ = std::thread::Builder::new().name("clip-thumbs".into()).spawn(move || {
                    for (id, file) in pending {
                        if let Ok(bytes) = std::fs::read(&file)
                            && let Some((_, _, thumb)) = clip::decode_thumb(&bytes)
                            && sender.send(Message::ClipThumb(id, thumb)).is_err()
                        {
                            return;
                        }
                    }
                });
            }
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

    /// What the compositor says of the clipboard, once it is watched: the
    /// text or image another program put there is read, and goes into the
    /// history.
    pub(super) fn clipboard_heard(&mut self, ui: &mut Ui<Self>, event: Event) {
        match event {
            Event::Selection(selection) => {
                self.clips.asked = None;
                // Secrets are not read at all; what the shell put there
                // itself is not news; and off or paused, nothing is kept.
                if selection.secret
                    || selection.own
                    || !self.config.clipboard.enabled
                    || self.clips.history.borrow().paused
                {
                    return;
                }
                if let Some(kind) = selection.text() {
                    self.clips.asked = Some((selection.id, false));
                    ui.read_clipboard(kind, LIMIT, TIMEOUT);
                } else if let Some(kind) = selection.image() {
                    self.clips.asked = Some((selection.id, true));
                    ui.read_clipboard(kind, IMAGE_LIMIT, TIMEOUT);
                }
            }
            Event::Cleared => self.clips.asked = None,
            Event::Content(content) => {
                let Some((asked_id, is_image)) = self.clips.asked else {
                    return;
                };
                // Only the whole payload, and only of the selection asked for.
                if asked_id != content.selection || content.end != End::Whole {
                    return;
                }
                self.clips.asked = None;
                if is_image {
                    let mime = content.kind;
                    let bytes = content.data;
                    let hash = clip::hash_bytes(&bytes);
                    if self.clips.own_hash == Some(hash) {
                        return;
                    }
                    self.clips.own_hash = None;
                    let sender = ui.sender();
                    let _ = std::thread::Builder::new().name("clip-img".into()).spawn(move || {
                        if let Some((width, height, thumb)) = clip::decode_thumb(&bytes) {
                            let _ = sender.send(Message::ClipImage {
                                mime,
                                bytes,
                                width,
                                height,
                                thumb,
                            });
                        }
                    });
                } else if let Ok(text) = String::from_utf8(content.data) {
                    self.clipboard_copied(ui, text);
                }
            }
        }
    }

    /// Text copied somewhere: into the history, unless it is what the
    /// shell put there itself.
    fn clipboard_copied(&mut self, ui: &mut Ui<Self>, text: String) {
        if !self.config.clipboard.enabled {
            return;
        }
        if self.clips.own.as_deref() == Some(text.as_str()) {
            return;
        }
        self.clips.own = None;
        let bounds = self.clipboard_bounds();
        let taken = self.clips.history.borrow_mut().take(text, false, now(), bounds);
        if taken {
            self.clipboard_changed(ui);
        }
    }

    /// Image copied somewhere and decoded on a worker thread.
    pub(super) fn clipboard_copied_image(
        &mut self,
        ui: &mut Ui<Self>,
        mime: String,
        bytes: Vec<u8>,
        width: u32,
        height: u32,
        thumb: Picture,
    ) {
        if !self.config.clipboard.enabled {
            return;
        }
        let bounds = self.clipboard_bounds();
        let taken = self
            .clips
            .history
            .borrow_mut()
            .take_image(mime, bytes, width, height, thumb, false, now(), bounds);
        if taken {
            self.clipboard_changed(ui);
        }
    }

    /// Loaded thumbnail for a persisted image entry.
    pub(super) fn clipboard_thumb(&mut self, ui: &mut Ui<Self>, id: u64, thumb: Picture) {
        self.clips.history.borrow_mut().set_thumb(id, thumb);
        if let Some(output) = self.launcher_on {
            self.launcher.clips_changed();
            ui.dirty(Place::Launcher(output));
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
        let image = self.clips.history.borrow().image_bytes(id);
        if let Some((mime, bytes)) = image {
            let mut history = self.clips.history.borrow_mut();
            if history.first(id, now()).is_none() {
                return false;
            }
            drop(history);
            self.clips.own_hash = Some(clip::hash_bytes(&bytes));
            ui.set_clipboard(Clip::default().with(&mime, bytes));
            self.clipboard_changed(ui);
            return true;
        }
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

    /// Synthesizes Ctrl+V (or Ctrl+Shift+V for terminals) via `wtype` after
    /// the launcher closes and focus returns to the previous window.
    fn clipboard_paste_focused(&self, ui: &mut Ui<Self>) {
        let terminal = self
            .niri
            .windows
            .values()
            .find(|w| w.is_focused)
            .and_then(|w| w.app_id.as_deref())
            .is_some_and(is_terminal);
        let _ = ui
            .handle()
            .insert_source(Timer::from_duration(PASTE_DELAY), move |_, _, _| {
                let mut cmd = std::process::Command::new("wtype");
                if terminal {
                    cmd.args(["-M", "ctrl", "-M", "shift", "-k", "v", "-m", "shift", "-m", "ctrl"]);
                } else {
                    cmd.args(["-M", "ctrl", "-k", "v", "-m", "ctrl"]);
                }
                if let Err(error) = cmd
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn()
                {
                    tracing::warn!(%error, "direct paste failed (is wtype installed?)");
                }
                TimeoutAction::Drop
            });
    }

    pub(super) fn clipboard_pause(&mut self, ui: &mut Ui<Self>, paused: bool) {
        self.clips.history.borrow_mut().paused = paused;
        self.clipboard_changed(ui);
        self.changed(ui);
    }

    pub(super) fn clipboard_paused(&self) -> bool {
        self.clips.history.borrow().paused
    }

    /// What a row of the launcher asked for.
    pub(super) fn clipboard_done(&mut self, ui: &mut Ui<Self>, what: ClipDo) {
        match what {
            ClipDo::Use(id) => {
                self.clipboard_put(ui, id);
                self.launcher_close(ui);
            }
            ClipDo::Paste(id) => {
                if self.clipboard_put(ui, id) {
                    self.launcher_close(ui);
                    self.clipboard_paste_focused(ui);
                }
            }
            ClipDo::Pin(id) => {
                self.clips.history.borrow_mut().pin(id);
                self.clipboard_changed(ui);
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
                            "bytes": entry.image.as_ref().map_or(entry.text.len(), |img| img.bytes),
                            "image": entry.image.as_ref().map(|img| json!({
                                "mime": img.mime,
                                "width": img.width,
                                "height": img.height,
                            })),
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
