//! The bar's page: where it is, what is on it and how its panels open; and
//! the fields typed in that are written only once they are right, on every
//! page.

use yokoso_ui::el::{Align, ButtonStyle, Edges, El, Ink, Size, Type};

use super::{Key, Msg, RULES, Settings, store::Store, time_ok, word};
use crate::config::Module;

pub const POSITION: Key = &["bar", "position"];
pub const HEIGHT: Key = &["bar", "height"];
pub const MARGIN: Key = &["bar", "margin"];
pub const SCREENS: Key = &["bar", "screens"];
pub const HOVER: Key = &["bar", "hover_switch"];
pub const PANELS: Key = &["bar", "panels"];
pub const CLOCK_FORMAT: Key = &["bar", "clock", "format"];
pub const DATE: Key = &["bar", "clock", "date"];
pub const DATE_FORMAT: Key = &["bar", "clock", "date_format"];
pub const SOUND_STEP: Key = &["bar", "sound", "step"];
pub const SOUND_MAX: Key = &["bar", "sound", "max"];
pub const VPN: Key = &["bar", "network", "vpn"];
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
const MODULES: [(Module, &str); 10] = [
    (Module::Workspaces, "Workspaces"),
    (Module::Media, "Media"),
    (Module::Clock, "Clock"),
    (Module::Privacy, "Privacy"),
    (Module::Tray, "Tray"),
    (Module::Layout, "Keyboard layout"),
    (Module::Network, "Network"),
    (Module::Sound, "Sound"),
    (Module::Battery, "Battery"),
    (Module::Notifications, "Notifications"),
];

fn module_name(module: Module) -> &'static str {
    MODULES
        .iter()
        .find(|(m, _)| *m == module)
        .map_or("?", |(_, name)| *name)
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
        None if ON_CLICK.iter().any(|(click, _)| *click == key) => Some(toml::Value::Array(words())),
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
        None if key == ON_CLICK[0].0 => bar.battery.on_click.join(" "),
        None if key == ON_CLICK[1].0 => bar.network.on_click.join(" "),
        None if key == ON_CLICK[2].0 => bar.sound.on_click.join(" "),
        None if key == ON_CLICK[3].0 => bar.privacy.on_click.join(" "),
        None if key == super::QUIET_FROM => n.quiet_from.clone(),
        None => n.quiet_until.clone(),
    }
}

impl Settings {
    /// A field typed in: written if it is right, kept as typed either way.
    pub(super) fn take_typed(&mut self, key: Key, place: Option<usize>, text: String) {
        if let Some(value) = typed_value(&self.store, key, place, &text) {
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
        typed_value(&self.store, key, place, text).is_none() || same
    }

    /// A field written once it is right: what it shows, and whether that is.
    pub(super) fn typed_field(&self, key: Key, place: Option<usize>, placeholder: &str, width: Size) -> El<Msg> {
        let typed = self
            .typed
            .get(&(key, place))
            .cloned()
            .unwrap_or_else(|| typed_now(&self.store, key, place));
        let ok = typed_value(&self.store, key, place, &typed).is_some();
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

    /// A screen the bar is on, or not, by its description.
    pub(super) fn set_screen(&mut self, screen: String, on: bool) {
        let mut screens: Vec<String> = self.store.config.bar.screens.clone();
        screens.retain(|s| *s != screen);
        if on {
            screens.push(screen);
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
        let mut groups = vec![
            self.group(
                "Place",
                vec![
                    self.setting(
                        POSITION,
                        "Edge",
                        "At the top of the screen, or at the bottom.",
                        self.choice(POSITION, &[("top", "Top"), ("bottom", "Bottom")], &word(&bar.position)),
                    ),
                    self.setting(
                        HEIGHT,
                        "Height",
                        "Logical pixels.",
                        number(HEIGHT, bar.height, 24.0, 64.0, 1.0),
                    ),
                    self.setting(
                        MARGIN,
                        "Margin",
                        "How far it floats from the screen's edges.",
                        number(MARGIN, bar.margin, 0.0, 32.0, 1.0),
                    ),
                    self.setting_below(SCREENS, "Screens", "None chosen: the main one alone.", self.screens()),
                ],
            ),
            self.group(
                "Parts",
                vec![self.setting_of(
                    SECTIONS[2].0,
                    &[SECTIONS[0].0, SECTIONS[1].0, SECTIONS[2].0],
                    "On the bar",
                    "From its start to its end; a part goes to another place by its menu.",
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
                "Clock",
                vec![
                    self.setting(
                        CLOCK_FORMAT,
                        "Time",
                        "As strftime has it: %H:%M, %-I:%M %p.",
                        self.typed_field(CLOCK_FORMAT, None, "%H:%M", Size::Fixed(160.0)),
                    ),
                    self.setting(DATE, "Date", "The date beside the time.", toggle(DATE, bar.clock.date)),
                    self.setting(
                        DATE_FORMAT,
                        "Date as",
                        "As strftime has it: %a %-d %b.",
                        self.typed_field(DATE_FORMAT, None, "%a %-d %b", Size::Fixed(160.0)),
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
                    self.setting_below(
                        VPN,
                        "VPN connections",
                        "Tunnels that count as a VPN, by name.",
                        self.vpn(),
                    ),
                ],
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
            groups.push(self.group("What a click runs", advanced));
        } else {
            groups.push(El::column(sizes.gap, advanced).align(Align::Start));
        }
        groups
    }

    /// The screens there are, each on or off.
    fn screens(&self) -> El<Msg> {
        let sizes = &self.theme.sizes;
        let chosen = &self.store.config.bar.screens;
        let outputs = self.outputs.borrow();
        let mut rows: Vec<El<Msg>> = outputs
            .iter()
            .map(|output| {
                let on = chosen.iter().any(|s| *s == output.description || *s == output.name);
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
            })
            .collect();
        // Chosen, but not here now: kept, and can be let go.
        for gone in chosen
            .iter()
            .filter(|s| !outputs.iter().any(|o| o.description == **s || o.name == **s))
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

    /// The parts on the bar, place by place, each with its way up, down,
    /// elsewhere and off; and those that are not on it, to add.
    fn modules(&self) -> El<Msg> {
        let sizes = &self.theme.sizes;
        let bar = &self.store.config.bar;
        let places = [&bar.left, &bar.center, &bar.right];
        let mut column = Vec::new();
        for (section, ((_, title), parts)) in SECTIONS.iter().zip(places).enumerate() {
            column.push(El::text(*title, Type::Label).ink(Ink::OnSurfaceVariant));
            if parts.is_empty() {
                column.push(El::text("Nothing", Type::Small).ink(Ink::OnSurfaceVariant));
            }
            for (at, module) in parts.iter().enumerate() {
                let button = |icon: &'static str, tip: &str, message: Option<Msg>, key: &'static str| {
                    El::press(0.0, vec![El::icon(icon).ink(Ink::OnSurfaceVariant)], message)
                        .padding(Edges::all(6.0))
                        .tooltip(tip)
                        .key((key, word(module)))
                };
                column.push(
                    El::row(
                        4.0,
                        vec![
                            El::text(module_name(*module), Type::Body).width(Size::Fill(1.0)),
                            button(
                                "chevron-up",
                                "Before",
                                (at > 0).then_some(Msg::ModuleMove(section, at, -1)),
                                "module-up",
                            ),
                            button(
                                "chevron-down",
                                "After",
                                (at + 1 < parts.len()).then_some(Msg::ModuleMove(section, at, 1)),
                                "module-down",
                            ),
                            El::menu(
                                SECTIONS.iter().map(|(_, name)| (*name).to_owned()).collect(),
                                Some(section),
                                "",
                                Some(move |to: usize| Msg::ModuleTo(section, at, to)),
                            )
                            .width(Size::Fixed(120.0))
                            .key(("module-place", word(module))),
                            button(
                                "trash",
                                "Off the bar",
                                Some(Msg::ModuleRemove(section, at)),
                                "module-remove",
                            ),
                        ],
                    )
                    .width(Size::Fill(1.0)),
                );
            }
        }
        let unused: Vec<Module> = MODULES
            .iter()
            .map(|(module, _)| *module)
            .filter(|module| !places.iter().any(|parts| parts.contains(module)))
            .collect();
        if !unused.is_empty() {
            column.push(
                El::menu(
                    unused.iter().map(|module| module_name(*module).to_owned()).collect(),
                    None,
                    "Add a part…",
                    Some(move |at: usize| Msg::ModuleAdd(unused[at])),
                )
                .width(Size::Fixed(200.0))
                .key("module-add"),
            );
        }
        El::column(sizes.gap / 2.0, column).width(Size::Fill(1.0))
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
            HEIGHT,
            MARGIN,
            SCREENS,
            HOVER,
            PANELS,
            DATE,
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
        {
            let name = key.join(".");
            put(format!("text.{name}"), self.tree.rect_of(("control", name.clone())));
            put(format!("{name}.reset"), self.tree.rect_of(("reset", name)));
        }
        for (module, _) in MODULES {
            let name = word(&module);
            for part in ["module-up", "module-down", "module-place", "module-remove"] {
                put(format!("{part}.{name}"), self.tree.rect_of((part, name.clone())));
            }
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
