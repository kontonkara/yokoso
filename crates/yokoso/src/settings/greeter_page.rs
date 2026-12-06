//! The greeter's settings page: default user/session, remember behavior,
//! output pinning, idle fade timeout, firmware/boot entry actions, and scale.

use yokoso_ui::el::{El, Size};

use super::{Key, Msg, Settings};

pub const USER: Key = &["greeter", "user"];
pub const SESSION: Key = &["greeter", "session"];
pub const SHOW_USERS: Key = &["greeter", "show_users"];
pub const REMEMBER: Key = &["greeter", "remember"];
pub const SESSION_DIRS: Key = &["greeter", "session_dirs"];
pub const OUTPUT: Key = &["greeter", "output"];
pub const IDLE: Key = &["greeter", "idle"];
pub const FIRMWARE: Key = &["greeter", "firmware"];
pub const BOOT_ENTRIES: Key = &["greeter", "boot_entries"];
pub const SCALE: Key = &["greeter", "scale"];

impl Settings {
    pub(super) fn greeter_page(&self) -> Vec<El<Msg>> {
        let g = &self.store.config.greeter;
        let toggle = |key: Key, on: bool| El::toggle(on, false, Some(Msg::Set(key, toml::Value::Boolean(!on))));
        vec![
            self.group(
                "Login",
                vec![
                    self.setting_below(
                        USER,
                        "Default user",
                        "Username pre-filled before anyone has logged in; empty prompts to type one.",
                        self.typed_field(USER, None, "username", Size::Fill(1.0)),
                    ),
                    self.setting_below(
                        SESSION,
                        "Default session",
                        "Session .desktop name or display name (e.g. niri); empty picks the first found.",
                        self.typed_field(SESSION, None, "niri", Size::Fill(1.0)),
                    ),
                    self.setting(
                        SHOW_USERS,
                        "Show user list",
                        "Show local users beside the login field when more than one exists.",
                        toggle(SHOW_USERS, g.show_users),
                    ),
                    self.setting(
                        REMEMBER,
                        "Remember last login",
                        "Pre-select the last logged-in user and session on the next boot.",
                        toggle(REMEMBER, g.remember),
                    ),
                    self.setting_below(
                        SESSION_DIRS,
                        "Extra session directories",
                        "Additional comma-separated paths to scan for wayland session .desktop files.",
                        self.typed_field(SESSION_DIRS, None, "/usr/local/share/wayland-sessions", Size::Fill(1.0)),
                    ),
                ],
            ),
            self.group(
                "Display & power",
                vec![
                    self.setting_below(
                        OUTPUT,
                        "Preferred monitor",
                        "Connector or monitor description to place the greeter on (F4 cycles monitors).",
                        self.typed_field(OUTPUT, None, "eDP-1", Size::Fill(1.0)),
                    ),
                    self.setting(
                        IDLE,
                        "Idle screen fade",
                        "Seconds of inactivity before fading the login screen to black; 0 disables.",
                        self.count_slider(IDLE, g.idle as f32, 0.0, 600.0, 15.0),
                    ),
                    self.setting(
                        SCALE,
                        "UI scale",
                        "Scale multiplier for kiosk compositors such as cage that run at 1x.",
                        El::slider(
                            g.scale,
                            0.75,
                            2.0,
                            0.05,
                            Some(|scale: f32| {
                                Msg::Set(SCALE, toml::Value::Float((f64::from(scale) * 20.0).round() / 20.0))
                            }),
                        )
                        .show_value()
                        .width(Size::Fixed(220.0)),
                    ),
                    self.setting(
                        FIRMWARE,
                        "Reboot to UEFI button",
                        "Offer a two-click Reboot to UEFI Firmware button when supported by logind.",
                        toggle(FIRMWARE, g.firmware),
                    ),
                    self.setting(
                        BOOT_ENTRIES,
                        "Boot entry selector",
                        "Offer a systemd-boot entry reboot picker when supported by logind and bootctl.",
                        toggle(BOOT_ENTRIES, g.boot_entries),
                    ),
                ],
            ),
        ]
    }
}
