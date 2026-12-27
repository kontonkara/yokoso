//! niri: what it says of its workspaces, windows and keyboard layouts, from
//! its event stream, kept as one picture; and the actions the bar asks of
//! it. Only what the bar shows is read; events it doesn't know are passed
//! over, so a newer niri never breaks it.

use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    time::Duration,
};

use serde::Deserialize;
use serde_json::Value;

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Workspace {
    pub id: u64,
    pub idx: u32,
    pub name: Option<String>,
    pub output: Option<String>,
    pub is_urgent: bool,
    pub is_active: bool,
    pub is_focused: bool,
    pub active_window_id: Option<u64>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Window {
    pub id: u64,
    pub title: Option<String>,
    pub app_id: Option<String>,
    pub pid: Option<i32>,
    pub workspace_id: Option<u64>,
    pub is_focused: bool,
    pub is_floating: bool,
    pub is_urgent: bool,
    pub layout: Layout,
}

fn default_true() -> bool {
    true
}

/// Target of a niri screencast.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum CastTarget {
    #[default]
    Nothing,
    Output(String),
    Window(u64),
}

impl CastTarget {
    fn from_value(value: Option<&Value>) -> Self {
        let Some(obj) = value.and_then(Value::as_object) else {
            return Self::Nothing;
        };
        if let Some(name) = obj.get("Output").and_then(|v| v.get("name")).and_then(Value::as_str) {
            return Self::Output(name.to_owned());
        }
        if let Some(id) = obj.get("Window").and_then(|v| v.get("id")).and_then(Value::as_u64) {
            return Self::Window(id);
        }
        Self::Nothing
    }
}

/// An active or paused screencast reported by niri's event stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cast {
    pub stream_id: u64,
    pub session_id: u64,
    pub kind: String,
    pub target: CastTarget,
    pub is_active: bool,
    pub pid: Option<i32>,
}

impl Cast {
    fn from_value(value: &Value) -> Option<Self> {
        let stream_id = value.get("stream_id")?.as_u64()?;
        let session_id = value.get("session_id").and_then(Value::as_u64).unwrap_or(0);
        let kind = value.get("kind").and_then(Value::as_str).unwrap_or("").to_owned();
        let target = CastTarget::from_value(value.get("target"));
        let is_active = value
            .get("is_active")
            .and_then(Value::as_bool)
            .unwrap_or_else(default_true);
        let pid = value
            .get("pid")
            .and_then(Value::as_i64)
            .and_then(|p| i32::try_from(p).ok());
        Some(Self {
            stream_id,
            session_id,
            kind,
            target,
            is_active,
            pid,
        })
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Layout {
    /// Its column and its place in the column, from 1; none when floating.
    pub pos_in_scrolling_layout: Option<(u32, u32)>,
    pub tile_size: (f64, f64),
    pub window_size: (i32, i32),
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct KeyboardLayouts {
    pub names: Vec<String>,
    pub current_idx: usize,
}

/// One hardware display mode reported by niri's `Outputs` IPC query.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct OutputMode {
    pub width: u16,
    pub height: u16,
    /// Refresh rate in millihertz (e.g. `240000` for 240.000 Hz).
    pub refresh_rate: u32,
    pub is_preferred: bool,
}

impl OutputMode {
    /// Refresh rate in hertz.
    pub fn hz(&self) -> f64 {
        f64::from(self.refresh_rate) / 1000.0
    }

    /// Mode specification accepted by `niri msg output <name> mode <spec>`.
    pub fn cli_arg(&self) -> String {
        format!("{}x{}@{:.3}", self.width, self.height, self.hz())
    }

    /// Resolution formatted as `WxH`.
    pub fn res_label(&self) -> String {
        format!("{}\u{00d7}{}", self.width, self.height)
    }

    /// Refresh rate formatted concisely (e.g. `240 Hz` or `59.95 Hz`).
    pub fn hz_label(&self) -> String {
        let hz = self.hz();
        if (hz - hz.round()).abs() < 0.02 {
            format!("{:.0} Hz", hz.round())
        } else {
            format!("{hz:.2} Hz")
        }
    }
}

/// Active logical geometry of an enabled niri output.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct OutputLogical {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale: f64,
    pub transform: String,
}

/// Which edge of another output this one should sit against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Above,
    Below,
}

impl OutputLogical {
    /// Logical origin that places `self` flush against `other` on `side`.
    ///
    /// Coordinates are the same ones `niri msg output position set` takes.
    pub fn place_against(&self, other: &Self, side: Side) -> (i32, i32) {
        let width = i32::try_from(self.width).unwrap_or(i32::MAX);
        let height = i32::try_from(self.height).unwrap_or(i32::MAX);
        let other_width = i32::try_from(other.width).unwrap_or(i32::MAX);
        let other_height = i32::try_from(other.height).unwrap_or(i32::MAX);
        match side {
            Side::Right => (other.x.saturating_add(other_width), other.y),
            Side::Left => (other.x.saturating_sub(width), other.y),
            Side::Below => (other.x, other.y.saturating_add(other_height)),
            Side::Above => (other.x, other.y.saturating_sub(height)),
        }
    }
}

/// Display information reported by niri's `Outputs` IPC query.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct OutputInfo {
    pub name: String,
    pub make: String,
    pub model: String,
    pub serial: Option<String>,
    pub modes: Vec<OutputMode>,
    pub current_mode: Option<usize>,
    pub vrr_supported: bool,
    pub vrr_enabled: bool,
    pub logical: Option<OutputLogical>,
}

impl OutputInfo {
    /// Whether this output is currently powered on.
    pub fn enabled(&self) -> bool {
        self.logical.is_some()
    }

    /// Currently active hardware mode, if any.
    pub fn active_mode(&self) -> Option<&OutputMode> {
        self.current_mode.and_then(|idx| self.modes.get(idx))
    }

    /// Active logical scale factor, defaulting to `1.0` when disabled.
    pub fn scale(&self) -> f64 {
        self.logical.as_ref().map_or(1.0, |l| l.scale)
    }

    /// Active transform string normalized to niri CLI values (`normal`, `90`, `180`, `270`).
    pub fn transform_cli(&self) -> &'static str {
        let raw = self.logical.as_ref().map_or("Normal", |l| l.transform.as_str());
        match raw.trim_start_matches('_').to_ascii_lowercase().as_str() {
            "90" => "90",
            "180" => "180",
            "270" => "270",
            _ => "normal",
        }
    }

    /// Human-readable make/model description, if available.
    pub fn description(&self) -> String {
        let make = self.make.trim();
        let model = self.model.trim();
        let brand = make.split_whitespace().next().unwrap_or("");
        match (make.is_empty(), model.is_empty()) {
            (true, true) => String::new(),
            (true, false) => model.to_owned(),
            (false, true) => make.to_owned(),
            (false, false) if brand.len() >= 2 && model.to_ascii_lowercase().contains(&brand.to_ascii_lowercase()) => {
                model.to_owned()
            }
            (false, false) => format!("{make} {model}"),
        }
    }
}

/// One live output configuration change applied via `niri msg output`.
#[derive(Clone, Debug, PartialEq)]
pub enum OutputChange {
    Power(bool),
    Mode(String),
    Scale(f64),
    Transform(&'static str),
    Vrr(bool),
    /// Logical origin. niri forgets it when its own output config reloads.
    Position(i32, i32),
}

impl OutputChange {
    /// Arguments passed after `niri msg output <name>`.
    pub fn args(&self) -> Vec<String> {
        match self {
            Self::Power(true) => vec!["on".into()],
            Self::Power(false) => vec!["off".into()],
            Self::Mode(spec) => vec!["mode".into(), spec.clone()],
            Self::Scale(scale) => {
                let s = format!("{scale:.2}");
                let trimmed = s.trim_end_matches('0').trim_end_matches('.');
                vec!["scale".into(), trimmed.to_owned()]
            }
            Self::Transform(t) => vec!["transform".into(), (*t).to_owned()],
            Self::Vrr(true) => vec!["vrr".into(), "on".into()],
            Self::Vrr(false) => vec!["vrr".into(), "off".into()],
            Self::Position(x, y) => vec!["position".into(), "set".into(), x.to_string(), y.to_string()],
        }
    }
}

/// One change, as niri tells it.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Workspaces(Vec<Workspace>),
    WorkspaceActivated {
        id: u64,
        focused: bool,
    },
    WorkspaceActiveWindow {
        workspace: u64,
        window: Option<u64>,
    },
    WorkspaceUrgency {
        id: u64,
        urgent: bool,
    },
    Windows(Vec<Window>),
    WindowOpenedOrChanged(Window),
    WindowClosed(u64),
    WindowFocus(Option<u64>),
    WindowUrgency {
        id: u64,
        urgent: bool,
    },
    WindowLayouts(Vec<(u64, Layout)>),
    KeyboardLayouts(KeyboardLayouts),
    KeyboardLayoutSwitched(usize),
    /// Full snapshot of current screencasts.
    Casts(Vec<Cast>),
    /// A single screencast started or updated.
    CastChanged(Cast),
    /// A screencast stream ended.
    CastStopped(u64),
    /// The stream is gone, or never came: niri is not there now.
    Lost,
}

/// One line of the event stream; None for an event the bar has no use for.
pub fn parse(line: &str) -> Option<Event> {
    let value: Value = serde_json::from_str(line).ok()?;
    let (name, body) = value.as_object()?.iter().next()?;
    fn field<T: serde::de::DeserializeOwned>(body: &Value, key: &str) -> Option<T> {
        serde_json::from_value(body.get(key).cloned().unwrap_or(Value::Null)).ok()
    }
    Some(match name.as_str() {
        "WorkspacesChanged" => Event::Workspaces(field(body, "workspaces")?),
        "WorkspaceActivated" => Event::WorkspaceActivated {
            id: field(body, "id")?,
            focused: field(body, "focused").unwrap_or(false),
        },
        "WorkspaceActiveWindowChanged" => Event::WorkspaceActiveWindow {
            workspace: field(body, "workspace_id")?,
            window: field(body, "active_window_id").flatten(),
        },
        "WorkspaceUrgencyChanged" => Event::WorkspaceUrgency {
            id: field(body, "id")?,
            urgent: field(body, "urgent")?,
        },
        "WindowsChanged" => Event::Windows(field(body, "windows")?),
        "WindowOpenedOrChanged" => Event::WindowOpenedOrChanged(field(body, "window")?),
        "WindowClosed" => Event::WindowClosed(field(body, "id")?),
        "WindowFocusChanged" => Event::WindowFocus(field(body, "id").flatten()),
        "WindowUrgencyChanged" => Event::WindowUrgency {
            id: field(body, "id")?,
            urgent: field(body, "urgent")?,
        },
        "WindowLayoutsChanged" => Event::WindowLayouts(field(body, "changes")?),
        "KeyboardLayoutsChanged" => Event::KeyboardLayouts(field(body, "keyboard_layouts")?),
        "KeyboardLayoutSwitched" => Event::KeyboardLayoutSwitched(field(body, "idx")?),
        "CastsChanged" => {
            let casts = field::<Vec<Value>>(body, "casts")?
                .iter()
                .filter_map(Cast::from_value)
                .collect();
            Event::Casts(casts)
        }
        "CastStartedOrChanged" => Event::CastChanged(Cast::from_value(body.get("cast")?)?),
        "CastStopped" => Event::CastStopped(field(body, "stream_id")?),
        _ => return None,
    })
}

/// All niri has said so far.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// niri answers: its stream is open.
    pub there: bool,
    pub workspaces: HashMap<u64, Workspace>,
    pub windows: HashMap<u64, Window>,
    pub layouts: KeyboardLayouts,
    /// Screencasts keyed by `stream_id`.
    pub casts: HashMap<u64, Cast>,
}

impl State {
    /// Takes `event` in. True when anything changed.
    pub fn apply(&mut self, event: Event) -> bool {
        let before = self.clone();
        self.there = true;
        match event {
            Event::Workspaces(all) => {
                self.workspaces = all.into_iter().map(|ws| (ws.id, ws)).collect();
            }
            Event::WorkspaceActivated { id, focused } => {
                let output = self.workspaces.get(&id).and_then(|ws| ws.output.clone());
                for ws in self.workspaces.values_mut() {
                    if ws.output == output {
                        ws.is_active = ws.id == id;
                    }
                    if focused {
                        ws.is_focused = ws.id == id;
                    }
                }
            }
            Event::WorkspaceActiveWindow { workspace, window } => {
                if let Some(ws) = self.workspaces.get_mut(&workspace) {
                    ws.active_window_id = window;
                }
            }
            Event::WorkspaceUrgency { id, urgent } => {
                if let Some(ws) = self.workspaces.get_mut(&id) {
                    ws.is_urgent = urgent;
                }
            }
            Event::Windows(all) => {
                self.windows = all.into_iter().map(|window| (window.id, window)).collect();
            }
            Event::WindowOpenedOrChanged(window) => {
                if window.is_focused {
                    for other in self.windows.values_mut() {
                        other.is_focused = false;
                    }
                }
                self.windows.insert(window.id, window);
            }
            Event::WindowClosed(id) => {
                self.windows.remove(&id);
            }
            Event::WindowFocus(id) => {
                for window in self.windows.values_mut() {
                    window.is_focused = Some(window.id) == id;
                }
            }
            Event::WindowUrgency { id, urgent } => {
                if let Some(window) = self.windows.get_mut(&id) {
                    window.is_urgent = urgent;
                }
            }
            Event::WindowLayouts(changes) => {
                for (id, layout) in changes {
                    if let Some(window) = self.windows.get_mut(&id) {
                        window.layout = layout;
                    }
                }
            }
            Event::KeyboardLayouts(layouts) => self.layouts = layouts,
            Event::KeyboardLayoutSwitched(idx) => self.layouts.current_idx = idx,
            Event::Casts(all) => {
                self.casts = all.into_iter().map(|cast| (cast.stream_id, cast)).collect();
            }
            Event::CastChanged(cast) => {
                self.casts.insert(cast.stream_id, cast);
            }
            Event::CastStopped(stream_id) => {
                self.casts.remove(&stream_id);
            }
            Event::Lost => *self = Self::default(),
        }
        *self != before
    }

    /// Currently active screencasts (excluding paused streams).
    pub fn active_casts(&self) -> Vec<&Cast> {
        let mut active: Vec<&Cast> = self.casts.values().filter(|c| c.is_active).collect();
        active.sort_by_key(|c| c.stream_id);
        active
    }

    /// Unique PipeWire cast `session_id`s that can be stopped via `StopCast`.
    pub fn pipewire_cast_sessions(&self) -> Vec<u64> {
        let mut ids: Vec<u64> = self
            .active_casts()
            .into_iter()
            .filter(|c| c.kind == "PipeWire")
            .map(|c| c.session_id)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    /// Human-readable descriptions of active casts (e.g. `"eDP-1 → obs"` or `"Firefox"`).
    pub fn cast_descriptions(&self) -> Vec<String> {
        let mut out = Vec::new();
        for cast in self.active_casts() {
            let what = match &cast.target {
                CastTarget::Output(name) => name.clone(),
                CastTarget::Window(id) => self
                    .windows
                    .get(id)
                    .and_then(|w| w.title.as_deref().or(w.app_id.as_deref()))
                    .map_or_else(|| "Window".into(), str::to_owned),
                CastTarget::Nothing => "Screen".into(),
            };
            let who = cast.pid.and_then(|pid| {
                self.windows
                    .values()
                    .find(|w| w.pid == Some(pid))
                    .and_then(|w| w.app_id.as_deref())
            });
            let line = match who {
                Some(app) if !app.is_empty() => format!("{what} \u{2192} {app}"),
                _ => what,
            };
            if !out.contains(&line) {
                out.push(line);
            }
        }
        out
    }

    /// Whether a focused non-floating window fills its active output (fullscreen).
    pub fn has_fullscreen(&self, output_size: impl Fn(&str) -> Option<(f32, f32)>) -> bool {
        self.windows.values().any(|w| {
            if !w.is_focused || w.is_floating {
                return false;
            }
            let Some(ws) = w.workspace_id.and_then(|id| self.workspaces.get(&id)) else {
                return false;
            };
            if !ws.is_active {
                return false;
            }
            let Some((ow, oh)) = ws.output.as_deref().and_then(&output_size) else {
                return false;
            };
            let (ww, wh) = w.layout.window_size;
            ww >= ow.round() as i32 - 1 && wh >= oh.round() as i32 - 1
        })
    }

    /// Whether the active workspace on `output` currently has a fullscreen window
    /// (a non-floating window filling `size`).
    pub fn output_has_fullscreen(&self, output: &str, size: (f32, f32)) -> bool {
        let Some(ws) = self
            .workspaces
            .values()
            .find(|ws| ws.is_active && ws.output.as_deref() == Some(output))
        else {
            return false;
        };
        let (ow, oh) = (size.0.round() as i32, size.1.round() as i32);
        self.windows.values().any(|w| {
            !w.is_floating
                && w.workspace_id == Some(ws.id)
                && w.layout.window_size.0 >= ow - 1
                && w.layout.window_size.1 >= oh - 1
        })
    }

    /// Whether the active workspace on `output` currently contains any window.
    pub fn output_is_occupied(&self, output: &str) -> bool {
        let Some(ws) = self
            .workspaces
            .values()
            .find(|ws| ws.is_active && ws.output.as_deref() == Some(output))
        else {
            return false;
        };
        self.windows.values().any(|w| w.workspace_id == Some(ws.id))
    }

    /// What of it shows, its words on resting aside: windows without their
    /// titles, which a terminal or a browser changes all the time.
    pub fn shown(&self) -> State {
        let mut shown = self.clone();
        for window in shown.windows.values_mut() {
            window.title = None;
        }
        shown
    }

    /// The workspaces on `output`, in niri's order.
    pub fn workspaces_on(&self, output: &str) -> Vec<&Workspace> {
        let mut on: Vec<&Workspace> = self
            .workspaces
            .values()
            .filter(|ws| ws.output.as_deref() == Some(output))
            .collect();
        on.sort_by_key(|ws| ws.idx);
        on
    }

    /// The columns of the workspace `id`, left to right: each its windows,
    /// top to bottom. Floating windows are in none.
    pub fn columns(&self, id: u64) -> Vec<Vec<&Window>> {
        let mut tiled: Vec<&Window> = self
            .windows
            .values()
            .filter(|window| window.workspace_id == Some(id) && !window.is_floating)
            .filter(|window| window.layout.pos_in_scrolling_layout.is_some())
            .collect();
        tiled.sort_by_key(|window| window.layout.pos_in_scrolling_layout);
        let mut columns: Vec<Vec<&Window>> = Vec::new();
        let mut last = None;
        for window in tiled {
            let column = window.layout.pos_in_scrolling_layout.map(|(column, _)| column);
            if column != last || columns.is_empty() {
                columns.push(Vec::new());
                last = column;
            }
            columns.last_mut().expect("pushed").push(window);
        }
        columns
    }
}

/// Where niri listens, if it runs.
fn socket() -> Option<String> {
    std::env::var("NIRI_SOCKET").ok().filter(|path| !path.is_empty())
}

/// Listens to niri on a thread of its own, sending each event it knows to
/// `send`. Lost, it says so, and tries again a while later: niri restarted
/// sends everything anew.
pub fn listen(send: impl Fn(Event) -> bool + Send + 'static) {
    let spawned = std::thread::Builder::new().name("niri".into()).spawn(move || {
        let mut wait = Duration::from_millis(250);
        loop {
            if let Some(path) = socket()
                && let Ok(mut stream) = UnixStream::connect(&path)
                && writeln!(stream, "\"EventStream\"").is_ok()
            {
                wait = Duration::from_millis(250);
                let mut lines = BufReader::new(stream).lines();
                // The first line answers the request; events come after.
                let _ = lines.next();
                for line in lines {
                    let Ok(line) = line else { break };
                    if let Some(event) = parse(&line)
                        && !send(event)
                    {
                        return;
                    }
                }
            }
            if !send(Event::Lost) {
                return;
            }
            std::thread::sleep(wait);
            wait = (wait * 2).min(Duration::from_secs(5));
        }
    });
    if let Err(error) = spawned {
        tracing::warn!(%error, "no thread for niri");
    }
}

/// Parses a niri `Outputs` IPC reply into a stably ordered list of outputs
/// (built-in laptop panels first, then alphabetical by connector name).
pub fn parse_outputs(reply: &str) -> Option<Vec<OutputInfo>> {
    let val: Value = serde_json::from_str(reply).ok()?;
    let map = val.get("Ok")?.get("Outputs")?.as_object()?;
    let mut list: Vec<OutputInfo> = map
        .iter()
        .filter_map(|(key, v)| {
            let mut info: OutputInfo = serde_json::from_value(v.clone()).ok()?;
            if info.name.is_empty() {
                info.name = key.clone();
            }
            Some(info)
        })
        .collect();
    list.sort_by(|a, b| {
        let builtin = |n: &str| n.starts_with("eDP") || n.starts_with("LVDS") || n.starts_with("DSI");
        builtin(&b.name)
            .cmp(&builtin(&a.name))
            .then_with(|| a.name.cmp(&b.name))
    });
    Some(list)
}

/// Synchronously queries niri's connected outputs over `$NIRI_SOCKET`.
pub fn outputs() -> Option<Vec<OutputInfo>> {
    let path = socket()?;
    let reply = UnixStream::connect(&path)
        .and_then(|mut stream| {
            stream.set_read_timeout(Some(Duration::from_secs(2)))?;
            writeln!(stream, "\"Outputs\"")?;
            let mut reply = String::new();
            BufReader::new(stream).read_line(&mut reply)?;
            Ok(reply)
        })
        .ok()?;
    parse_outputs(&reply)
}

/// Queries niri's outputs on a background thread and passes the result to `send`.
pub fn fetch_outputs(send: impl FnOnce(Option<Vec<OutputInfo>>) + Send + 'static) {
    if socket().is_none() {
        send(None);
        return;
    }
    let _ = std::thread::Builder::new().name("niri-outputs".into()).spawn(move || {
        send(outputs());
    });
}

/// Applies a live output configuration change via `niri msg output` on a
/// background thread, then re-fetches current outputs.
pub fn configure_output(
    name: String,
    change: OutputChange,
    done: impl FnOnce(Result<Vec<OutputInfo>, String>) + Send + 'static,
) {
    let _ = std::thread::Builder::new().name("niri-output".into()).spawn(move || {
        let mut cmd = std::process::Command::new("niri");
        cmd.args(["msg", "output", &name]).args(change.args());
        let result = match cmd.output() {
            Ok(out) if out.status.success() => outputs().ok_or_else(|| "Could not refresh outputs".to_owned()),
            Ok(out) => {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
                let stdout = String::from_utf8_lossy(&out.stdout).trim().to_owned();
                let msg = if !stderr.is_empty() {
                    stderr
                } else if !stdout.is_empty() {
                    stdout
                } else {
                    format!("niri exited with {}", out.status)
                };
                Err(msg)
            }
            Err(error) => Err(format!("Failed to run niri: {error}")),
        };
        done(result);
    });
}

/// Parses a niri `PickColor` IPC reply into 8-bit RGB channels.
fn parse_picked_color(reply: &str) -> Option<[u8; 3]> {
    let val: Value = serde_json::from_str(reply).ok()?;
    let rgb = val.get("Ok")?.get("PickedColor")?.get("rgb")?.as_array()?;
    if rgb.len() < 3 {
        return None;
    }
    let ch = |i: usize| -> Option<u8> {
        let v = rgb.get(i)?.as_f64()?;
        Some((v.clamp(0.0, 1.0) * 255.0).round() as u8)
    };
    Some([ch(0)?, ch(1)?, ch(2)?])
}

/// Asks niri to interactively pick a pixel color from the screen on a worker
/// thread, invoking `send` with `[r, g, b]` or `None` if cancelled.
pub fn pick_color(send: impl FnOnce(Option<[u8; 3]>) + Send + 'static) {
    let _ = std::thread::Builder::new().name("niri-color".into()).spawn(move || {
        // Let the launcher surface finish closing before niri grabs the pointer.
        std::thread::sleep(Duration::from_millis(160));
        let Some(path) = socket() else {
            send(None);
            return;
        };
        let picked = UnixStream::connect(&path)
            .and_then(|mut stream| {
                stream.set_read_timeout(Some(Duration::from_secs(120)))?;
                writeln!(stream, "\"PickColor\"")?;
                let mut reply = String::new();
                BufReader::new(stream).read_line(&mut reply)?;
                Ok(reply)
            })
            .ok()
            .and_then(|reply| parse_picked_color(&reply));
        send(picked);
    });
}

/// Asks niri to do `action`, as its IPC spells it, on a thread of its own:
/// the interface never waits on it.
pub fn act(action: Value) {
    let request = serde_json::json!({ "Action": action });
    let _ = std::thread::Builder::new().name("niri-action".into()).spawn(move || {
        let Some(path) = socket() else { return };
        let done = UnixStream::connect(&path).and_then(|mut stream| {
            stream.set_read_timeout(Some(Duration::from_secs(2)))?;
            writeln!(stream, "{request}")?;
            let mut reply = String::new();
            BufReader::new(stream).read_line(&mut reply)?;
            Ok(reply)
        });
        match done {
            Ok(reply) if reply.contains("\"Err\"") => tracing::warn!(%reply, "niri refused"),
            Ok(_) => {}
            Err(error) => tracing::warn!(%error, "niri not reached"),
        }
    });
}

/// This process's window with `app_id`, as niri describes it.
fn own_window(app_id: &str) -> Option<Value> {
    let path = socket()?;
    let pid = std::process::id();
    let reply = UnixStream::connect(&path)
        .and_then(|mut stream| {
            stream.set_read_timeout(Some(Duration::from_secs(2)))?;
            writeln!(stream, "\"Windows\"")?;
            let mut reply = String::new();
            BufReader::new(stream).read_line(&mut reply)?;
            Ok(reply)
        })
        .ok()?;
    let reply: Value = serde_json::from_str(&reply).ok()?;
    reply["Ok"]["Windows"]
        .as_array()?
        .iter()
        .find(|window| window["pid"].as_u64() == Some(u64::from(pid)) && window["app_id"] == app_id)
        .cloned()
}

/// Brings this process's window with `app_id` to the front, on a thread of
/// its own: niri knows it by its pid.
pub fn focus_own(app_id: &'static str) {
    let _ = std::thread::Builder::new().name("niri-focus".into()).spawn(move || {
        match own_window(app_id).and_then(|window| window["id"].as_u64()) {
            Some(id) => act(serde_json::json!({ "FocusWindow": { "id": id } })),
            None => tracing::warn!("niri does not know our window"),
        }
    });
}

/// Floats this process's window with `app_id` once it is there, if it
/// opened tiled: niri took the rules in only after it opened, the first
/// time they were written.
pub fn float_own(app_id: &'static str) {
    let _ = std::thread::Builder::new().name("niri-float".into()).spawn(move || {
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(100));
            if let Some(window) = own_window(app_id) {
                if window["is_floating"] == false
                    && let Some(id) = window["id"].as_u64()
                {
                    act(serde_json::json!({ "MoveWindowToFloating": { "id": id } }));
                }
                return;
            }
        }
    });
}

/// Optional window focus-ring, border, and tab-indicator colors written to
/// `niri.kdl` when `look.sync_niri_colors` is enabled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BorderColors {
    pub active: String,
    pub inactive: String,
    pub urgent: String,
}

/// A logical-pixel length for a niri rule: whole numbers stay whole.
fn px(value: f32) -> String {
    let rounded = (value * 10.0).round() / 10.0;
    if (rounded - rounded.round()).abs() < 0.05 {
        format!("{}", rounded.round() as i32)
    } else {
        format!("{rounded:.1}")
    }
}

/// What yokoso needs of niri's config, in a file of its own for niri to
/// take in with `include optional=true "~/.local/state/yokoso/niri.kdl"`:
/// the settings window floats, and the wallpaper's blurred copy goes behind
/// the overview. Without it all works, the window tiled, the overview bare.
/// Activation tokens need no line here: niri honors the ones asked for
/// from the shell's layers by an input's serial as they are, with no
/// `honor-xdg-activation-with-invalid-serial`.
/// `bar_radius` rounds a whole bar in niri; `None` leaves that bar on a
/// client region, with the other glass surfaces.
pub fn rules(settings_app_id: &str, live: bool, bar_radius: Option<f32>, colors: Option<&BorderColors>) -> String {
    let mut out = format!(
        "// Written by yokoso: it won't stay if it's changed here.\n\
         window-rule {{\n    match app-id=\"^{settings_app_id}$\"\n    open-floating true\n"
    );
    if live {
        // The settings window is glass too. With no blur region requested,
        // niri draws nothing extra for this block.
        out.push_str("    background-effect {\n        xray false\n    }\n");
    }
    out.push_str("}\nlayer-rule {\n    match namespace=\"^yokoso-backdrop$\"\n    place-within-backdrop true\n}\n");
    if let Some(radius) = bar_radius {
        // The whole bar's buffer is the pill, so niri can round the blur
        // itself. A client region would stair-step that corner.
        let radius = px(radius);
        out.push_str(&format!(
            "layer-rule {{\n    \
             match namespace=\"^yokoso-bar$\"\n    \
             geometry-corner-radius {radius}\n    \
             background-effect {{\n        \
             blur true\n"
        ));
        if live {
            out.push_str("        xray false\n");
        }
        out.push_str("    }\n}\n");
    }
    if live {
        // Panels, the launcher, toasts and the OSD are larger than their
        // cards (shadow, and the room an opening card travels through), so
        // they still send a region. The catcher, wallpaper, backdrop and
        // dim overlay stay out: a full-screen layer would blur the output.
        out.push_str("layer-rule {\n");
        if bar_radius.is_none() {
            out.push_str("    match namespace=\"^yokoso-bar$\"\n");
        }
        out.push_str(concat!(
            "    match namespace=\"^yokoso-panel$\"\n",
            "    match namespace=\"^yokoso-launcher$\"\n",
            "    match namespace=\"^yokoso-toasts$\"\n",
            "    match namespace=\"^yokoso-osd$\"\n",
            "    background-effect {\n",
            "        xray false\n",
            "    }\n",
            "}\n",
        ));
    }
    if let Some(colors) = colors {
        out.push_str(&format!(
            "layout {{\n\
             \x20   focus-ring {{\n\
             \x20       active-color \"{active}\"\n\
             \x20       inactive-color \"{inactive}\"\n\
             \x20       urgent-color \"{urgent}\"\n\
             \x20   }}\n\
             \x20   border {{\n\
             \x20       active-color \"{active}\"\n\
             \x20       inactive-color \"{inactive}\"\n\
             \x20       urgent-color \"{urgent}\"\n\
             \x20   }}\n\
             \x20   tab-indicator {{\n\
             \x20       active-color \"{active}\"\n\
             \x20       inactive-color \"{inactive}\"\n\
             \x20       urgent-color \"{urgent}\"\n\
             \x20   }}\n\
             }}\n",
            active = colors.active,
            inactive = colors.inactive,
            urgent = colors.urgent,
        ));
    }
    out
}

/// The rules written where the include looks, unless they are there already:
/// niri reads the file again each time it changes.
/// Whether they were written now.
pub fn write_rules(settings_app_id: &str, live: bool, bar_radius: Option<f32>, colors: Option<&BorderColors>) -> bool {
    let path = crate::notes::Store::path().with_file_name("niri.kdl");
    let rules = rules(settings_app_id, live, bar_radius, colors);
    if std::fs::read_to_string(&path).is_ok_and(|now| now == rules) {
        return false;
    }
    let new = path.with_extension("kdl.new");
    let written = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&new, &rules))
        .and_then(|()| std::fs::rename(&new, &path));
    if let Err(error) = &written {
        tracing::warn!(%error, path = %path.display(), "niri's rules not written");
    }
    // niri's watcher may have missed it, as when it started just now: it
    // reads its config again at once.
    if written.is_ok() {
        act(serde_json::json!({ "LoadConfigFile": { "path": null } }));
    }
    written.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rules_float_the_settings_window_by_its_app_id() {
        let plain = rules("yokoso-settings", false, None, None);
        assert!(plain.contains("match app-id=\"^yokoso-settings$\"\n    open-floating true\n"));
        assert!(plain.contains("match namespace=\"^yokoso-backdrop$\"\n    place-within-backdrop true\n"));
        assert!(!plain.contains("xray false"));
        assert!(!plain.contains("focus-ring"));
        assert!(!plain.contains("geometry-corner-radius"));
        assert!(plain.starts_with("// "));
        let blurred = rules("yokoso-settings", true, None, None);
        assert!(blurred.contains("    match namespace=\"^yokoso-bar$\"\n"));
        assert!(blurred.contains("    match namespace=\"^yokoso-panel$\"\n"));
        assert!(blurred.contains("    match namespace=\"^yokoso-launcher$\"\n"));
        assert!(blurred.contains("    match namespace=\"^yokoso-toasts$\"\n"));
        assert!(blurred.contains("    match namespace=\"^yokoso-osd$\"\n"));
        assert!(blurred.contains("    background-effect {\n        xray false\n    }\n"));
        assert!(!blurred.contains("geometry-corner-radius"));
        assert!(!blurred.contains("yokoso-catcher"));
        assert!(!blurred.contains("yokoso-dim"));
        let rounded = rules("yokoso-settings", true, Some(7.0), None);
        assert!(rounded.contains("match namespace=\"^yokoso-bar$\"\n    geometry-corner-radius 7\n"));
        assert!(rounded.contains("        blur true\n        xray false\n"));
        assert_eq!(rounded.matches("yokoso-bar").count(), 1);
        let wallpaper = rules("yokoso-settings", false, Some(7.5), None);
        assert!(wallpaper.contains("geometry-corner-radius 7.5\n"));
        assert!(wallpaper.contains("blur true\n"));
        assert!(!wallpaper.contains("xray false"));
        let colored = rules(
            "yokoso-settings",
            false,
            None,
            Some(&BorderColors {
                active: "#f3a17a".into(),
                inactive: "#45475a".into(),
                urgent: "#f38ba8".into(),
            }),
        );
        assert!(colored.contains("layout {\n"));
        assert!(colored.contains("        active-color \"#f3a17a\"\n"));
        assert!(colored.contains("        inactive-color \"#45475a\"\n"));
        assert!(colored.contains("        urgent-color \"#f38ba8\"\n"));
    }

    fn fed(lines: &[&str]) -> State {
        let mut state = State::default();
        for line in lines {
            if let Some(event) = parse(line) {
                state.apply(event);
            }
        }
        state
    }

    const WORKSPACES: &str = r#"{"WorkspacesChanged":{"workspaces":[
        {"id":8,"idx":2,"name":null,"output":"eDP-1","is_urgent":false,"is_active":false,"is_focused":false,"active_window_id":31},
        {"id":2,"idx":1,"name":null,"output":"eDP-1","is_urgent":false,"is_active":true,"is_focused":true,"active_window_id":4},
        {"id":5,"idx":1,"name":null,"output":"HDMI-A-1","is_urgent":false,"is_active":true,"is_focused":false,"active_window_id":null}]}}"#;

    fn window(id: u64, workspace: u64, column: u32, tile: u32, focused: bool) -> String {
        format!(
            r#"{{"id":{id},"title":"w{id}","app_id":"kitty","pid":1,"workspace_id":{workspace},"is_focused":{focused},"is_floating":false,"is_urgent":false,"layout":{{"pos_in_scrolling_layout":[{column},{tile}],"tile_size":[800.0,600.0],"window_size":[800,600],"tile_pos_in_workspace_view":null,"window_offset_in_tile":[0.0,0.0]}},"focus_timestamp":null}}"#
        )
    }

    #[test]
    fn workspaces_come_in_order_per_screen_and_one_is_active_on_each() {
        let mut state = fed(&[WORKSPACES]);
        let ids = |state: &State, output| state.workspaces_on(output).iter().map(|ws| ws.id).collect::<Vec<_>>();
        assert_eq!(ids(&state, "eDP-1"), [2, 8]);
        assert_eq!(ids(&state, "HDMI-A-1"), [5]);
        // Another becomes active on its screen: the one before isn't, and
        // the other screen's stays.
        state.apply(parse(r#"{"WorkspaceActivated":{"id":8,"focused":true}}"#).unwrap());
        assert!(state.workspaces[&8].is_active && state.workspaces[&8].is_focused);
        assert!(!state.workspaces[&2].is_active && !state.workspaces[&2].is_focused);
        assert!(state.workspaces[&5].is_active);
    }

    #[test]
    fn windows_make_columns_and_follow_focus_moves_and_closing() {
        let windows = format!(
            r#"{{"WindowsChanged":{{"windows":[{},{},{},{}]}}}}"#,
            window(1, 2, 1, 1, true),
            window(2, 2, 2, 1, false),
            window(3, 2, 2, 2, false),
            window(4, 8, 1, 1, false)
        );
        let mut state = fed(&[WORKSPACES, &windows]);
        let columns = |state: &State| {
            state
                .columns(2)
                .iter()
                .map(|column| column.iter().map(|w| w.id).collect::<Vec<_>>())
                .collect::<Vec<_>>()
        };
        assert_eq!(columns(&state), [vec![1], vec![2, 3]]);
        // Focus moves; a window opens focused; one closes; one moves over.
        state.apply(parse(r#"{"WindowFocusChanged":{"id":3}}"#).unwrap());
        assert!(state.windows[&3].is_focused && !state.windows[&1].is_focused);
        let opened = format!(
            r#"{{"WindowOpenedOrChanged":{{"window":{}}}}}"#,
            window(5, 2, 3, 1, true)
        );
        state.apply(parse(&opened).unwrap());
        assert!(!state.windows[&3].is_focused);
        state.apply(parse(r#"{"WindowClosed":{"id":1}}"#).unwrap());
        let moved = r#"{"WindowLayoutsChanged":{"changes":[[2,{"pos_in_scrolling_layout":[3,2],"tile_size":[400.0,600.0],"window_size":[400,600],"tile_pos_in_workspace_view":null,"window_offset_in_tile":[0.0,0.0]}]]}}"#;
        state.apply(parse(moved).unwrap());
        assert_eq!(columns(&state), [vec![3], vec![5, 2]]);
        // A new title is a change, but none that shows.
        let before = state.shown();
        let mut retitled = state.windows[&5].clone();
        retitled.title = Some("Something else".into());
        assert!(state.apply(Event::WindowOpenedOrChanged(retitled)));
        assert_eq!(state.shown(), before);
    }

    #[test]
    fn layouts_switch_and_unknown_events_pass_by() {
        let mut state = fed(&[
            r#"{"KeyboardLayoutsChanged":{"keyboard_layouts":{"names":["English (US)","Russian"],"current_idx":0}}}"#,
        ]);
        assert!(state.apply(parse(r#"{"KeyboardLayoutSwitched":{"idx":1}}"#).unwrap()));
        assert_eq!(state.layouts.current_idx, 1);
        assert_eq!(parse(r#"{"OverviewOpenedOrClosed":{"is_open":true}}"#), None);
        assert_eq!(parse(r#"{"SomethingNew":{"x":1}}"#), None);
        assert!(state.apply(parse(r#"{"CastsChanged":{"casts":[{"stream_id":3,"session_id":7,"kind":"PipeWire","target":{"Output":{"name":"eDP-1"}},"is_active":true}]}}"#).unwrap()));
        assert_eq!(state.active_casts().len(), 1);
        assert_eq!(state.pipewire_cast_sessions(), vec![7]);
        assert_eq!(state.cast_descriptions(), vec!["eDP-1"]);
        // Live incremental cast events: start/update and stop.
        assert!(state.apply(parse(r#"{"CastStartedOrChanged":{"cast":{"stream_id":4,"session_id":9,"kind":"WlrScreencopy","target":{"Output":{"name":"DP-1"}},"is_active":false}}}"#).unwrap()));
        assert_eq!(state.active_casts().len(), 1, "paused cast is not active");
        assert!(state.apply(parse(r#"{"CastStartedOrChanged":{"cast":{"stream_id":4,"session_id":9,"kind":"WlrScreencopy","target":{"Output":{"name":"DP-1"}},"is_active":true}}}"#).unwrap()));
        assert_eq!(state.active_casts().len(), 2);
        assert!(state.apply(parse(r#"{"CastStopped":{"stream_id":3}}"#).unwrap()));
        assert_eq!(state.active_casts().len(), 1);
        assert!(state.pipewire_cast_sessions().is_empty());
        assert_eq!(parse("not json"), None);
        // Lost: nothing is known any more.
        state.apply(Event::Lost);
        assert!(state.layouts.names.is_empty() && !state.there);
    }

    #[test]
    fn parses_outputs_and_formats_mode_and_changes() {
        let reply = r#"{"Ok":{"Outputs":{
            "HDMI-A-1":{"name":"HDMI-A-1","make":"Dell Inc.","model":"DELL U2720Q","serial":"123",
                "modes":[{"width":3840,"height":2160,"refresh_rate":60000,"is_preferred":true}],
                "current_mode":0,"vrr_supported":true,"vrr_enabled":false,
                "logical":{"x":2560,"y":0,"width":2560,"height":1440,"scale":1.5,"transform":"_90"}},
            "eDP-1":{"name":"eDP-1","make":"BOE","model":"0x0ABC","serial":null,
                "modes":[
                    {"width":2560,"height":1440,"refresh_rate":240000,"is_preferred":true},
                    {"width":2560,"height":1440,"refresh_rate":59950,"is_preferred":false}
                ],
                "current_mode":0,"vrr_supported":false,"vrr_enabled":false,
                "logical":{"x":0,"y":0,"width":1707,"height":960,"scale":1.5,"transform":"Normal"}}
        }}}"#;
        let list = parse_outputs(reply).expect("valid outputs");
        assert_eq!(list.len(), 2);
        // Built-in panel comes first, then external monitors alphabetically.
        assert_eq!(list[0].name, "eDP-1");
        assert_eq!(list[1].name, "HDMI-A-1");
        assert_eq!(list[0].description(), "BOE 0x0ABC");
        assert_eq!(list[1].description(), "DELL U2720Q");
        assert_eq!(list[0].transform_cli(), "normal");
        assert_eq!(list[1].transform_cli(), "90");
        assert_eq!(list[0].modes[0].cli_arg(), "2560x1440@240.000");
        assert_eq!(list[0].modes[0].hz_label(), "240 Hz");
        assert_eq!(list[0].modes[1].hz_label(), "59.95 Hz");
        assert_eq!(OutputChange::Scale(1.5).args(), vec!["scale", "1.5"]);
        assert_eq!(OutputChange::Scale(2.0).args(), vec!["scale", "2"]);
        assert_eq!(OutputChange::Scale(1.25).args(), vec!["scale", "1.25"]);
        assert_eq!(OutputChange::Vrr(true).args(), vec!["vrr", "on"]);
        assert_eq!(OutputChange::Power(false).args(), vec!["off"]);
        assert_eq!(
            OutputChange::Position(1707, 0).args(),
            vec!["position", "set", "1707", "0"]
        );
        let laptop = list[0].logical.as_ref().unwrap();
        let external = list[1].logical.as_ref().unwrap();
        assert_eq!(external.place_against(laptop, Side::Right), (1707, 0));
        assert_eq!(external.place_against(laptop, Side::Left), (-2560, 0));
        assert_eq!(external.place_against(laptop, Side::Below), (0, 960));
        assert_eq!(laptop.place_against(external, Side::Above), (2560, -960));
    }

    #[test]
    fn detects_per_output_fullscreen_and_workspace_occupancy() {
        let windows = format!(
            r#"{{"WindowsChanged":{{"windows":[{}]}}}}"#,
            r#"{"id":1,"title":"game","app_id":"game","pid":1,"workspace_id":2,"is_focused":false,"is_floating":false,"is_urgent":false,"layout":{"pos_in_scrolling_layout":[1,1],"tile_size":[1920.0,1080.0],"window_size":[1920,1080],"tile_pos_in_workspace_view":null,"window_offset_in_tile":[0.0,0.0]}}"#
        );
        let state = fed(&[WORKSPACES, &windows]);
        // eDP-1 active workspace (id 2) has a 1920x1080 window; HDMI-A-1 active workspace (id 5) is empty.
        assert!(state.output_is_occupied("eDP-1"));
        assert!(!state.output_is_occupied("HDMI-A-1"));
        assert!(state.output_has_fullscreen("eDP-1", (1920.0, 1080.0)));
        assert!(!state.output_has_fullscreen("eDP-1", (2560.0, 1440.0)));
        assert!(!state.output_has_fullscreen("HDMI-A-1", (1920.0, 1080.0)));
    }
}
