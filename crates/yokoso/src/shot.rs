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
    time::Instant,
};

use serde_json::{Value, json};
use yokoso_ui::picture::Picture;

use crate::{
    config::{Record, RecordAudio, RecordBackend, RecordCodec, RecordFormat, RecordQuality, Shot as ShotConfig},
    notify::Notification,
};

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

/// A rectangular screen region selected for area recording.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

impl Region {
    /// Geometry string for `wf-recorder` and `wl-screenrec`: `x,y wxh`.
    pub fn slurp_geometry(self) -> String {
        format!("{},{} {}x{}", self.x, self.y, self.w, self.h)
    }

    /// Geometry string for `gpu-screen-recorder`: `wxh+x+y`.
    pub fn gsr_region(self) -> String {
        format!("{}x{}+{}+{}", self.w, self.h, self.x, self.y)
    }
}

/// Parses `slurp -f "%x %y %w %h"` output into a [`Region`].
pub fn parse_slurp_region(text: &str) -> Option<Region> {
    let mut parts = text.split_whitespace();
    let x: i32 = parts.next()?.parse().ok()?;
    let y: i32 = parts.next()?.parse().ok()?;
    let w: u32 = parts.next()?.parse().ok()?;
    let h: u32 = parts.next()?.parse().ok()?;
    (w > 0 && h > 0).then_some(Region { x, y, w, h })
}

/// Prompts the user to select an area via `slurp` on a background thread.
pub fn pick_area(send: impl Fn(Said) -> bool + Send + 'static) -> Result<(), String> {
    if !installed("slurp") {
        return Err("slurp is not installed".into());
    }
    std::thread::Builder::new()
        .name("area-pick".into())
        .spawn(move || {
            let output = Command::new("slurp")
                .args(["-f", "%x %y %w %h"])
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output();
            let region = output
                .ok()
                .filter(|out| out.status.success())
                .and_then(|out| String::from_utf8(out.stdout).ok())
                .and_then(|text| parse_slurp_region(&text));
            let _ = send(Said::Region(region));
        })
        .map_err(|error| format!("no thread for area selection: {error}"))?;
    Ok(())
}

/// What this module tells the shell.
pub enum Said {
    /// A picture landed in the folder watched, with it made small.
    Saved(PathBuf, Option<Picture>),
    /// The recorder ended: the file it was to write.
    Ended(PathBuf),
    /// Asynchronous `slurp` area selection completed (`None` if cancelled).
    Region(Option<Region>),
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

/// Resolved concrete recorder backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResolvedBackend {
    GpuScreenRecorder,
    WlScreenrec,
    WfRecorder,
}

impl ResolvedBackend {
    pub fn name(self) -> &'static str {
        match self {
            ResolvedBackend::GpuScreenRecorder => "gpu-screen-recorder",
            ResolvedBackend::WlScreenrec => "wl-screenrec",
            ResolvedBackend::WfRecorder => "wf-recorder",
        }
    }
}

/// Resolves which concrete recorder binary will be used for `backend`.
pub fn resolve_backend(backend: RecordBackend, is_installed: impl Fn(&str) -> bool) -> Option<ResolvedBackend> {
    match backend {
        RecordBackend::GpuScreenRecorder => {
            is_installed("gpu-screen-recorder").then_some(ResolvedBackend::GpuScreenRecorder)
        }
        RecordBackend::WlScreenrec => is_installed("wl-screenrec").then_some(ResolvedBackend::WlScreenrec),
        RecordBackend::WfRecorder => is_installed("wf-recorder").then_some(ResolvedBackend::WfRecorder),
        RecordBackend::Auto => {
            if is_installed("gpu-screen-recorder") {
                Some(ResolvedBackend::GpuScreenRecorder)
            } else if is_installed("wl-screenrec") {
                Some(ResolvedBackend::WlScreenrec)
            } else if is_installed("wf-recorder") {
                Some(ResolvedBackend::WfRecorder)
            } else {
                None
            }
        }
    }
}

/// Resolves the VAAPI DRM render device: explicit `device` if set, otherwise the
/// integrated GPU render node discovered via sysfs (never waking discrete GPUs).
pub fn effective_device(device: &str) -> Option<String> {
    let trimmed = device.trim();
    if !trimmed.is_empty() {
        return Some(trimmed.to_owned());
    }
    crate::doctor::preferred_igpu_node(&crate::doctor::drm_render_nodes())
}

/// Builds the full argv for recording `file` (and optional `region`), using either
/// `shot.recorder` if set or an optimized hardware-accelerated command from `[shot.record]`.
pub fn build_record_command(
    shot: &ShotConfig,
    file: &Path,
    region: Option<Region>,
    dri_device: Option<&str>,
    is_installed: impl Fn(&str) -> bool,
) -> Option<(Vec<String>, String)> {
    let custom = shot.recorder.trim();
    if !custom.is_empty() {
        let mut words = command(custom, file);
        if let Some(region) = region {
            let geom = region.slurp_geometry();
            for word in &mut words {
                *word = word.replace("{geometry}", &geom);
            }
        }
        return (!words.is_empty()).then_some((words, "custom recorder".into()));
    }
    let rec = &shot.record;
    let backend = resolve_backend(rec.backend, is_installed)?;
    let file_str = file.to_string_lossy().into_owned();
    let argv = match backend {
        ResolvedBackend::GpuScreenRecorder => build_gsr_args(rec, &file_str, region),
        ResolvedBackend::WfRecorder => build_wf_recorder_args(rec, &file_str, region, dri_device),
        ResolvedBackend::WlScreenrec => build_wl_screenrec_args(rec, &file_str, region, dri_device),
    };
    let summary = record_summary(backend, rec, dri_device, region.is_some());
    Some((argv, summary))
}

fn build_gsr_args(rec: &Record, file: &str, region: Option<Region>) -> Vec<String> {
    let mut args = vec!["gpu-screen-recorder".into()];
    match region {
        Some(r) => {
            args.extend(["-w".into(), "region".into(), "-region".into(), r.gsr_region()]);
        }
        None => {
            args.extend(["-w".into(), "screen".into()]);
        }
    }
    args.extend(["-f".into(), rec.fps.to_string()]);
    let quality = match rec.quality {
        RecordQuality::Medium => "medium",
        RecordQuality::High => "high",
        RecordQuality::VeryHigh => "very_high",
    };
    args.extend(["-q".into(), quality.into()]);
    let codec = match rec.codec {
        RecordCodec::Auto => "auto",
        RecordCodec::H264 => "h264",
        RecordCodec::Hevc => "hevc",
        RecordCodec::Av1 => "av1",
    };
    args.extend(["-k".into(), codec.into()]);
    let container = match rec.format {
        RecordFormat::Mp4 => "mp4",
        RecordFormat::Mkv => "mkv",
    };
    args.extend(["-c".into(), container.into()]);
    if !rec.cursor {
        args.extend(["-cursor".into(), "no".into()]);
    }
    match rec.audio {
        RecordAudio::None => {}
        RecordAudio::System => args.extend(["-a".into(), "default_output".into()]),
        RecordAudio::Mic => args.extend(["-a".into(), "default_input".into()]),
        RecordAudio::Both => args.extend(["-a".into(), "default_output|default_input".into()]),
    }
    args.extend(["-o".into(), file.to_owned()]);
    args
}

fn build_wf_recorder_args(rec: &Record, file: &str, region: Option<Region>, dri: Option<&str>) -> Vec<String> {
    let mut args = vec!["wf-recorder".into()];
    if let Some(dev) = dri {
        let codec = match rec.codec {
            RecordCodec::Auto | RecordCodec::H264 => "h264_vaapi",
            RecordCodec::Hevc => "hevc_vaapi",
            RecordCodec::Av1 => "av1_vaapi",
        };
        let qp = match rec.quality {
            RecordQuality::Medium => "qp=28",
            RecordQuality::High => "qp=22",
            RecordQuality::VeryHigh => "qp=18",
        };
        args.extend([
            "-d".into(),
            dev.to_owned(),
            "-c".into(),
            codec.into(),
            "-F".into(),
            "scale_vaapi=format=nv12".into(),
            "-p".into(),
            qp.into(),
        ]);
    } else {
        let crf = match rec.quality {
            RecordQuality::Medium => "crf=26",
            RecordQuality::High => "crf=20",
            RecordQuality::VeryHigh => "crf=16",
        };
        args.extend([
            "-c".into(),
            "libx264".into(),
            "-p".into(),
            "preset=veryfast".into(),
            "-p".into(),
            crf.into(),
        ]);
    }
    args.extend(["-r".into(), rec.fps.to_string()]);
    match rec.audio {
        RecordAudio::None => {}
        RecordAudio::System | RecordAudio::Both => args.push("--audio".into()),
        RecordAudio::Mic => args.push("--audio=@DEFAULT_AUDIO_SOURCE@".into()),
    }
    if let Some(r) = region {
        args.extend(["-g".into(), r.slurp_geometry()]);
    }
    args.extend(["-f".into(), file.to_owned()]);
    args
}

fn build_wl_screenrec_args(rec: &Record, file: &str, region: Option<Region>, dri: Option<&str>) -> Vec<String> {
    let mut args = vec!["wl-screenrec".into()];
    if let Some(dev) = dri {
        args.extend(["--dri-device".into(), dev.to_owned()]);
    }
    let codec = match rec.codec {
        RecordCodec::Auto => "auto",
        RecordCodec::H264 => "avc",
        RecordCodec::Hevc => "hevc",
        RecordCodec::Av1 => "av1",
    };
    args.extend(["--codec".into(), codec.into()]);
    let bitrate = match rec.quality {
        RecordQuality::Medium => "5MB",
        RecordQuality::High => "10MB",
        RecordQuality::VeryHigh => "20MB",
    };
    args.extend(["-b".into(), bitrate.into()]);
    if !rec.cursor {
        args.push("--no-cursor".into());
    }
    match rec.audio {
        RecordAudio::None => {}
        RecordAudio::System | RecordAudio::Both => args.push("--audio".into()),
        RecordAudio::Mic => args.extend([
            "--audio".into(),
            "--audio-device".into(),
            "@DEFAULT_AUDIO_SOURCE@".into(),
        ]),
    }
    if let Some(r) = region {
        args.extend(["-g".into(), r.slurp_geometry()]);
    }
    args.extend(["-f".into(), file.to_owned()]);
    args
}

fn record_summary(backend: ResolvedBackend, rec: &Record, dri: Option<&str>, area: bool) -> String {
    let target = if area { "area" } else { "screen" };
    let codec = match rec.codec {
        RecordCodec::Auto => "auto",
        RecordCodec::H264 => "H.264",
        RecordCodec::Hevc => "HEVC",
        RecordCodec::Av1 => "AV1",
    };
    let accel = if matches!(backend, ResolvedBackend::WfRecorder) && dri.is_some() {
        " VAAPI"
    } else {
        ""
    };
    format!("{} · {target} · {} fps · {codec}{accel}", backend.name(), rec.fps)
}

/// Formats elapsed recording seconds as `MM:SS` or `H:MM:SS`.
pub fn format_elapsed(secs: u64) -> String {
    let hours = secs / 3600;
    let mins = (secs % 3600) / 60;
    let rem = secs % 60;
    if hours > 0 {
        format!("{hours}:{mins:02}:{rem:02}")
    } else {
        format!("{mins:02}:{rem:02}")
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
    pub started: Instant,
    pub summary: String,
    /// Asked to stop: its ending is no surprise.
    pub stopping: bool,
}

impl Recording {
    pub fn elapsed_secs(&self) -> u64 {
        self.started.elapsed().as_secs()
    }
}

/// What the launcher's capture rows are made from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Offer {
    pub recording: bool,
    /// Whether there is a recorder to run.
    pub recorder: bool,
    /// Whether area recording is available (`slurp` installed and recorder supports region).
    pub area_record: bool,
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
        if self.recording {
            rows.push(entry(
                "Stop recording",
                "The file is finished and told of",
                "record",
                &["stop"],
            ));
        } else if self.recorder {
            rows.push(entry(
                "Record screen",
                "Until stopped here or on the bar",
                "record",
                &["record"],
            ));
            if self.area_record {
                rows.push(entry(
                    "Record area",
                    "Select a region with slurp and record it",
                    "area",
                    &["record", "area"],
                ));
            }
        } else {
            rows.push(entry(
                "No recorder is installed",
                "gpu-screen-recorder, wl-screenrec, or wf-recorder, or one set in settings",
                "record",
                &[],
            ));
        }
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
        crate::compositor::desktop().perform(action.clone());
        self.asked = Some(action);
    }

    /// Starts recording according to `shot` configuration (and optional `region`),
    /// writing into `videos`; `send` hears of its ending.
    pub fn record(
        &mut self,
        shot: &ShotConfig,
        videos: &Path,
        region: Option<Region>,
        send: impl Fn(Said) -> bool + Send + 'static,
    ) -> Result<(), String> {
        if self.recording.is_some() {
            return Err("a recording is going on".into());
        }
        let dri = effective_device(&shot.record.device);
        let ext = if shot.recorder.trim().is_empty() {
            shot.record.format.extension()
        } else {
            "mp4"
        };
        std::fs::create_dir_all(videos).map_err(|error| format!("{}: {error}", videos.display()))?;
        let file = videos.join(name("Recording", &now(), ext));
        let (words, summary) =
            build_record_command(shot, &file, region, dri.as_deref(), installed).ok_or("no recorder is installed")?;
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
        tracing::info!(pid, %summary, file = %file.display(), "recording");
        self.recording = Some(Recording {
            pid,
            file,
            started: Instant::now(),
            summary,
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
    pub fn offer(&self, shot: &ShotConfig) -> Offer {
        let custom = shot.recorder.trim();
        let has_recorder = !custom.is_empty() || resolve_backend(shot.record.backend, installed).is_some();
        let supports_area = if custom.is_empty() {
            has_recorder && installed("slurp")
        } else {
            custom.contains("{geometry}") && installed("slurp")
        };
        Offer {
            recording: self.recording.is_some(),
            recorder: has_recorder,
            area_record: supports_area,
            delay: shot.delay,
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
            "elapsed": self.recording.as_ref().map(Recording::elapsed_secs),
            "summary": self.recording.as_ref().map(|recording| recording.summary.as_str()),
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
    fn builds_hardware_accelerated_commands_and_custom_overrides() {
        let file = Path::new("/videos/out.mp4");
        let region = Region {
            x: 100,
            y: 50,
            w: 1280,
            h: 720,
        };

        // Custom command override takes priority and expands {file} and {geometry}.
        let custom = ShotConfig {
            recorder: " zyxw-rec -g {geometry} {file} ".into(),
            ..Default::default()
        };
        let (argv, _) = build_record_command(&custom, file, Some(region), None, |_| true).expect("custom");
        assert_eq!(argv, ["zyxw-rec", "-g", "100,50 1280x720", "/videos/out.mp4"]);

        // Auto prefers gpu-screen-recorder when all are installed.
        let mut cfg = ShotConfig::default();
        cfg.record.audio = RecordAudio::Both;
        cfg.record.cursor = false;
        let (gsr, _) =
            build_record_command(&cfg, file, Some(region), Some("/dev/dri/renderD128"), |_| true).expect("gsr");
        assert_eq!(gsr[0], "gpu-screen-recorder");
        assert!(gsr.windows(2).any(|w| w == ["-region", "1280x720+100+50"]));
        assert!(gsr.windows(2).any(|w| w == ["-a", "default_output|default_input"]));
        assert!(gsr.windows(2).any(|w| w == ["-cursor", "no"]));

        // wf-recorder uses VAAPI on the integrated GPU render node when available.
        cfg.record.backend = RecordBackend::WfRecorder;
        cfg.record.codec = RecordCodec::Hevc;
        let (wf, summary) = build_record_command(&cfg, file, None, Some("/dev/dri/renderD128"), |b| b == "wf-recorder")
            .expect("wf-recorder");
        assert_eq!(wf[0], "wf-recorder");
        assert!(wf.windows(2).any(|w| w == ["-d", "/dev/dri/renderD128"]));
        assert!(wf.windows(2).any(|w| w == ["-c", "hevc_vaapi"]));
        assert!(wf.windows(2).any(|w| w == ["-F", "scale_vaapi=format=nv12"]));
        assert!(summary.contains("VAAPI"));

        // wl-screenrec pins --dri-device and codec.
        cfg.record.backend = RecordBackend::WlScreenrec;
        cfg.record.codec = RecordCodec::H264;
        let (wl, _) = build_record_command(&cfg, file, Some(region), Some("/dev/dri/renderD128"), |b| {
            b == "wl-screenrec"
        })
        .expect("wl-screenrec");
        assert_eq!(wl[0], "wl-screenrec");
        assert!(wl.windows(2).any(|w| w == ["--dri-device", "/dev/dri/renderD128"]));
        assert!(wl.windows(2).any(|w| w == ["--codec", "avc"]));
        assert!(wl.windows(2).any(|w| w == ["-g", "100,50 1280x720"]));

        // Nothing installed returns None.
        assert!(build_record_command(&ShotConfig::default(), file, None, None, |_| false).is_none());
    }

    #[test]
    fn parses_slurp_region_and_formats_elapsed() {
        assert_eq!(
            parse_slurp_region("10 20 800 600\n"),
            Some(Region {
                x: 10,
                y: 20,
                w: 800,
                h: 600
            })
        );
        assert_eq!(parse_slurp_region("10 20 0 600"), None);
        assert_eq!(parse_slurp_region(""), None);
        assert_eq!(format_elapsed(5), "00:05");
        assert_eq!(format_elapsed(84), "01:24");
        assert_eq!(format_elapsed(3730), "1:02:10");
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
            area_record: false,
            delay: 3,
        };
        assert_eq!(
            asks(offer),
            [
                "area", "screen", "window", "record", "area 3", "screen 3", "window 3", "folder"
            ]
        );
        let with_area = Offer {
            area_record: true,
            delay: 0,
            ..offer
        };
        assert_eq!(
            asks(with_area),
            ["area", "screen", "window", "record", "record area", "folder"]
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
