//! The session's page: the dialog that asks for a password when an app
//! needs more rights than it has.

use yokoso_ui::el::{El, Size};

use super::{Key, Msg, Settings};

pub const POLKIT: Key = &["polkit", "enabled"];
pub const HELPER: Key = &["polkit", "helper"];

impl Settings {
    pub(super) fn session_page(&self) -> Vec<El<Msg>> {
        let polkit = &self.store.config.polkit;
        let on = polkit.enabled;
        vec![self.group(
            "Passwords",
            vec![
                self.setting(
                    POLKIT,
                    "Ask for passwords",
                    "The shell asks when an app needs more rights. From the next start; off where another agent asks.",
                    El::toggle(on, false, Some(Msg::Set(POLKIT, toml::Value::Boolean(!on)))),
                ),
                self.setting_below(
                    HELPER,
                    "Checked by",
                    "polkit's own helper; empty for the one the system has.",
                    self.typed_field(HELPER, None, "polkit-agent-helper-1", Size::Fill(1.0)),
                ),
            ],
        )]
    }
}
