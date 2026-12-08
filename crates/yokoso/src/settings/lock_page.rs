//! The lock's page: when nothing happens the screens dim, the session locks,
//! the screens go off, the machine sleeps; and what the lock screen shows.

use yokoso_ui::el::{ButtonStyle, El, Size};

use super::{Key, Msg, Settings};

pub const DIM: Key = &["idle", "dim"];
pub const LOCK: Key = &["idle", "lock"];
pub const SCREENS: Key = &["idle", "screens_off"];
pub const SUSPEND: Key = &["idle", "suspend"];
pub const FADE: Key = &["idle", "dim_fade"];
pub const OPACITY: Key = &["idle", "dim_opacity"];
pub const BEFORE_SLEEP: Key = &["idle", "lock_before_sleep"];
pub const PLAYING_HOLDS: Key = &["idle", "playing_holds"];
pub const BAT_DIM: Key = &["idle", "battery", "dim"];
pub const BAT_LOCK: Key = &["idle", "battery", "lock"];
pub const BAT_SCREENS: Key = &["idle", "battery", "screens_off"];
pub const BAT_SUSPEND: Key = &["idle", "battery", "suspend"];
pub const CLOCK: Key = &["lock", "clock_format"];
pub const DATE: Key = &["lock", "date_format"];
pub const BATTERY: Key = &["lock", "show_battery"];
pub const MEDIA: Key = &["lock", "show_media"];
pub const FINGERPRINT: Key = &["lock", "fingerprint"];
pub const PAM: Key = &["lock", "pam_service"];

impl Settings {
    /// A stretch of idle time, in minutes; 0 for never. The config keeps it
    /// in seconds.
    fn minutes(&self, key: Key, seconds: u32, most: f32) -> El<Msg> {
        El::slider(
            seconds as f32 / 60.0,
            0.0,
            most,
            1.0,
            Some(move |minutes: f32| Msg::Set(key, toml::Value::Integer((minutes.round() as i64) * 60))),
        )
        .show_value()
        .width(Size::Fixed(220.0))
    }

    pub(super) fn lock_page(&self) -> Vec<El<Msg>> {
        let idle = &self.store.config.idle;
        let lock = &self.store.config.lock;
        let toggle = |key: Key, on: bool| El::toggle(on, false, Some(Msg::Set(key, toml::Value::Boolean(!on))));
        let fade = El::slider(
            idle.dim_fade,
            0.0,
            10.0,
            0.5,
            Some(|seconds: f32| Msg::Set(FADE, toml::Value::Float((f64::from(seconds) * 2.0).round() / 2.0))),
        )
        .show_value()
        .width(Size::Fixed(220.0));
        let opacity = El::slider(
            idle.dim_opacity * 100.0,
            10.0,
            100.0,
            5.0,
            Some(|percent: f32| {
                Msg::Set(
                    OPACITY,
                    toml::Value::Float((f64::from(percent) / 100.0 * 100.0).round() / 100.0),
                )
            }),
        )
        .show_value()
        .width(Size::Fixed(220.0));
        let mut groups = vec![
            self.group(
                "When nothing happens",
                vec![
                    self.setting(
                        DIM,
                        "A warning from",
                        "Minutes without input before the screens dim, as a warning; 0 for never.",
                        self.minutes(DIM, idle.dim, 60.0),
                    ),
                    self.setting(
                        FADE,
                        "Dimming takes",
                        "Seconds to come and go; any movement takes it away at once.",
                        fade,
                    ),
                    self.setting(
                        OPACITY,
                        "It gets",
                        "How dark, percent of the whole; the theme's background shows through.",
                        opacity,
                    ),
                    self.setting(
                        LOCK,
                        "Locks after",
                        "Minutes without input; 0 for never.",
                        self.minutes(LOCK, idle.lock, 60.0),
                    ),
                    self.setting(
                        SCREENS,
                        "Screens off after",
                        "Minutes without input; a key or a touch brings them back.",
                        self.minutes(SCREENS, idle.screens_off, 120.0),
                    ),
                    self.setting(
                        SUSPEND,
                        "Sleep after",
                        "Minutes without input; 0 for never.",
                        self.minutes(SUSPEND, idle.suspend, 120.0),
                    ),
                    self.setting(
                        BEFORE_SLEEP,
                        "Locked before sleep",
                        "The session locks before the machine sleeps.",
                        toggle(BEFORE_SLEEP, idle.lock_before_sleep),
                    ),
                    self.setting(
                        PLAYING_HOLDS,
                        "Keep awake while media plays",
                        "Hold back dimming, locking and sleep while a player is playing.",
                        toggle(PLAYING_HOLDS, idle.playing_holds),
                    ),
                ],
            ),
            self.group(
                "On battery",
                vec![
                    self.setting(
                        BAT_DIM,
                        "Dim after",
                        "Minutes on battery; 0 uses the AC timeout.",
                        self.minutes(BAT_DIM, idle.battery.dim.unwrap_or(0), 60.0),
                    ),
                    self.setting(
                        BAT_LOCK,
                        "Lock after",
                        "Minutes on battery; 0 uses the AC timeout.",
                        self.minutes(BAT_LOCK, idle.battery.lock.unwrap_or(0), 60.0),
                    ),
                    self.setting(
                        BAT_SCREENS,
                        "Screens off after",
                        "Minutes on battery; 0 uses the AC timeout.",
                        self.minutes(BAT_SCREENS, idle.battery.screens_off.unwrap_or(0), 120.0),
                    ),
                    self.setting(
                        BAT_SUSPEND,
                        "Sleep after",
                        "Minutes on battery; 0 uses the AC timeout.",
                        self.minutes(BAT_SUSPEND, idle.battery.suspend.unwrap_or(0), 120.0),
                    ),
                ],
            ),
            self.group(
                "Lock screen",
                vec![
                    self.setting(
                        CLOCK,
                        "Time",
                        "As strftime has it; empty for the bar's.",
                        self.typed_field(CLOCK, None, "%H:%M", Size::Fixed(160.0)),
                    ),
                    self.setting(
                        DATE,
                        "Date as",
                        "As strftime has it; empty for the bar's.",
                        self.typed_field(DATE, None, "%A, %-d %B", Size::Fixed(160.0)),
                    ),
                    self.setting(
                        BATTERY,
                        "Battery",
                        "Its charge in a corner, where there is one.",
                        toggle(BATTERY, lock.show_battery),
                    ),
                    self.setting(
                        MEDIA,
                        "Media controls",
                        "Show the active media track with playback controls on the lock screen.",
                        toggle(MEDIA, lock.show_media),
                    ),
                    self.setting(
                        FINGERPRINT,
                        "Fingerprint unlock",
                        "Verify enrolled fingerprints via fprintd alongside password entry.",
                        toggle(FINGERPRINT, lock.fingerprint),
                    ),
                    El::button("Lock now", ButtonStyle::Tonal, Some(Msg::LockNow)).key("lock-now"),
                ],
            ),
        ];
        // The PAM service: for now, and out of the way.
        let mut advanced = vec![
            El::button(
                if self.lock_more { "Advanced" } else { "Advanced…" },
                ButtonStyle::Text,
                Some(Msg::LockMore),
            )
            .key("lock-advanced"),
        ];
        if self.lock_more || self.indexing.get().is_some() {
            advanced.push(self.setting_below(
                PAM,
                "Checked by",
                "The PAM service the password is checked by: a file of that name in /etc/pam.d.",
                self.typed_field(PAM, None, "yokoso", Size::Fill(1.0)),
            ));
            groups.push(self.group("What checks passwords", advanced).key("lock-advanced-open"));
        } else {
            groups.push(El::column(self.theme.sizes.gap, advanced).align(yokoso_ui::el::Align::Start));
        }
        groups
    }
}
