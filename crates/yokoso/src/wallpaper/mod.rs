//! The wallpaper: a surface behind everything on every screen, with a
//! picture on it by its fit, or the color alone. A picture is read and made
//! the size it shows on a thread of its own, then kept as an image a
//! screen; the surface draws again only when what shows on it changes.

pub mod fit;

use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, SystemTime},
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use yokoso_ui::{
    Color, Rect,
    app::{Anchor, Frame, KeyboardInteractivity, Layer, LayerSpec, Output, OutputId, View},
    image::Image,
    picture::Picture,
};

pub use fit::Fit;

/// `[wallpaper]`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// The picture: a PNG, JPEG, WebP or SVG file; empty for none, the
    /// color alone.
    pub path: String,
    pub fit: Fit,
    /// What shows around the picture, or instead of it: "#rrggbb"; empty
    /// for the theme's background.
    #[serde(deserialize_with = "maybe_color")]
    pub color: String,
    /// Another picture or fit on a screen, by its connector or description.
    pub outputs: BTreeMap<String, Screen>,
    /// A blurred copy of the picture beneath it, for niri to show behind its
    /// overview: it takes the rule yokoso writes for niri's config to include.
    pub backdrop: bool,
    /// Cross-fade duration in seconds when changing wallpapers (`0` for instant).
    #[serde(deserialize_with = "non_negative")]
    pub fade: f32,
    /// Directory of wallpapers for slideshow and `/wall` launcher mode.
    pub folder: String,
    /// Slideshow interval in seconds (`0` disables slideshow).
    pub every: u32,
    /// Pick a random wallpaper on slideshow advance instead of alphabetical order.
    pub random: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            path: String::new(),
            fit: Fit::default(),
            color: String::new(),
            outputs: BTreeMap::new(),
            backdrop: false,
            fade: 0.4,
            folder: String::new(),
            every: 0,
            random: false,
        }
    }
}

fn non_negative<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<f32, D::Error> {
    let seconds = f32::deserialize(deserializer)?;
    if !(seconds >= 0.0 && seconds.is_finite()) {
        return Err(serde::de::Error::custom(format!(
            "{seconds} is not a duration: 0 or more"
        )));
    }
    Ok(seconds)
}

/// `[wallpaper.outputs."<connector or description>"]`: what is not set
/// here is the section's own.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Screen {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fit: Option<Fit>,
}

fn maybe_color<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let text = String::deserialize(deserializer)?;
    if text.is_empty() || Color::hex(&text).is_some() {
        Ok(text)
    } else {
        Err(serde::de::Error::custom(format!(
            "not a color: {text:?}, want \"#rrggbb\" or none"
        )))
    }
}

impl Config {
    /// The picture and fit on the screen `name`d by its connector, or
    /// `described`: the path absolute, "~/" taken as home.
    pub fn on(&self, name: &str, described: &str) -> (Option<PathBuf>, Fit) {
        let own = self.outputs.get(name).or_else(|| self.outputs.get(described));
        let path = own.and_then(|own| own.path.as_deref()).unwrap_or(&self.path);
        let fit = own.and_then(|own| own.fit).unwrap_or(self.fit);
        (expand(path), fit)
    }

    /// The color, `background` for none.
    pub fn color(&self, background: Color) -> Color {
        Color::hex(&self.color).unwrap_or(background)
    }
}

/// Writes `path` as the wallpaper into the overrides in `dir`, as the
/// settings window does; empty for none. A relative one would be taken from
/// wherever the shell runs: it is refused.
pub fn set_path(dir: &Path, path: &str) -> Result<(), String> {
    if !path.is_empty() && !path.starts_with('/') && !path.starts_with("~/") {
        return Err(format!("{path}: not an absolute path"));
    }
    let mut store = crate::settings::store::Store::open(dir.to_owned());
    store.set(&["wallpaper", "path"], toml::Value::String(path.into()))
}

pub(crate) fn expand(path: &str) -> Option<PathBuf> {
    let path = path.trim();
    if path.is_empty() {
        return None;
    }
    match (path.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => Some(PathBuf::from(home).join(rest)),
        _ => Some(PathBuf::from(path)),
    }
}

/// All that makes what shows on a screen: asked of the loader again when
/// any of it changes.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    pub path: PathBuf,
    pub fit: Fit,
    /// Buffer pixels.
    pub size: (u32, u32),
    pub color: Color,
    /// Made blurred, for the backdrop.
    pub blur: bool,
}

/// What the loader made of what a screen asked.
pub struct Loaded {
    output: OutputId,
    asked: Asked,
    made: Result<fit::Made, String>,
}

impl Loaded {
    /// For the backdrop.
    pub fn blurred(&self) -> bool {
        self.asked.blur
    }
}

/// A picture as it shows on a screen.
struct Painted {
    image: Image,
    /// Where its top left corner goes, buffer pixels.
    at: (u32, u32),
    /// The picture's own size, and whether it had see-through parts.
    own: (u32, u32),
    flattened: bool,
    /// What it was made of.
    asked: Asked,
}

/// Cross-fade animation between the previous and newly loaded wallpaper.
struct Fade {
    start: Option<f64>,
    duration: f32,
    alpha: f32,
}

/// What shows on one screen.
#[derive(Default)]
struct Shows {
    /// Its connector and description.
    name: String,
    described: String,
    /// What was asked of the loader last: what it shows, or soon will.
    asked: Option<Asked>,
    /// The picture as it shows.
    image: Option<Painted>,
    /// The outgoing picture while cross-fading to `image`.
    previous: Option<Painted>,
    fade: Option<Fade>,
    /// None before its first layout.
    color: Option<Color>,
    /// Why the picture asked does not show.
    error: Option<String>,
    /// Something of it changed since its last frame.
    dirty: bool,
}

#[derive(Default)]
pub struct Wallpaper {
    /// The backdrop's: the picture small and blurred, stretched over the
    /// screen, and only while `backdrop` is set.
    blurred: bool,
    jobs: Option<mpsc::Sender<(OutputId, Asked)>>,
    /// Each screen's connector and description, as the surfaces were last
    /// asked for.
    screens: RefCell<HashMap<OutputId, (String, String)>>,
    shows: HashMap<OutputId, Shows>,
    /// What was logged already: a broken file is told of once.
    logged: HashSet<String>,
}

/// How long the loader keeps the last decoded source file in memory while
/// waiting for follow-up jobs (e.g. another monitor or the blurred backdrop)
/// before releasing the uncompressed pixels back to the OS.
const IDLE_DROP: Duration = Duration::from_secs(10);

/// Handle to a background wallpaper loader thread, cloneable so wallpaper and
/// backdrop surfaces share one thread and decoded source cache.
#[derive(Clone)]
pub struct Loader {
    jobs: mpsc::Sender<(OutputId, Asked)>,
}

/// Starts a shared background loader thread: finished pictures go to `send`
/// until it returns false.
pub fn start_loader(send: impl Fn(Loaded) -> bool + Send + 'static) -> Option<Loader> {
    let (jobs, asked) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("wallpaper".into())
        .spawn(move || load(&asked, IDLE_DROP, send, || {}));
    match spawned {
        Ok(_) => Some(Loader { jobs }),
        Err(error) => {
            tracing::warn!(%error, "no wallpaper loader");
            None
        }
    }
}

impl Wallpaper {
    /// The backdrop: a wallpaper blurred.
    pub fn blurred() -> Self {
        Self {
            blurred: true,
            ..Self::default()
        }
    }

    /// Attaches a shared background loader thread.
    pub fn attach(&mut self, loader: Option<Loader>) {
        self.jobs = loader.map(|loader| loader.jobs);
    }

    /// Drops state and GPU textures for outputs that are no longer connected.
    pub fn retain(&mut self, live: impl Fn(OutputId) -> bool) {
        self.shows.retain(|id, _| live(*id));
        self.screens.borrow_mut().retain(|id, _| live(*id));
    }

    /// Drops all cached output state and GPU textures.
    pub fn clear(&mut self) {
        self.shows.clear();
        self.screens.borrow_mut().clear();
    }

    /// A background surface on each of `outputs`, the pointer going through.
    pub fn surfaces(&self, outputs: &[Output]) -> Vec<(OutputId, LayerSpec)> {
        *self.screens.borrow_mut() = outputs
            .iter()
            .map(|output| (output.id, (output.name.clone(), output.description.clone())))
            .collect();
        outputs
            .iter()
            .map(|output| {
                let spec = LayerSpec {
                    output: output.id,
                    layer: Layer::Background,
                    anchor: Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
                    size: (0, 0),
                    margin: (0, 0, 0, 0),
                    exclusive_zone: -1,
                    keyboard: KeyboardInteractivity::None,
                    namespace: if self.blurred {
                        "yokoso-backdrop"
                    } else {
                        "yokoso-wallpaper"
                    }
                    .into(),
                    through: true,
                };
                (output.id, spec)
            })
            .collect()
    }

    /// Layout of `output`'s surface: what it should show now, by `config`,
    /// `background` the theme's. Asks the loader for a picture that is
    /// not made yet.
    pub fn layout(&mut self, output: OutputId, view: &View, config: &Config, background: Color) {
        let (name, described) = self.screens.borrow().get(&output).cloned().unwrap_or_default();
        let shows = self.shows.entry(output).or_default();
        (shows.name, shows.described) = (name, described);
        let color = config.color(background);
        if Some(color) != shows.color {
            shows.color = Some(color);
            shows.dirty = true;
        }
        let size = (
            (view.width * view.scale).round() as u32,
            (view.height * view.scale).round() as u32,
        );
        let (path, fit) = config.on(&shows.name, &shows.described);
        let asked = match self.blurred {
            // A quarter the size: blurred, it shows no less, at a sixteenth
            // of the cost.
            true => path.filter(|_| config.backdrop).map(|path| Asked {
                path,
                fit: Fit::Cover,
                size: (size.0.div_ceil(4), size.1.div_ceil(4)),
                color,
                blur: true,
            }),
            false => path.map(|path| Asked {
                path,
                fit,
                size,
                color,
                blur: false,
            }),
        };
        if asked == shows.asked {
            return;
        }
        shows.asked = asked.clone();
        shows.error = None;
        match (asked, &self.jobs) {
            // The picture shown now stays until the next one is made.
            (Some(asked), Some(jobs)) => {
                let _ = jobs.send((output, asked));
            }
            (Some(_), None) => shows.error = Some("no loader".into()),
            (None, _) => {
                shows.image = None;
                shows.previous = None;
                shows.fade = None;
                shows.dirty = true;
            }
        }
    }

    /// The loader made `loaded`: `image` turns it into a texture. The
    /// screen it is for, if it still shows there.
    pub fn loaded(
        &mut self,
        loaded: Loaded,
        fade_secs: f32,
        image: impl FnOnce(&yokoso_ui::picture::Picture) -> Result<Image, String>,
    ) -> Option<OutputId> {
        let shows = self.shows.get_mut(&loaded.output)?;
        if shows.asked.as_ref() != Some(&loaded.asked) {
            return None;
        }
        let asked = loaded.asked.clone();
        let painted = loaded.made.and_then(|made| {
            Ok(Painted {
                image: image(&made.picture)?,
                at: made.at,
                own: made.own,
                flattened: made.flattened,
                asked,
            })
        });
        match painted {
            Ok(painted) => {
                if fade_secs > 0.0
                    && let Some(old) = shows.image.take()
                    && old.asked.path != painted.asked.path
                {
                    shows.previous = Some(old);
                    shows.fade = Some(Fade {
                        start: None,
                        duration: fade_secs,
                        alpha: 0.0,
                    });
                } else {
                    shows.previous = None;
                    shows.fade = None;
                }
                shows.image = Some(painted);
                shows.error = None;
            }
            Err(error) => {
                let told = format!("{}: {error}", loaded.asked.path.display());
                if self.logged.insert(told.clone()) {
                    tracing::warn!(error = %told, "wallpaper not shown");
                }
                shows.image = None;
                shows.previous = None;
                shows.fade = None;
                shows.error = Some(error);
            }
        }
        shows.dirty = true;
        Some(loaded.output)
    }

    /// Advances an active cross-fade on `output`; returns true while still
    /// animating so frames continue until settled.
    pub fn update(&mut self, output: OutputId, now: f64) -> bool {
        let Some(shows) = self.shows.get_mut(&output) else {
            return false;
        };
        let Some(fade) = &mut shows.fade else {
            return false;
        };
        let start = *fade.start.get_or_insert(now);
        let t = (((now - start) as f32) / fade.duration.max(1e-3)).clamp(0.0, 1.0);
        // Ease-out cubic for a gentle settle.
        fade.alpha = 1.0 - (1.0 - t).powi(3);
        shows.dirty = true;
        if t >= 1.0 {
            shows.previous = None;
            shows.fade = None;
            return false;
        }
        true
    }

    /// Where `output` changed since its last frame: all of it, or nothing.
    pub fn damage(&mut self, output: OutputId) -> Option<Vec<Rect>> {
        match self.shows.get_mut(&output) {
            Some(shows) if !shows.dirty && shows.fade.is_none() => Some(Vec::new()),
            Some(shows) => {
                shows.dirty = false;
                None
            }
            None => None,
        }
    }

    fn paint_one(&self, painted: &Painted, frame: &mut Frame) {
        let view = frame.view();
        if self.blurred {
            frame.image(&painted.image, Rect::new(0.0, 0.0, view.width, view.height), 0.0);
            return;
        }
        let scale = view.scale.max(1e-3);
        let rect = Rect::new(
            painted.at.0 as f32 / scale,
            painted.at.1 as f32 / scale,
            painted.image.width as f32 / scale,
            painted.image.height as f32 / scale,
        );
        frame.image(&painted.image, rect, 0.0);
    }

    pub fn render(&self, output: OutputId, frame: &mut Frame) {
        let view = frame.view();
        let Some(shows) = self.shows.get(&output) else {
            return;
        };
        let Some(color) = shows.color else {
            return;
        };
        frame.fill(Rect::new(0.0, 0.0, view.width, view.height), 0.0, color);
        if let (Some(prev), Some(fade)) = (&shows.previous, &shows.fade) {
            frame.alpha(1.0 - fade.alpha);
            self.paint_one(prev, frame);
            if let Some(next) = &shows.image {
                frame.alpha(fade.alpha);
                self.paint_one(next, frame);
            }
            frame.alpha(1.0);
            return;
        }
        if let Some(painted) = &shows.image {
            self.paint_one(painted, frame);
        }
    }

    /// What shows where, for `yokoso msg wallpaper`.
    pub fn said(&self) -> Value {
        let mut all: Vec<&Shows> = self.shows.values().collect();
        all.sort_by(|a, b| a.name.cmp(&b.name));
        let screens: Vec<Value> = all
            .into_iter()
            .map(|shows| {
                let picture = shows.image.as_ref().map(|painted| {
                    json!({
                        "path": painted.asked.path,
                        "fit": painted.asked.fit.word(),
                        "size": [painted.image.width, painted.image.height],
                        "at": [painted.at.0, painted.at.1],
                        "own": [painted.own.0, painted.own.1],
                        "flattened": painted.flattened,
                    })
                });
                let [r, g, b, _] = shows
                    .color
                    .unwrap_or(Color::WHITE)
                    .0
                    .map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
                json!({
                    "output": shows.name,
                    "description": shows.described,
                    "asked": shows.asked.as_ref().map(|asked| &asked.path),
                    "shows": if picture.is_some() { "picture" } else { "color" },
                    "picture": picture,
                    "color": format!("#{r:02x}{g:02x}{b:02x}"),
                    "error": shows.error,
                })
            })
            .collect();
        json!(screens)
    }
}

/// The loader's loop: each screen's latest sharp and blurred asks are made,
/// older ones for the same `(output, blur)` skipped, and the last file read is
/// cached briefly for follow-up jobs before being dropped after `idle`.
fn load(
    asked: &mpsc::Receiver<(OutputId, Asked)>,
    idle: Duration,
    send: impl Fn(Loaded) -> bool,
    mut on_idle: impl FnMut(),
) {
    let mut read: Option<(PathBuf, Option<SystemTime>, fit::Source)> = None;
    loop {
        let first = if read.is_some() {
            match asked.recv_timeout(idle) {
                Ok(first) => first,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    read = None;
                    on_idle();
                    continue;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match asked.recv() {
                Ok(first) => first,
                Err(_) => break,
            }
        };
        let mut latest = vec![first];
        while let Ok(next) = asked.try_recv() {
            latest.retain(|(output, req)| (*output, req.blur) != (next.0, next.1.blur));
            latest.push(next);
        }
        for (output, asked) in latest {
            let made = source(&mut read, &asked.path)
                .and_then(|source| fit::make(source, asked.size, asked.fit, asked.color))
                .and_then(|made| match asked.blur {
                    true => Ok(fit::Made {
                        picture: blur(&made.picture).ok_or("a picture of no size")?,
                        ..made
                    }),
                    false => Ok(made),
                });
            if !send(Loaded { output, asked, made }) {
                return;
            }
        }
    }
}

/// `picture` blurred: three box blurs each way, near enough a gaussian, of a
/// radius a twelfth of its shorter side.
pub fn blur(picture: &Picture) -> Option<Picture> {
    let (width, height) = (picture.width as usize, picture.height as usize);
    let radius = (width.min(height) / 12).max(1);
    let mut pixels = picture.pixels.to_vec();
    let mut line = Vec::new();
    for _ in 0..3 {
        for y in 0..height {
            box_blur(&mut pixels, (y * width * 4, 4), width, radius, &mut line);
        }
        for x in 0..width {
            box_blur(&mut pixels, (x * 4, width * 4), height, radius, &mut line);
        }
    }
    Picture::from_rgba(picture.width, picture.height, pixels)
}

/// The `count` pixels from `start`, `step` bytes apart, each made the mean
/// of those within `radius` of it, the edge one standing for those past it.
fn box_blur(pixels: &mut [u8], (start, step): (usize, usize), count: usize, radius: usize, line: &mut Vec<[u32; 4]>) {
    line.clear();
    line.extend((0..count).map(|i| {
        let at = start + i * step;
        [0, 1, 2, 3].map(|c| u32::from(pixels[at + c]))
    }));
    let size = (2 * radius + 1) as u32;
    let get = |i: isize| line[i.clamp(0, count as isize - 1) as usize];
    let mut sum = [0u32; 4];
    for i in -(radius as isize)..=radius as isize {
        let px = get(i);
        (0..4).for_each(|c| sum[c] += px[c]);
    }
    for i in 0..count {
        let at = start + i * step;
        (0..4).for_each(|c| pixels[at + c] = ((sum[c] + size / 2) / size) as u8);
        let (gone, come) = (get(i as isize - radius as isize), get(i as isize + radius as isize + 1));
        (0..4).for_each(|c| sum[c] = sum[c] + come[c] - gone[c]);
    }
}

/// The picture at `path`: the one read last if the file did not change.
fn source<'a>(
    read: &'a mut Option<(PathBuf, Option<SystemTime>, fit::Source)>,
    path: &Path,
) -> Result<&'a fit::Source, String> {
    let modified = std::fs::metadata(path).and_then(|meta| meta.modified()).ok();
    let fresh = read
        .as_ref()
        .is_some_and(|(was, when, _)| was == path && *when == modified && modified.is_some());
    if !fresh {
        *read = None;
        let source = fit::Source::read(path)?;
        *read = Some((path.to_owned(), modified, source));
    }
    Ok(&read.as_ref().expect("just read").2)
}

/// Supported wallpaper image file extensions.
fn is_image_file(path: &Path) -> bool {
    path.is_file()
        && path.extension().and_then(|e| e.to_str()).is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "webp" | "svg"
            )
        })
}

/// Lists supported image files in `folder`, sorted by filename.
pub fn list(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| is_image_file(p))
        .collect();
    files.sort();
    files
}

/// Resolves the folder to scan for wallpapers: `config.folder` if set, else
/// the parent directory of `config.path`, else `~/Pictures/Wallpapers` if it
/// exists.
pub fn resolve_folder(config: &Config) -> Option<PathBuf> {
    if let Some(dir) = expand(&config.folder)
        && dir.is_dir()
    {
        return Some(dir);
    }
    if let Some(parent) = expand(&config.path).and_then(|p| p.parent().map(Path::to_path_buf))
        && parent.is_dir()
    {
        return Some(parent);
    }
    expand("~/Pictures/Wallpapers").filter(|p| p.is_dir())
}

/// Picks the next wallpaper from `files` after `current` (alphabetical or
/// random without immediately repeating `current`).
pub fn pick_next(files: &[PathBuf], current: Option<&Path>, random: bool) -> Option<PathBuf> {
    if files.is_empty() {
        return None;
    }
    if files.len() == 1 {
        return Some(files[0].clone());
    }
    if random {
        let nanos = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos() as usize);
        let candidates: Vec<&PathBuf> = files.iter().filter(|p| Some(p.as_path()) != current).collect();
        return candidates.get(nanos % candidates.len()).map(|p| (*p).clone());
    }
    let idx = current
        .and_then(|cur| files.iter().position(|p| p.as_path() == cur))
        .map_or(0, |i| (i + 1) % files.len());
    Some(files[idx].clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screen_of_its_own_overrides_the_section_by_connector_or_description() {
        let config: Config = toml::from_str(
            r#"
            path = "/a.png"
            fit = "tile"
            [outputs."HDMI-A-1"]
            path = "/b.jpg"
            [outputs."Some Maker 27"]
            fit = "contain"
            "#,
        )
        .unwrap();
        assert_eq!(config.on("eDP-1", ""), (Some("/a.png".into()), Fit::Tile));
        assert_eq!(config.on("HDMI-A-1", ""), (Some("/b.jpg".into()), Fit::Tile));
        assert_eq!(
            config.on("DP-2", "Some Maker 27"),
            (Some("/a.png".into()), Fit::Contain)
        );
        assert_eq!(Config::default().on("eDP-1", ""), (None, Fit::Cover));
    }

    #[test]
    fn the_color_is_its_own_or_the_themes_and_a_wrong_one_is_refused() {
        let theme = Color::rgb(0.1, 0.2, 0.3);
        assert_eq!(Config::default().color(theme), theme);
        let config: Config = toml::from_str(r##"color = "#ff0000""##).unwrap();
        assert_eq!(config.color(theme), Color::hex("#ff0000").unwrap());
        assert!(toml::from_str::<Config>(r#"color = "red""#).is_err());
        assert!(toml::from_str::<Config>(r#"fit = "zoom""#).is_err());
    }

    #[test]
    fn the_loader_makes_the_latest_ask_and_says_why_a_file_does_not_show() {
        let (jobs, asked) = mpsc::channel();
        let (done, made) = mpsc::channel();
        let output = OutputId::for_tests(1);
        let ask = |path: &str| Asked {
            path: path.into(),
            fit: Fit::Cover,
            size: (4, 4),
            color: Color::WHITE,
            blur: false,
        };
        jobs.send((output, ask("/nonexistent/zyxw.png"))).unwrap();
        drop(jobs);
        load(&asked, IDLE_DROP, move |loaded| done.send(loaded).is_ok(), || {});
        let loaded = made.recv().unwrap();
        assert_eq!(loaded.asked, ask("/nonexistent/zyxw.png"));
        assert!(loaded.made.is_err());
    }

    #[test]
    fn shared_loader_keeps_sharp_and_blurred_asks_separate_and_drops_cache_on_idle() {
        let dir = std::env::temp_dir().join(format!("yokoso-wall-loader-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let svg = dir.join("wall.svg");
        std::fs::write(
            &svg,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8" fill="#446688"/></svg>"##,
        )
        .unwrap();

        let (jobs, asked) = mpsc::channel();
        let (done, made) = mpsc::channel();
        let (idle_tx, idle_rx) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            load(
                &asked,
                Duration::from_millis(20),
                move |loaded| done.send(loaded).is_ok(),
                move || {
                    let _ = idle_tx.send(());
                },
            );
        });

        let output = OutputId::for_tests(1);
        let ask = |size, blur| Asked {
            path: svg.clone(),
            fit: Fit::Cover,
            size,
            color: Color::BLACK,
            blur,
        };
        // Queue an older sharp ask, a newer sharp ask, and a blurred ask for the same output.
        jobs.send((output, ask((4, 4), false))).unwrap();
        jobs.send((output, ask((8, 8), false))).unwrap();
        jobs.send((output, ask((4, 4), true))).unwrap();

        let mut results = Vec::new();
        while results.len() < 2 {
            results.push(made.recv_timeout(Duration::from_secs(2)).unwrap());
        }
        // If the worker read the first sharp ask before the batch arrived, drain until we have both final asks.
        while let Ok(extra) = made.recv_timeout(Duration::from_millis(20)) {
            results.push(extra);
        }
        assert!(
            results
                .iter()
                .any(|l| !l.blurred() && l.asked.size == (8, 8) && l.made.is_ok())
        );
        assert!(
            results
                .iter()
                .any(|l| l.blurred() && l.asked.size == (4, 4) && l.made.is_ok())
        );

        // Wait for the idle cache eviction callback.
        idle_rx.recv_timeout(Duration::from_secs(2)).unwrap();

        // After eviction, subsequent jobs still succeed cleanly.
        jobs.send((output, ask((6, 6), false))).unwrap();
        let after = made.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(after.asked.size, (6, 6));
        assert!(after.made.is_ok());

        drop(jobs);
        worker.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn retain_and_clear_drop_stale_outputs() {
        let mut wall = Wallpaper::default();
        let a = OutputId::for_tests(1);
        let b = OutputId::for_tests(2);
        wall.shows.insert(a, Shows::default());
        wall.shows.insert(b, Shows::default());
        wall.screens.borrow_mut().insert(a, ("eDP-1".into(), String::new()));
        wall.screens.borrow_mut().insert(b, ("HDMI-A-1".into(), String::new()));

        wall.retain(|id| id == a);
        assert!(wall.shows.contains_key(&a) && !wall.shows.contains_key(&b));
        assert!(wall.screens.borrow().contains_key(&a) && !wall.screens.borrow().contains_key(&b));

        wall.clear();
        assert!(wall.shows.is_empty());
        assert!(wall.screens.borrow().is_empty());
    }

    #[test]
    fn the_backdrop_is_the_picture_blurred_its_edges_soft_its_size_the_same() {
        // Black on the left, white on the right.
        let pixels = (0..40 * 30)
            .flat_map(|i| if i % 40 < 20 { [0, 0, 0, 255] } else { [255; 4] })
            .collect();
        let sharp = Picture::from_rgba(40, 30, pixels).unwrap();
        let soft = blur(&sharp).unwrap();
        assert_eq!((soft.width, soft.height), (40, 30));
        let at = |x: usize, y: usize| soft.pixels[(y * 40 + x) * 4];
        // Grey either side of the edge, still dark and light far from it, the
        // same down a column, and opaque all over.
        assert!(
            (60..=195).contains(&at(19, 15)) && (60..=195).contains(&at(20, 15)),
            "{} {}",
            at(19, 15),
            at(20, 15)
        );
        assert!(at(19, 15) < at(20, 15));
        assert!(at(0, 15) < 40 && at(39, 15) > 215, "{} {}", at(0, 15), at(39, 15));
        assert_eq!(at(19, 0), at(19, 29));
        assert!(soft.pixels.chunks(4).all(|p| p[3] == 255));
    }

    #[test]
    fn slideshow_picks_next_in_order_and_never_repeats_when_random() {
        let files: Vec<PathBuf> = ["a.png", "b.jpg", "c.webp"].iter().map(PathBuf::from).collect();
        assert_eq!(pick_next(&files, None, false), Some(PathBuf::from("a.png")));
        assert_eq!(
            pick_next(&files, Some(Path::new("a.png")), false),
            Some(PathBuf::from("b.jpg"))
        );
        assert_eq!(
            pick_next(&files, Some(Path::new("c.webp")), false),
            Some(PathBuf::from("a.png"))
        );
        let picked = pick_next(&files, Some(Path::new("b.jpg")), true).unwrap();
        assert_ne!(picked, PathBuf::from("b.jpg"));
    }
}
