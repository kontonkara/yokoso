//! The bar's page: where it is, what is on it and how its panels open; and
//! the fields typed in that are written only once they are right, on every
//! page.

use yokoso_ui::el::{Align, ButtonStyle, CardStyle, Edges, El, Ink, Size, Type};

use super::{Key, Msg, RULES, Settings, store::Store, time_ok, word};
use crate::config::Module;

pub const POSITION: Key = &["bar", "position"];
pub const LOOK: Key = &["bar", "look"];
pub const HEIGHT: Key = &["bar", "height"];
pub const MARGIN: Key = &["bar", "margin"];
pub const SCREENS: Key = &["bar", "screens"];
pub const AUTO_HIDE: Key = &["bar", "auto_hide"];
pub const AUTO_HIDE_MODE: Key = &["bar", "auto_hide_mode"];
pub const WS_APPS: Key = &["bar", "workspaces", "apps"];
pub const WS_LABELS: Key = &["bar", "workspaces", "labels"];
pub const WS_SHAPE: Key = &["bar", "workspaces", "shape"];
pub const WS_EMPTY: Key = &["bar", "workspaces", "empty"];
pub const HOVER: Key = &["bar", "hover_switch"];
pub const PANELS: Key = &["bar", "panels"];
pub const CLOCK_FORMAT: Key = &["bar", "clock", "format"];
pub const CLOCK_SECONDS: Key = &["bar", "clock", "seconds"];
pub const DATE: Key = &["bar", "clock", "date"];
pub const DATE_FORMAT: Key = &["bar", "clock", "date_format"];
pub const CLOCK_WEEKS: Key = &["bar", "clock", "week_numbers"];
pub const CLOCK_CALENDARS: Key = &["bar", "clock", "calendars"];
pub const WEATHER_UNIT: Key = &["bar", "weather", "unit"];
pub const WEATHER_INTERVAL: Key = &["bar", "weather", "interval"];
pub const WEATHER_LAT: Key = &["bar", "weather", "latitude"];
pub const WEATHER_LON: Key = &["bar", "weather", "longitude"];
pub const BATTERY_LABEL: Key = &["bar", "battery", "label"];
pub const SOUND_LABEL: Key = &["bar", "sound", "label"];
pub const SOUND_STEP: Key = &["bar", "sound", "step"];
pub const SOUND_MAX: Key = &["bar", "sound", "max"];
pub const NETWORK_LABEL: Key = &["bar", "network", "label"];
pub const NETWORK_TAILSCALE: Key = &["bar", "network", "tailscale"];
pub const VPN: Key = &["bar", "network", "vpn"];
pub const MEDIA_MAX_CHARS: Key = &["bar", "media", "max_chars"];
pub const TRAY_DRAWER: Key = &["bar", "tray", "drawer"];
pub const TRAY_PASSIVE: Key = &["bar", "tray", "passive"];
pub const TRAY_PINNED: Key = &["bar", "tray", "pinned"];
pub const TRAY_HIDDEN: Key = &["bar", "tray", "hidden"];
pub const SCRIPTS: Key = &["bar", "scripts"];
pub const WHEEL_LEFT: Key = &["bar", "wheel", "left"];
pub const WHEEL_CENTER: Key = &["bar", "wheel", "center"];
pub const WHEEL_RIGHT: Key = &["bar", "wheel", "right"];
pub const WHEEL_BRIGHTNESS_STEP: Key = &["bar", "wheel", "brightness_step"];
/// What a click on a part runs, until it has a panel of its own.
pub const ON_CLICK: [(Key, &str); 4] = [
    (&["bar", "battery", "on_click"], "Battery"),
    (&["bar", "network", "on_click"], "Network"),
    (&["bar", "sound", "on_click"], "Sound"),
    (&["bar", "privacy", "on_click"], "Privacy, middle button"),
];
/// The three places on the bar, by key and name.
pub const SECTIONS: [(Key, &str); 3] = [
    (&["bar", "left"], "Start"),
    (&["bar", "center"], "Middle"),
    (&["bar", "right"], "End"),
];
/// Every part there is, in the order they are offered.
const MODULES: [(Module, &str); 20] = [
    (Module::Launcher, "Launcher"),
    (Module::Workspaces, "Workspaces"),
    (Module::Media, "Media"),
    (Module::Clock, "Clock"),
    (Module::Privacy, "Privacy"),
    (Module::Tray, "Tray"),
    (Module::Layout, "Keyboard layout"),
    (Module::Network, "Network"),
    (Module::Sound, "Sound"),
    (Module::Battery, "Battery"),
    (Module::Power, "Power profile"),
    (Module::Control, "Control center"),
    (Module::Notifications, "Notifications"),
    (Module::Clipboard, "Clipboard"),
    (Module::Units, "Failed units"),
    (Module::Session, "Session"),
    (Module::System, "System monitor"),
    (Module::Title, "Window title"),
    (Module::Locks, "Caps / Num lock"),
    (Module::Weather, "Weather"),
];

/// `module` taken from wherever it is in `places` and put in place `to`,
/// at `place` among the others there.
pub fn over(places: &mut [Vec<Module>; 3], module: Module, to: usize, place: usize) {
    for parts in places.iter_mut() {
        parts.retain(|part| *part != module);
    }
    let parts = &mut places[to.min(2)];
    parts.insert(place.min(parts.len()), module);
}

fn module_name(module: Module) -> &'static str {
    MODULES
        .iter()
        .find(|(m, _)| *m == module)
        .map_or("?", |(_, name)| *name)
}

/// A path from where the shell runs, "~/" the home's.
fn absolute(path: &str) -> bool {
    path.starts_with('/') || path.starts_with("~/")
}

/// What a field typed in can be written as, if it is right yet.
pub fn typed_value(store: &Store, key: Key, place: Option<usize>, text: &str) -> Option<toml::Value> {
    let words = || -> Vec<toml::Value> {
        text.split_whitespace()
            .map(|word| toml::Value::String(word.into()))
            .collect()
    };
    let config = &store.config;
    match place {
        Some(at) if key == RULES => {
            let words: Vec<String> = text.split_whitespace().map(str::to_owned).collect();
            let mut rules = config.notifications.rules.clone();
            let rule = rules.get_mut(at)?;
            (!words.is_empty()).then_some(())?;
            rule.run = words;
            toml::Value::try_from(&rules).ok()
        }
        Some(at) if key == VPN => {
            let name = text.trim();
            let mut names = config.bar.network.vpn.clone();
            (!name.is_empty() && at < names.len()).then_some(())?;
            names[at] = name.to_owned();
            Some(toml::Value::Array(names.into_iter().map(toml::Value::String).collect()))
        }
        Some(_) => None,
        None if key == CLOCK_FORMAT || key == DATE_FORMAT => {
            (!text.is_empty() && crate::bar::clock::check(text).is_ok()).then(|| toml::Value::String(text.into()))
        }
        None if key == super::lock_page::CLOCK || key == super::lock_page::DATE => {
            (text.is_empty() || crate::bar::clock::check(text).is_ok()).then(|| toml::Value::String(text.into()))
        }
        None if key == super::wallpaper_page::PATH => {
            let path = text.trim();
            (path.is_empty() || (absolute(path) && super::wallpaper_page::reads(path)))
                .then(|| toml::Value::String(path.into()))
        }
        None if key == super::wallpaper_page::COLOR => {
            let color = text.trim();
            (color.is_empty() || yokoso_ui::Color::hex(color).is_some()).then(|| toml::Value::String(color.into()))
        }
        None if key == super::wallpaper_page::FOLDER => {
            let folder = text.trim();
            (folder.is_empty() || absolute(folder)).then(|| toml::Value::String(folder.into()))
        }
        None if key == super::shot_page::FOLDER || key == super::shot_page::VIDEOS => {
            let folder = text.trim();
            (folder.is_empty() || absolute(folder)).then(|| toml::Value::String(folder.into()))
        }
        None if key == super::shot_page::RECORDER => Some(toml::Value::String(text.trim().into())),
        None if key == super::shot_page::RECORD_DEVICE => {
            let dev = text.trim();
            (dev.is_empty() || dev.starts_with("/dev/")).then(|| toml::Value::String(dev.into()))
        }
        None if key == super::lock_page::PAM => {
            (!text.trim().is_empty()).then(|| toml::Value::String(text.trim().into()))
        }
        None if ON_CLICK.iter().any(|(click, _)| *click == key) => Some(toml::Value::Array(words())),
        None if key == super::launcher_page::CURRENCY => {
            let code = text.trim();
            (code.is_empty() || crate::currency::resolve_code(code, None).is_some())
                .then(|| toml::Value::String(code.to_ascii_uppercase()))
        }
        None if key == super::launcher_page::PINNED
            || key == super::launcher_page::HIDDEN
            || key == TRAY_PINNED
            || key == TRAY_HIDDEN
            || key == CLOCK_CALENDARS
            || key == super::greeter_page::SESSION_DIRS =>
        {
            let list: Vec<toml::Value> = text
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| toml::Value::String(s.to_owned()))
                .collect();
            Some(toml::Value::Array(list))
        }
        None if key == super::launcher_page::WEB => {
            let url = text.trim();
            (url.contains("%s") && (url.starts_with("http://") || url.starts_with("https://")))
                .then(|| toml::Value::String(url.into()))
        }
        None if key == super::session_page::HELPER
            || key == super::LOOK_FONT
            || key == super::LOOK_PALETTE_HOOK
            || key == super::launcher_page::TERMINAL
            || key == super::greeter_page::USER
            || key == super::greeter_page::SESSION
            || key == super::greeter_page::OUTPUT =>
        {
            Some(toml::Value::String(text.trim().into()))
        }
        None if key == super::control_page::LATITUDE || key == WEATHER_LAT => text
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && (-90.0..=90.0).contains(v))
            .map(toml::Value::Float),
        None if key == super::control_page::LONGITUDE || key == WEATHER_LON => text
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && (-180.0..=180.0).contains(v))
            .map(toml::Value::Float),
        None => time_ok(text).then(|| toml::Value::String(text.into())),
    }
}

/// What a field typed in shows when nothing is typed: what is in force.
pub fn typed_now(store: &Store, key: Key, place: Option<usize>) -> String {
    let config = &store.config;
    let n = &config.notifications;
    let bar = &config.bar;
    match place {
        Some(at) if key == RULES => n.rules.get(at).map(|rule| rule.run.join(" ")).unwrap_or_default(),
        Some(at) => bar.network.vpn.get(at).cloned().unwrap_or_default(),
        None if key == CLOCK_FORMAT => bar.clock.format.clone(),
        None if key == DATE_FORMAT => bar.clock.date_format.clone(),
        None if key == CLOCK_CALENDARS => bar.clock.calendars.join(", "),
        None if key == ON_CLICK[0].0 => bar.battery.on_click.join(" "),
        None if key == ON_CLICK[1].0 => bar.network.on_click.join(" "),
        None if key == ON_CLICK[2].0 => bar.sound.on_click.join(" "),
        None if key == ON_CLICK[3].0 => bar.privacy.on_click.join(" "),
        None if key == super::launcher_page::TERMINAL => config.launcher.terminal.clone(),
        None if key == super::launcher_page::WEB => config.launcher.web.clone(),
        None if key == super::launcher_page::CURRENCY => config.launcher.currency.clone(),
        None if key == super::launcher_page::PINNED => config.launcher.pinned.join(", "),
        None if key == super::launcher_page::HIDDEN => config.launcher.hidden.join(", "),
        None if key == TRAY_PINNED => bar.tray.pinned.join(", "),
        None if key == TRAY_HIDDEN => bar.tray.hidden.join(", "),
        None if key == super::greeter_page::USER => config.greeter.user.clone(),
        None if key == super::greeter_page::SESSION => config.greeter.session.clone(),
        None if key == super::greeter_page::OUTPUT => config.greeter.output.clone(),
        None if key == super::greeter_page::SESSION_DIRS => config.greeter.session_dirs.join(", "),
        None if key == super::session_page::HELPER => config.polkit.helper.clone(),
        None if key == super::LOOK_FONT => config.look.font.clone(),
        None if key == super::LOOK_PALETTE_HOOK => config.look.on_palette_change.clone(),
        None if key == super::wallpaper_page::PATH => config.wallpaper.path.clone(),
        None if key == super::wallpaper_page::COLOR => config.wallpaper.color.clone(),
        None if key == super::wallpaper_page::FOLDER => config.wallpaper.folder.clone(),
        None if key == super::shot_page::FOLDER => config.shot.folder.clone(),
        None if key == super::shot_page::VIDEOS => config.shot.videos.clone(),
        None if key == super::shot_page::RECORDER => config.shot.recorder.clone(),
        None if key == super::shot_page::RECORD_DEVICE => config.shot.record.device.clone(),
        None if key == super::lock_page::CLOCK => config.lock.clock_format.clone(),
        None if key == super::lock_page::DATE => config.lock.date_format.clone(),
        None if key == super::lock_page::PAM => config.lock.pam_service.clone(),
        None if key == super::control_page::LATITUDE => config.night.latitude.to_string(),
        None if key == super::control_page::LONGITUDE => config.night.longitude.to_string(),
        None if key == WEATHER_LAT => bar.weather.latitude.map(|v| v.to_string()).unwrap_or_default(),
        None if key == WEATHER_LON => bar.weather.longitude.map(|v| v.to_string()).unwrap_or_default(),
        None if key == super::QUIET_FROM => n.quiet_from.clone(),
        None => n.quiet_until.clone(),
    }
}

impl Settings {
    /// A field typed in: written if it is right, kept as typed either way.
    pub(super) fn take_typed(&mut self, key: Key, place: Option<usize>, text: String) {
        if (key == WEATHER_LAT || key == WEATHER_LON) && text.trim().is_empty() {
            self.problem = self.store.reset(key).err();
        } else if let Some(value) = typed_value(&self.store, key, place, &text) {
            self.problem = self.store.set(key, value).err();
        }
        self.typed.insert((key, place), text);
    }

    /// Whether a field typed in still says what is in force, or says what
    /// can't be written yet: then it stays as typed.
    pub(super) fn still_typed(&self, key: Key, place: Option<usize>, text: &str) -> bool {
        let now = typed_now(&self.store, key, place);
        // Words are alike however they are spaced: a space typed at the end
        // stays while the next word comes.
        let words = place.is_some() || ON_CLICK.iter().any(|(click, _)| *click == key);
        let same = if words {
            text.split_whitespace().eq(now.split_whitespace())
        } else {
            text == now
        };
        let empty_opt = (key == WEATHER_LAT || key == WEATHER_LON) && text.trim().is_empty();
        (!empty_opt && typed_value(&self.store, key, place, text).is_none()) || same
    }

    /// A field written once it is right: what it shows, and whether that is.
    pub(super) fn typed_field(&self, key: Key, place: Option<usize>, placeholder: &str, width: Size) -> El<Msg> {
        let typed = self
            .typed
            .get(&(key, place))
            .cloned()
            .unwrap_or_else(|| typed_now(&self.store, key, place));
        let empty_opt = (key == WEATHER_LAT || key == WEATHER_LON) && typed.trim().is_empty();
        let ok = empty_opt || typed_value(&self.store, key, place, &typed).is_some();
        El::field(typed, placeholder, Some(move |text| Msg::Typed(key, place, text)))
            .invalid(!ok)
            .on_leave(Msg::TypedLeft(key, place))
            .width(width)
    }

    /// The bar's parts, changed: `change` gets the three places.
    pub(super) fn change_modules(&mut self, change: impl FnOnce(&mut [Vec<Module>; 3])) {
        let bar = &self.store.config.bar;
        let before = [bar.left.clone(), bar.center.clone(), bar.right.clone()];
        let mut after = before.clone();
        change(&mut after);
        for ((key, _), (old, new)) in SECTIONS.iter().zip(before.iter().zip(&after)) {
            if old != new {
                let value = toml::Value::Array(new.iter().map(|m| toml::Value::String(word(m))).collect());
                if let Err(error) = self.store.set(key, value) {
                    self.problem = Some(error);
                    return;
                }
            }
        }
        self.problem = None;
    }

    /// A screen the bar is on, or not, by its description (or `"*"` for all).
    pub(super) fn set_screen(&mut self, screen: String, on: bool) {
        let mut screens: Vec<String> = self.store.config.bar.screens.clone();
        if screen == "*" {
            screens = if on { vec!["*".into()] } else { Vec::new() };
        } else {
            screens.retain(|s| *s != screen && s != "*");
            if on {
                screens.push(screen);
            }
        }
        let value = toml::Value::Array(screens.into_iter().map(toml::Value::String).collect());
        self.problem = self.store.set(SCREENS, value).err();
    }

    pub(super) fn bar_page(&self) -> Vec<El<Msg>> {
        let sizes = &self.theme.sizes;
        let bar = &self.store.config.bar;
        let toggle = |key: Key, on: bool| El::toggle(on, false, Some(Msg::Set(key, toml::Value::Boolean(!on))));
        let number = |key: Key, now: f32, min: f32, max: f32, step: f32| {
            El::slider(
                now,
                min,
                max,
                step,
                Some(move |value: f32| Msg::Set(key, toml::Value::Integer(value.round() as i64))),
            )
            .show_value()
            .width(Size::Fixed(220.0))
        };
        let mut groups =
            vec![
                self.group(
                    "Place",
                    vec![
                    self.setting(
                        POSITION,
                        "Edge",
                        "Screen edge the bar attaches to (top, bottom, left, or right).",
                        self.choice(
                            POSITION,
                            &[("top", "Top"), ("bottom", "Bottom"), ("left", "Left"), ("right", "Right")],
                            &word(&bar.position),
                        ),
                    ),
                    self.setting(
                        LOOK,
                        "Style",
                        "One continuous bar, separate left/center/right islands, or per-module capsules.",
                        self.choice(
                            LOOK,
                            &[("whole", "Whole"), ("islands", "Islands"), ("capsules", "Capsules")],
                            &word(&bar.look),
                        ),
                    ),
                    self.setting(
                        HEIGHT,
                        "Height",
                        "Logical pixels (bar thickness: height on top/bottom, width on left/right).",
                        number(HEIGHT, bar.height, 24.0, 64.0, 1.0),
                    ),
                    self.setting(
                        MARGIN,
                        "Margin",
                        "How far it floats from the screen's edges.",
                        number(MARGIN, bar.margin, 0.0, 32.0, 1.0),
                    ),
                    self.setting(
                        AUTO_HIDE,
                        "Auto-hide",
                        "Hide the bar until the pointer touches its screen edge.",
                        toggle(AUTO_HIDE, bar.auto_hide),
                    ),
                    self.setting(
                        AUTO_HIDE_MODE,
                        "Auto-hide condition",
                        "Hide always, only when a fullscreen window is open, or whenever the workspace has windows.",
                        self.choice(
                            AUTO_HIDE_MODE,
                            &[
                                ("always", "Always"),
                                ("fullscreen", "On fullscreen"),
                                ("occupied", "When occupied"),
                            ],
                            &word(&bar.auto_hide_mode),
                        ),
                    ),
                    self.setting_below(SCREENS, "Screens", "None chosen: the main one alone.", self.screens()),
                ],
                ),
                self.group(
                    "Workspaces",
                    vec![
                        self.setting(
                            WS_APPS,
                            "App icons",
                            "Show application icons instead of abstract window blocks.",
                            toggle(WS_APPS, bar.workspaces.apps),
                        ),
                        self.setting(
                            WS_LABELS,
                            "Labels",
                            "Optional workspace number, roman numeral, or name beside windows.",
                            self.choice(
                                WS_LABELS,
                                &[
                                    ("none", "None"),
                                    ("numbers", "Numbers"),
                                    ("roman", "Roman"),
                                    ("names", "Names"),
                                ],
                                &word(&bar.workspaces.labels),
                            ),
                        ),
                        self.setting(
                            WS_SHAPE,
                            "Active indicator",
                            "Shape of the active workspace highlight.",
                            self.choice(
                                WS_SHAPE,
                                &[("round", "Rounded"), ("pill", "Pill"), ("bar", "Underline")],
                                &word(&bar.workspaces.shape),
                            ),
                        ),
                        self.setting(
                            WS_EMPTY,
                            "Show empty",
                            "Keep inactive empty workspaces visible on the bar.",
                            toggle(WS_EMPTY, bar.workspaces.empty),
                        ),
                    ],
                ),
                self.group(
                    "Parts",
                    vec![self.setting_of(
                        SECTIONS[2].0,
                        &[SECTIONS[0].0, SECTIONS[1].0, SECTIONS[2].0],
                        "On the bar",
                        "From its start to its end: drag a part, or move it with the arrows.",
                        self.modules(),
                        true,
                    )],
                ),
                self.group(
                    "Panels",
                    vec![
                        self.setting(
                            HOVER,
                            "Switch on hover",
                            "With a panel open, the pointer on another part opens its own.",
                            toggle(HOVER, bar.hover_switch),
                        ),
                        self.setting(
                            PANELS,
                            "They open",
                            "Out of their part, or down from the bar's edge.",
                            self.choice(
                                PANELS,
                                &[("grow", "Out of their part"), ("drop", "From the bar's edge")],
                                &word(&bar.panels),
                            ),
                        ),
                    ],
                ),
                self.group(
                    "Wheel on empty space",
                    vec![
                        self.setting(
                            WHEEL_LEFT,
                            "Left third",
                            "Action when scrolling on empty space in the left third of the bar.",
                            self.choice(
                                WHEEL_LEFT,
                                &[
                                    ("none", "None"),
                                    ("volume", "Volume"),
                                    ("brightness", "Brightness"),
                                    ("workspaces", "Workspaces"),
                                    ("media", "Media"),
                                ],
                                &word(&bar.wheel.left),
                            ),
                        ),
                        self.setting(
                            WHEEL_CENTER,
                            "Center third",
                            "Action when scrolling on empty space in the center third of the bar.",
                            self.choice(
                                WHEEL_CENTER,
                                &[
                                    ("none", "None"),
                                    ("volume", "Volume"),
                                    ("brightness", "Brightness"),
                                    ("workspaces", "Workspaces"),
                                    ("media", "Media"),
                                ],
                                &word(&bar.wheel.center),
                            ),
                        ),
                        self.setting(
                            WHEEL_RIGHT,
                            "Right third",
                            "Action when scrolling on empty space in the right third of the bar.",
                            self.choice(
                                WHEEL_RIGHT,
                                &[
                                    ("none", "None"),
                                    ("volume", "Volume"),
                                    ("brightness", "Brightness"),
                                    ("workspaces", "Workspaces"),
                                    ("media", "Media"),
                                ],
                                &word(&bar.wheel.right),
                            ),
                        ),
                        self.setting(
                            WHEEL_BRIGHTNESS_STEP,
                            "Brightness step",
                            "Percent brightness changes per scroll notch.",
                            number(WHEEL_BRIGHTNESS_STEP, bar.wheel.brightness_step, 1.0, 20.0, 1.0),
                        ),
                    ],
                ),
                self.group(
                    "Clock",
                    vec![
                        self.setting(
                            CLOCK_FORMAT,
                            "Time",
                            "As strftime has it: %H:%M, %-I:%M %p.",
                            self.typed_field(CLOCK_FORMAT, None, "%H:%M", Size::Fixed(160.0)),
                        ),
                        self.setting(
                            CLOCK_SECONDS,
                            "Seconds",
                            "Show seconds when using the default %H:%M format.",
                            toggle(CLOCK_SECONDS, bar.clock.seconds),
                        ),
                        self.setting(DATE, "Date", "The date beside the time.", toggle(DATE, bar.clock.date)),
                        self.setting(
                            DATE_FORMAT,
                            "Date as",
                            "As strftime has it: %a %-d %b.",
                            self.typed_field(DATE_FORMAT, None, "%a %-d %b", Size::Fixed(160.0)),
                        ),
                        self.setting(
                            CLOCK_WEEKS,
                            "Week numbers",
                            "Show ISO week numbers in the calendar popup.",
                            toggle(CLOCK_WEEKS, bar.clock.week_numbers),
                        ),
                        self.setting_below(
                            CLOCK_CALENDARS,
                            "Local calendars",
                            "Comma-separated .ics files or directories shown in the calendar popup.",
                            self.typed_field(CLOCK_CALENDARS, None, "~/.local/share/calendars", Size::Fill(1.0)),
                        ),
                    ],
                ),
                self.group(
                    "Weather",
                    vec![
                        self.setting(
                            WEATHER_UNIT,
                            "Temperature unit",
                            "Unit used by the optional weather module (Open-Meteo, cached on disk).",
                            self.choice(
                                WEATHER_UNIT,
                                &[("celsius", "Celsius"), ("fahrenheit", "Fahrenheit")],
                                &word(&bar.weather.unit),
                            ),
                        ),
                        self.setting(
                            WEATHER_INTERVAL,
                            "Refresh interval",
                            "Minutes between Open-Meteo cache refreshes (minimum 10).",
                            number(WEATHER_INTERVAL, bar.weather.interval as f32, 10.0, 120.0, 5.0),
                        ),
                        self.setting(
                            WEATHER_LAT,
                            "Latitude",
                            "Optional latitude (-90..90); empty inherits Night Light latitude.",
                            self.typed_field(WEATHER_LAT, None, "inherit night.latitude", Size::Fixed(160.0)),
                        ),
                        self.setting(
                            WEATHER_LON,
                            "Longitude",
                            "Optional longitude (-180..180); empty inherits Night Light longitude.",
                            self.typed_field(WEATHER_LON, None, "inherit night.longitude", Size::Fixed(160.0)),
                        ),
                    ],
                ),
                self.group(
                    "Tray",
                    vec![
                        self.setting(
                            TRAY_DRAWER,
                            "Tray drawer",
                            "Keep unpinned tray icons behind a toggle button.",
                            toggle(TRAY_DRAWER, bar.tray.drawer),
                        ),
                        self.setting(
                            TRAY_PASSIVE,
                            "Show passive items",
                            "Include tray icons whose status is Passive.",
                            toggle(TRAY_PASSIVE, bar.tray.passive),
                        ),
                        self.setting_below(
                            TRAY_PINNED,
                            "Pinned tray items",
                            "Item IDs kept visible outside the tray drawer (comma-separated).",
                            self.typed_field(TRAY_PINNED, None, "nm-applet, telegram-desktop", Size::Fill(1.0)),
                        ),
                        self.setting_below(
                            TRAY_HIDDEN,
                            "Hidden tray items",
                            "Item IDs hidden completely from the tray (comma-separated).",
                            self.typed_field(TRAY_HIDDEN, None, "spotify-client", Size::Fill(1.0)),
                        ),
                    ],
                ),
                self.group(
                    "Labels and media",
                    vec![
                        self.setting(
                            BATTERY_LABEL,
                            "Battery percentage",
                            "When to show the charge percentage beside the battery icon.",
                            self.choice(
                                BATTERY_LABEL,
                                &[("never", "Never"), ("hover", "On hover"), ("always", "Always")],
                                bar.battery.label.word(),
                            ),
                        ),
                        self.setting(
                            SOUND_LABEL,
                            "Volume percentage",
                            "When to show the volume percentage beside the speaker icon.",
                            self.choice(
                                SOUND_LABEL,
                                &[("never", "Never"), ("hover", "On hover"), ("always", "Always")],
                                bar.sound.label.word(),
                            ),
                        ),
                        self.setting(
                            NETWORK_LABEL,
                            "Network name",
                            "When to show the connected Wi-Fi SSID or link name beside the network icon.",
                            self.choice(
                                NETWORK_LABEL,
                                &[("never", "Never"), ("hover", "On hover"), ("always", "Always")],
                                bar.network.label.word(),
                            ),
                        ),
                        self.setting(
                            MEDIA_MAX_CHARS,
                            "Media title length",
                            "Maximum characters shown for the playing track on the bar.",
                            number(MEDIA_MAX_CHARS, bar.media.max_chars as f32, 10.0, 80.0, 2.0),
                        ),
                    ],
                ),
                self.group(
                    "Sound and network",
                    vec![
                        self.setting(
                            SOUND_STEP,
                            "Wheel step",
                            "Percent a notch of the wheel moves the volume.",
                            number(SOUND_STEP, bar.sound.step, 1.0, 20.0, 1.0),
                        ),
                        self.setting(
                            SOUND_MAX,
                            "Loudest",
                            "How far the wheel goes; past 100 is louder than made to be.",
                            number(SOUND_MAX, bar.sound.max, 100.0, 150.0, 5.0),
                        ),
                        self.setting(
                            NETWORK_TAILSCALE,
                            "Tailscale status",
                            "Poll local Tailscale status and show a quick toggle on the Wi-Fi page.",
                            toggle(NETWORK_TAILSCALE, bar.network.tailscale),
                        ),
                        self.setting_below(
                            VPN,
                            "VPN connections",
                            "Tunnels that count as a VPN, by name.",
                            self.vpn(),
                        ),
                    ],
                ),
                self.group(
                    "Custom scripts",
                    vec![self.setting_below(
                    SCRIPTS,
                    "Script modules",
                    "Shell commands printing plain text or JSON {\"text\", \"tooltip\", \"icon\"} to show on the bar.",
                    self.bar_scripts(),
                )],
                ),
            ];
        // What a click runs: for now, and out of the way.
        let mut advanced = vec![
            El::button(
                if self.advanced { "Advanced" } else { "Advanced…" },
                ButtonStyle::Text,
                Some(Msg::Advanced),
            )
            .key("advanced"),
        ];
        if self.advanced || self.indexing.get().is_some() {
            advanced.extend(ON_CLICK.iter().map(|(key, name)| {
                self.setting_below(
                    key,
                    name,
                    "What a click runs, as words, until it has a panel of its own.",
                    self.typed_field(key, None, "nothing", Size::Fill(1.0)),
                )
            }));
            groups.push(self.group("What a click runs", advanced).key("advanced-open"));
        } else {
            groups.push(El::column(sizes.gap, advanced).align(Align::Start).key("advanced-shut"));
        }
        groups
    }

    /// Editable list of `[[bar.scripts]]` modules.
    fn bar_scripts(&self) -> El<Msg> {
        const SCRIPT_SECTIONS: [(&str, &str); 3] = [("left", "Start"), ("center", "Middle"), ("right", "End")];
        let sizes = &self.theme.sizes;
        let scripts = &self.store.config.bar.scripts;
        let mut rows: Vec<El<Msg>> = scripts
            .iter()
            .enumerate()
            .map(|(at, script)| {
                let sec_word = word(&script.section);
                let sec_idx = SCRIPT_SECTIONS.iter().position(|(w, _)| *w == sec_word);
                El::card(
                    CardStyle::Outlined,
                    None,
                    sizes.gap / 2.0,
                    vec![
                        El::row(
                            sizes.gap / 2.0,
                            vec![
                                El::field(
                                    script.name.clone(),
                                    "Name",
                                    Some(move |text: String| Msg::ScriptField(at, "name", text)),
                                )
                                .width(Size::Fill(1.0))
                                .key(("script-name", at)),
                                El::menu(
                                    SCRIPT_SECTIONS.iter().map(|(_, label)| (*label).to_owned()).collect(),
                                    sec_idx,
                                    "",
                                    Some(move |idx: usize| Msg::ScriptSection(at, idx)),
                                )
                                .width(Size::Fixed(110.0)),
                                El::field(
                                    script.every.to_string(),
                                    "sec",
                                    Some(move |text: String| Msg::ScriptField(at, "every", text)),
                                )
                                .width(Size::Fixed(64.0))
                                .key(("script-every", at)),
                                El::press(
                                    0.0,
                                    vec![El::icon("close").ink(Ink::OnSurfaceVariant)],
                                    Some(Msg::ScriptRemove(at)),
                                )
                                .padding(Edges::all(6.0))
                                .tooltip("Remove script")
                                .key(("script-remove", at)),
                            ],
                        )
                        .align(Align::Center)
                        .width(Size::Fill(1.0)),
                        El::field(
                            script.command.clone(),
                            "Command (sh -c)",
                            Some(move |text: String| Msg::ScriptField(at, "command", text)),
                        )
                        .width(Size::Fill(1.0))
                        .key(("script-command", at)),
                        El::row(
                            sizes.gap / 2.0,
                            vec![
                                El::field(
                                    script.icon.clone(),
                                    "Icon (optional)",
                                    Some(move |text: String| Msg::ScriptField(at, "icon", text)),
                                )
                                .width(Size::Fixed(140.0))
                                .key(("script-icon", at)),
                                El::field(
                                    script.on_click.clone(),
                                    "Left-click action (optional)",
                                    Some(move |text: String| Msg::ScriptField(at, "on_click", text)),
                                )
                                .width(Size::Fill(1.0))
                                .key(("script-click", at)),
                            ],
                        )
                        .width(Size::Fill(1.0)),
                        El::row(
                            sizes.gap / 2.0,
                            vec![
                                El::field(
                                    script.on_scroll.clone(),
                                    "Scroll command (optional)",
                                    Some(move |text: String| Msg::ScriptField(at, "on_scroll", text)),
                                )
                                .width(Size::Fill(1.0))
                                .key(("script-scroll", at)),
                                El::text("Stream", Type::Label).ink(Ink::OnSurfaceVariant),
                                El::toggle(
                                    script.signal,
                                    false,
                                    Some(Msg::ScriptField(
                                        at,
                                        "signal",
                                        if script.signal { "false" } else { "true" }.into(),
                                    )),
                                )
                                .key(("script-signal", at)),
                            ],
                        )
                        .width(Size::Fill(1.0)),
                    ],
                )
                .padding(Edges::all(sizes.gap))
                .width(Size::Fill(1.0))
            })
            .collect();
        rows.push(El::button("Add bar script", ButtonStyle::Tonal, Some(Msg::ScriptAdd)).key("script-add"));
        El::column(sizes.gap / 2.0, rows)
            .align(Align::Start)
            .width(Size::Fill(1.0))
    }

    /// The screens there are, each on or off.
    fn screens(&self) -> El<Msg> {
        let sizes = &self.theme.sizes;
        let chosen = &self.store.config.bar.screens;
        let all_on = chosen.iter().any(|s| s == "*");
        let outputs = self.outputs.borrow();
        let mut rows: Vec<El<Msg>> = vec![El::row(
            sizes.gap,
            vec![
                El::column(
                    0.0,
                    vec![
                        El::text("All connected screens", Type::Body).width(Size::Fill(1.0)),
                        El::text("Show the bar on every monitor automatically (*)", Type::Small)
                            .ink(Ink::OnSurfaceVariant),
                    ],
                )
                .align(Align::Start)
                .width(Size::Fill(1.0)),
                El::toggle(all_on, false, Some(Msg::Screen("*".into(), !all_on))).key(("screen", "*".to_owned())),
            ],
        )];
        rows.extend(outputs.iter().map(|output| {
            let on = !all_on && chosen.iter().any(|s| *s == output.description || *s == output.name);
            let name = if output.description.is_empty() {
                output.name.clone()
            } else {
                output.description.clone()
            };
            let by = if output.description.is_empty() {
                output.name.clone()
            } else {
                output.description.clone()
            };
            El::row(
                sizes.gap,
                vec![
                    El::column(
                        0.0,
                        vec![
                            El::text(name, Type::Body).width(Size::Fill(1.0)),
                            El::text(output.name.clone(), Type::Small).ink(Ink::OnSurfaceVariant),
                        ],
                    )
                    .align(Align::Start)
                    .width(Size::Fill(1.0)),
                    El::toggle(on, false, Some(Msg::Screen(by, !on))).key(("screen", output.name.clone())),
                ],
            )
        }));
        // Chosen, but not here now: kept, and can be let go.
        for gone in chosen
            .iter()
            .filter(|s| *s != "*" && !outputs.iter().any(|o| o.description == **s || o.name == **s))
        {
            rows.push(El::row(
                sizes.gap,
                vec![
                    El::text(format!("{gone} (not connected)"), Type::Body)
                        .ink(Ink::OnSurfaceVariant)
                        .width(Size::Fill(1.0)),
                    El::toggle(true, false, Some(Msg::Screen(gone.clone(), false))),
                ],
            ));
        }
        El::column(sizes.gap / 2.0, rows).width(Size::Fill(1.0))
    }

    /// The bar as it is laid out: its three places side by side, the parts
    /// in each from its start, to drag within a place and between them;
    /// each place adds what is not on the bar, and each part comes off by
    /// its cross. With the keyboard, the arrows move the part focused.
    fn modules(&self) -> El<Msg> {
        let sizes = &self.theme.sizes;
        let bar = &self.store.config.bar;
        let mut places = [bar.left.clone(), bar.center.clone(), bar.right.clone()];
        // A part being dragged shows where it would go, the others making room.
        if let Some((module, to, place)) = self.parts_over {
            over(&mut places, module, to, place);
        }
        let unused: Vec<Module> = MODULES
            .iter()
            .map(|(module, _)| *module)
            .filter(|module| !places.iter().any(|parts| parts.contains(module)))
            .collect();
        let zones: Vec<El<Msg>> = SECTIONS
            .iter()
            .zip(places.iter())
            .enumerate()
            .map(|(section, ((_, title), parts))| {
                let mut chips: Vec<El<Msg>> = parts
                    .iter()
                    .enumerate()
                    .map(|(at, module)| self.chip(section, at, *module))
                    .collect();
                if chips.is_empty() {
                    chips.push(
                        El::text("Drop a part here", Type::Small)
                            .ink(Ink::OnSurfaceVariant)
                            .key(("zone-empty", section)),
                    );
                }
                let held = El::column(4.0, chips)
                    .width(Size::Fill(1.0))
                    .padding(Edges::xy(0.0, 4.0));
                let mut column = vec![El::text(*title, Type::Label).ink(Ink::OnSurfaceVariant), held];
                if !unused.is_empty() {
                    let offered = unused.clone();
                    column.push(
                        El::menu(
                            unused.iter().map(|module| module_name(*module).to_owned()).collect(),
                            None,
                            "Add",
                            Some(move |at: usize| Msg::ModuleAdd(section, offered[at])),
                        )
                        .width(Size::Fill(1.0))
                        .key(("module-add", section)),
                    );
                }
                let zone = El::card(CardStyle::Outlined, None, sizes.gap / 2.0, column)
                    .padding(Edges::all(sizes.gap / 2.0))
                    .width(Size::Fill(1.0))
                    // All of the place takes a part let go on it: its name,
                    // its parts, the room below them.
                    .drop_zone("parts", move |item, place| {
                        Msg::ModuleDrop(MODULES[item as usize].0, section, place)
                    })
                    .on_drag_over(move |item, place| Msg::ModuleOver(MODULES[item as usize].0, section, place))
                    .key(("zone", section));
                if self.stacked {
                    zone
                } else {
                    zone.height(Size::Fill(1.0))
                }
            })
            .collect();
        // Side by side where each has room for its parts' names; else one
        // under another, from the start.
        if self.stacked {
            El::column(sizes.gap / 2.0, zones).width(Size::Fill(1.0))
        } else {
            El::row(sizes.gap / 2.0, zones)
                .align(Align::Stretch)
                .width(Size::Fill(1.0))
        }
    }

    /// A part in its place: taken by the pointer to another place or spot,
    /// moved by the arrows, off the bar by its cross.
    fn chip(&self, section: usize, at: usize, module: Module) -> El<Msg> {
        let item = MODULES.iter().position(|(m, _)| *m == module).unwrap_or(0) as u64;
        let name = word(&module);
        El::press(
            6.0,
            vec![
                El::icon("grip").ink(Ink::OnSurfaceVariant),
                El::text(module_name(module), Type::Body)
                    .ellipsis()
                    .width(Size::Fill(1.0)),
                El::press(
                    0.0,
                    vec![El::icon("close").ink(Ink::OnSurfaceVariant)],
                    Some(Msg::ModuleRemove(section, at)),
                )
                .padding(Edges::all(4.0))
                .tooltip("Off the bar")
                .key(("module-remove", name.clone())),
            ],
            None,
        )
        .selected(true)
        .draggable("parts", item)
        .on_arrows(move |dx, dy| Msg::ModuleShift(section, at, dx, dy))
        .padding(Edges {
            top: 4.0,
            right: 4.0,
            bottom: 4.0,
            left: 8.0,
        })
        .width(Size::Fill(1.0))
        .glide()
        // Dragged to another place, the same chip: it glides there.
        .roams()
        .key(("chip", name))
    }

    /// The names that count as a VPN, each to change or remove, and one more.
    fn vpn(&self) -> El<Msg> {
        let sizes = &self.theme.sizes;
        let mut rows: Vec<El<Msg>> = (0..self.store.config.bar.network.vpn.len())
            .map(|at| {
                El::row(
                    sizes.gap,
                    vec![
                        self.typed_field(VPN, Some(at), "a connection's name", Size::Fill(1.0))
                            .key(("vpn", at)),
                        El::press(
                            0.0,
                            vec![El::icon("trash").ink(Ink::OnSurfaceVariant)],
                            Some(Msg::VpnRemove(at)),
                        )
                        .padding(Edges::all(8.0))
                        .tooltip("Remove")
                        .key(("vpn-remove", at)),
                    ],
                )
            })
            .collect();
        rows.push(El::row(
            sizes.gap,
            vec![
                El::field(self.vpn_new.clone(), "Add a name", Some(Msg::VpnNew))
                    .on_submit(Msg::VpnAdd)
                    .width(Size::Fill(1.0))
                    .key("vpn-new"),
                El::button(
                    "Add",
                    ButtonStyle::Tonal,
                    (!self.vpn_new.trim().is_empty()).then_some(Msg::VpnAdd),
                )
                .key("vpn-add"),
            ],
        ));
        El::column(sizes.gap / 2.0, rows).width(Size::Fill(1.0))
    }

    /// The bar's things a test presses, by name.
    pub(super) fn bar_rects(&self, rects: &mut serde_json::Map<String, serde_json::Value>) {
        let at_rect = |r: Option<yokoso_ui::Rect>| r.map(|r| [r.x, r.y, r.w, r.h]);
        let mut put = |name: String, rect| {
            rects.insert(name, serde_json::json!(at_rect(rect)));
        };
        for key in [
            POSITION,
            LOOK,
            HEIGHT,
            MARGIN,
            AUTO_HIDE,
            AUTO_HIDE_MODE,
            WS_APPS,
            WS_LABELS,
            WS_SHAPE,
            WS_EMPTY,
            SCREENS,
            HOVER,
            PANELS,
            CLOCK_SECONDS,
            DATE,
            CLOCK_WEEKS,
            CLOCK_CALENDARS,
            WEATHER_UNIT,
            WEATHER_INTERVAL,
            WEATHER_LAT,
            WEATHER_LON,
            BATTERY_LABEL,
            SOUND_LABEL,
            NETWORK_LABEL,
            NETWORK_TAILSCALE,
            MEDIA_MAX_CHARS,
            SOUND_STEP,
            SOUND_MAX,
            VPN,
            SECTIONS[2].0,
        ] {
            let name = key.join(".");
            put(name.clone(), self.tree.rect_of(("control", name.clone())));
            put(format!("{name}.reset"), self.tree.rect_of(("reset", name)));
        }
        for key in [CLOCK_FORMAT, DATE_FORMAT]
            .into_iter()
            .chain(ON_CLICK.iter().map(|(key, _)| *key))
            .chain([super::session_page::HELPER])
        {
            let name = key.join(".");
            put(format!("text.{name}"), self.tree.rect_of(("control", name.clone())));
            put(format!("{name}.reset"), self.tree.rect_of(("reset", name)));
        }
        for (module, _) in MODULES {
            let name = word(&module);
            for part in ["chip", "module-remove"] {
                put(format!("{part}.{name}"), self.tree.rect_of((part, name.clone())));
            }
        }
        for section in 0..3usize {
            put(format!("zone.{section}"), self.tree.rect_of(("zone", section)));
            put(
                format!("module-add.{section}"),
                self.tree.rect_of(("module-add", section)),
            );
        }
        for output in self.outputs.borrow().iter() {
            put(
                format!("screen.{}", output.name),
                self.tree.rect_of(("screen", output.name.clone())),
            );
        }
        for at in 0..self.store.config.bar.network.vpn.len() {
            put(format!("vpn.{at}"), self.tree.rect_of(("vpn", at)));
            put(format!("vpn-remove.{at}"), self.tree.rect_of(("vpn-remove", at)));
        }
        for name in ["module-add", "vpn-new", "vpn-add", "advanced"] {
            put(name.into(), self.tree.rect_of(name));
        }
    }
}
