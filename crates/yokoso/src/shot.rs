//! Screenshots and screen recording. A screenshot is niri's own: an area
//! chosen there, a screen, or a window, written into the folder the config
//! names under a name of its day and time. That folder is watched, so a
//! picture niri saves there by a key of its own is told of as well: a
//! notification with the picture, which opens it, copies its path or
//! deletes it. A recording is another program's, started and stopped here:
//! it is asked to end as a Ctrl+C would, and its ending is noticed whoever
//! ended it.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use serde_json::{Value, json};
use yokoso_ui::picture::Picture;

use crate::notify::Notification;

/// The longer side of the picture a notification shows, in pixels.
const THUMBNAIL: u32 = 192;
/// Its own notifications are numbered from here, far above what the
/// notification server counts up to.
const FIRST_ID: u32 = 4_000_000_000;

/// What a screenshot is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A part of the screen, chosen in niri's own selection.
    Area,
    Screen,
    /// The window in focus.
    Window,
}

impl Kind {
    pub fn parse(word: &str) -> Option<Self> {
        match word {
            "area" => Some(Kind::Area),
            "screen" => Some(Kind::Screen),
            "window" => Some(Kind::Window),
            _ => None,
        }
    }
}

/// What this module tells the shell.
pub enum Said {
    /// A picture landed in the folder watched, with it made small.
    Saved(PathBuf, Option<Picture>),
    /// The recorder ended: the file it was to write.
    Ended(PathBuf),
}

/// What niri is asked for a screenshot of `kind` saved at `path`, as its
/// IPC spells it.
pub fn action(kind: Kind, path: &Path) -> Value {
    let path = path.to_string_lossy();
    match kind {
        Kind::Area => json!({ "Screenshot": { "show_pointer": true, "path": path } }),
        Kind::Screen => json!({
            "ScreenshotScreen": { "write_to_disk": true, "show_pointer": true, "path": path }
        }),
        Kind::Window => json!({
            "ScreenshotWindow": { "id": null, "write_to_disk": true, "show_pointer": false, "path": path }
        }),
    }
}

/// The name of a file made at `at`: `Screenshot from 2026-11-28 22-50-03.png`.
pub fn name(what: &str, at: &chrono::NaiveDateTime, extension: &str) -> String {
    format!("{what} from {}.{extension}", at.format("%Y-%m-%d %H-%M-%S"))
}

fn now() -> chrono::NaiveDateTime {
    chrono::Local::now().naive_local()
}

/// Whether a program called `name` is on the PATH.
pub fn installed(name: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(name).is_file()))
}

/// The recorder's command in use, `{file}` where it writes: what the config
/// says, else the first known one `installed`; None with none there.
pub fn recorder(set: &str, installed: impl Fn(&str) -> bool) -> Option<String> {
    let set = set.trim();
    if !set.is_empty() {
        Some(set.to_owned())
    } else if installed("wf-recorder") {
        Some("wf-recorder -f {file}".into())
    } else if installed("gpu-screen-recorder") {
        Some("gpu-screen-recorder -w screen -f 60 -a default_output -o {file}".into())
    } else {
        None
    }
}

/// The words `template` runs as, writing to `file`: split at its spaces
/// first, so a path with spaces in it stays one word.
pub fn command(template: &str, file: &Path) -> Vec<String> {
    let file = file.to_string_lossy();
    template
        .split_whitespace()
        .map(|word| word.replace("{file}", &file))
        .collect()
}

/// Opens `path` with what the desktop opens it with, in a scope of its own.
pub fn open(path: &Path) {
    let app = crate::apps::App {
        id: "open".into(),
        exec: vec!["xdg-open".into(), path.to_string_lossy().into_owned()],
        ..crate::apps::App::default()
    };
    if let Err(error) = crate::launch::start(&app, None, &[], None) {
        tracing::warn!(%error, "not opened");
    }
}

/// `picture` no longer than a notification shows it.
fn thumbnail(path: &Path) -> Option<Picture> {
    let picture = Picture::load(path, THUMBNAIL)?;
    let longer = picture.width.max(picture.height).max(1);
    if longer <= THUMBNAIL {
        return Some(picture);
    }
    let scale = THUMBNAIL as f32 / longer as f32;
    let side = |pixels: u32| ((pixels as f32 * scale).round() as u32).max(1);
    picture.resized(side(picture.width), side(picture.height))
}

/// Watches `folder` on a thread of its own and tells `send` of each new
/// picture written there, by whom ever: made here, or by a key of niri's.
/// A file only written over anew is none.
pub fn watch(folder: PathBuf, send: impl Fn(Said) -> bool + Send + 'static) {
    use inotify::{EventMask, Inotify, WatchMask};
    let watched = std::fs::create_dir_all(&folder)
        .and_then(|()| Inotify::init())
        .and_then(|inotify| {
            inotify.watches().add(
                &folder,
                WatchMask::CREATE | WatchMask::CLOSE_WRITE | WatchMask::MOVED_TO,
            )?;
            Ok(inotify)
        });
    let mut inotify = match watched {
        Ok(inotify) => inotify,
        Err(error) => {
            tracing::warn!(%error, folder = %folder.display(), "screenshots not watched");
            return;
        }
    };
    let spawned = std::thread::Builder::new().name("screenshots".into()).spawn(move || {
        let mut buffer = [0u8; 4096];
        // The files made and not yet written to their end.
        let mut fresh: HashSet<std::ffi::OsString> = HashSet::new();
        loop {
            let Ok(events) = inotify.read_events_blocking(&mut buffer) else {
                return;
            };
            for event in events {
                let Some(name) = event.name else { continue };
                if !Path::new(name).extension().is_some_and(|extension| extension == "png") {
                    continue;
                }
                if event.mask.contains(EventMask::CREATE) {
                    fresh.insert(name.to_owned());
                    continue;
                }
                if event.mask.contains(EventMask::CLOSE_WRITE) && !fresh.remove(name) {
                    continue;
                }
                let path = folder.join(name);
                let picture = thumbnail(&path);
                if !send(Said::Saved(path, picture)) {
                    return;
                }
            }
        }
    });
    if let Err(error) = spawned {
        tracing::warn!(%error, "no thread for screenshots");
    }
}

/// A recording going on.
#[derive(Debug)]
pub struct Recording {
    pid: u32,
    pub file: PathBuf,
    /// Asked to stop: its ending is no surprise.
    pub stopping: bool,
}

/// What the launcher's capture rows are made from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Offer {
    pub recording: bool,
    /// Whether there is a recorder to run.
    pub recorder: bool,
    /// Seconds the delayed rows wait; none of them at 0.
    pub delay: u32,
}

/// A row offered: its name, a word under it, its icon, and what it asks,
/// as `yokoso msg shot` takes it; nothing where it can do nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub about: String,
    pub icon: &'static str,
    pub ask: Vec<String>,
}

impl Offer {
    pub fn rows(&self) -> Vec<Entry> {
        let entry = |name: &str, about: &str, icon: &'static str, ask: &[&str]| Entry {
            name: name.to_owned(),
            about: about.to_owned(),
            icon,
            ask: ask.iter().map(|word| (*word).to_owned()).collect(),
        };
        let kinds = [
            ("Area", "A part of the screen, chosen", "area", "area"),
            ("Screen", "All of the screen in focus", "screen", "screen"),
            ("Window", "The window in focus", "window", "window"),
        ];
        let mut rows: Vec<Entry> = kinds
            .iter()
            .map(|(name, about, icon, ask)| entry(name, about, icon, &[ask]))
            .collect();
        rows.push(if self.recording {
            entry(
                "Stop recording",
                "The file is finished and told of",
                "record",
                &["stop"],
            )
        } else if self.recorder {
            entry(
                "Record screen",
                "Until stopped here or on the bar",
                "record",
                &["record"],
            )
        } else {
            entry(
                "No recorder is installed",
                "wf-recorder or gpu-screen-recorder, or one named in the settings",
                "record",
                &[],
            )
        });
        if self.delay > 0 {
            let seconds = self.delay.to_string();
            rows.extend(kinds.iter().map(|(name, about, icon, ask)| {
                entry(&format!("{name} in {seconds} s"), about, icon, &[ask, &seconds])
            }));
        }
        rows.push(entry(
            "Open the folder",
            "Where screenshots are saved",
            "folder",
            &["folder"],
        ));
        rows
    }
}

/// Screenshots asked for and the recording going on.
#[derive(Default)]
pub struct Shot {
    pub recording: Option<Recording>,
    /// The file last saved, a picture or a recording.
    pub last: Option<PathBuf>,
    /// What niri was last asked.
    asked: Option<Value>,
    /// The files its own notifications are of, by their ids.
    files: HashMap<u32, PathBuf>,
    notes: u32,
}

impl Shot {
    /// Asks niri for a screenshot of `kind`, saved in `folder`.
    pub fn take(&mut self, kind: Kind, folder: &Path) {
        if let Err(error) = std::fs::create_dir_all(folder) {
            tracing::warn!(%error, folder = %folder.display(), "no folder for screenshots");
        }
        let action = action(kind, &folder.join(name("Screenshot", &now(), "png")));
        crate::niri::act(action.clone());
        self.asked = Some(action);
    }

    /// Starts the recorder `set` names, or the one installed, writing into
    /// `videos`; `send` hears of its ending.
    pub fn record(
        &mut self,
        set: &str,
        videos: &Path,
        send: impl Fn(Said) -> bool + Send + 'static,
    ) -> Result<(), String> {
        if self.recording.is_some() {
            return Err("a recording is going on".into());
        }
        let template = recorder(set, installed).ok_or("no recorder is installed")?;
        std::fs::create_dir_all(videos).map_err(|error| format!("{}: {error}", videos.display()))?;
        let file = videos.join(name("Recording", &now(), "mp4"));
        let words = command(&template, &file);
        let (program, args) = words.split_first().ok_or("the recorder's command is empty")?;
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| format!("{program}: {error}"))?;
        let pid = child.id();
        let ended = file.clone();
        let spawned = std::thread::Builder::new().name("recorder".into()).spawn(move || {
            let _ = child.wait();
            send(Said::Ended(ended));
        });
        if let Err(error) = spawned {
            tracing::warn!(%error, "no thread for the recorder");
        }
        tracing::info!(pid, file = %file.display(), "recording");
        self.recording = Some(Recording {
            pid,
            file,
            stopping: false,
        });
        Ok(())
    }

    /// Asks the recorder to end, as a Ctrl+C at its terminal would: it
    /// finishes its file. Whether one was going on.
    pub fn stop(&mut self) -> bool {
        let Some(recording) = &mut self.recording else {
            return false;
        };
        recording.stopping = true;
        if let Some(pid) = i32::try_from(recording.pid)
            .ok()
            .and_then(rustix::process::Pid::from_raw)
            && let Err(error) = rustix::process::kill_process(pid, rustix::process::Signal::INT)
        {
            tracing::warn!(%error, "the recorder not asked to stop");
        }
        true
    }

    /// What the launcher may offer now, by the config's recorder and delay.
    pub fn offer(&self, set: &str, delay: u32) -> Offer {
        Offer {
            recording: self.recording.is_some(),
            recorder: recorder(set, installed).is_some(),
            delay,
        }
    }

    /// A notification of its own, saying `summary` and `body`; of `file`
    /// where there is one, to open, copy the path of, or delete.
    pub fn note(&mut self, summary: &str, body: String, file: Option<&Path>, picture: Option<Picture>) -> Notification {
        let since = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        // Counted on from the time, so one kept from a run before is not met.
        let id = FIRST_ID + (since % 250_000_000) as u32 + self.notes;
        self.notes += 1;
        let mut actions = Vec::new();
        if let Some(file) = file {
            self.files.insert(id, file.to_owned());
            actions = [("open", "Open"), ("copy", "Copy path"), ("delete", "Delete")]
                .map(|(key, label)| (key.to_owned(), label.to_owned()))
                .to_vec();
        }
        Notification {
            id,
            app: "Capture".into(),
            summary: summary.to_owned(),
            body,
            image: picture,
            actions,
            default_action: file.is_some(),
            at: since as i64,
            ..Notification::default()
        }
    }

    /// Does what `key` of the notification `id` asks, if it is one of its
    /// own: opens its file or deletes it. The text to copy, for its path.
    pub fn act(&mut self, id: u32, key: &str) -> Option<String> {
        let path = self.files.remove(&id)?;
        match key {
            "copy" => return Some(path.to_string_lossy().into_owned()),
            "delete" => {
                if let Err(error) = std::fs::remove_file(&path) {
                    tracing::warn!(%error, path = %path.display(), "not deleted");
                }
                if self.last.as_ref() == Some(&path) {
                    self.last = None;
                }
            }
            _ => open(&path),
        }
        None
    }

    /// What `msg dump` says of it.
    pub fn dump(&self) -> Value {
        json!({
            "recording": self.recording.is_some(),
            "file": self.recording.as_ref().map(|recording| recording.file.display().to_string()),
            "last": self.last.as_ref().map(|last| last.display().to_string()),
            "asked": self.asked,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_named_by_its_day_and_time() {
        let at = chrono::NaiveDate::from_ymd_opt(2026, 3, 9)
            .and_then(|day| day.and_hms_opt(7, 5, 2))
            .expect("a day");
        assert_eq!(
            name("Screenshot", &at, "png"),
            "Screenshot from 2026-03-09 07-05-02.png"
        );
        assert_eq!(name("Recording", &at, "mp4"), "Recording from 2026-03-09 07-05-02.mp4");
    }

    #[test]
    fn the_recorder_is_the_one_set_else_the_first_installed() {
        assert_eq!(
            recorder(" zyxw-rec {file} ", |_| true).as_deref(),
            Some("zyxw-rec {file}")
        );
        assert_eq!(recorder("", |_| true).as_deref(), Some("wf-recorder -f {file}"));
        let other = recorder("", |name| name == "gpu-screen-recorder").expect("one installed");
        assert!(other.starts_with("gpu-screen-recorder ") && other.ends_with(" -o {file}"));
        assert_eq!(recorder("", |_| false), None);
    }

    #[test]
    fn the_file_goes_into_the_command_as_one_word() {
        let file = Path::new("/videos/Recording from 2026-03-09 07-05-02.mp4");
        assert_eq!(
            command("wf-recorder  -f {file}", file),
            ["wf-recorder", "-f", "/videos/Recording from 2026-03-09 07-05-02.mp4"]
        );
        assert_eq!(
            command("rec --out={file}", Path::new("/v/a.mp4")),
            ["rec", "--out=/v/a.mp4"]
        );
        assert!(command("  ", file).is_empty());
    }

    #[test]
    fn niri_is_asked_as_its_ipc_spells_it() {
        let path = Path::new("/shots/a.png");
        assert_eq!(action(Kind::Area, path)["Screenshot"]["path"], "/shots/a.png");
        assert_eq!(action(Kind::Screen, path)["ScreenshotScreen"]["write_to_disk"], true);
        assert_eq!(action(Kind::Window, path)["ScreenshotWindow"]["id"], Value::Null);
        assert_eq!(Kind::parse("window"), Some(Kind::Window));
        assert_eq!(Kind::parse("all"), None);
    }

    #[test]
    fn the_rows_turn_with_the_recording_and_the_delay() {
        let asks = |offer: Offer| -> Vec<String> { offer.rows().into_iter().map(|row| row.ask.join(" ")).collect() };
        let offer = Offer {
            recording: false,
            recorder: true,
            delay: 3,
        };
        assert_eq!(
            asks(offer),
            [
                "area", "screen", "window", "record", "area 3", "screen 3", "window 3", "folder"
            ]
        );
        let recording = Offer {
            recording: true,
            delay: 0,
            ..offer
        };
        assert_eq!(asks(recording), ["area", "screen", "window", "stop", "folder"]);
        let none = Offer {
            recorder: false,
            delay: 0,
            ..offer
        };
        assert_eq!(none.rows()[3].name, "No recorder is installed");
        assert!(none.rows()[3].ask.is_empty());
    }

    #[test]
    fn its_notifications_are_its_own_to_act_on() {
        let mut shot = Shot::default();
        let note = shot.note("Screenshot saved", "a.png".into(), Some(Path::new("/zyxw/a.png")), None);
        assert!(note.id >= FIRST_ID && note.default_action);
        assert_eq!(note.actions.len(), 3);
        assert_eq!(shot.act(note.id, "copy").as_deref(), Some("/zyxw/a.png"));
        // Once: the notification is gone with what was done.
        assert_eq!(shot.act(note.id, "copy"), None);
        assert_eq!(shot.act(7, "delete"), None);
        let failed = shot.note("Recording failed", String::new(), None, None);
        assert!(failed.actions.is_empty() && failed.id != note.id);
    }
}
