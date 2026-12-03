//! The session's page: session menu options (confirmation, visible actions)
//! and the polkit authentication agent.

use yokoso_ui::el::{Align, Edges, El, Ink, Size, Type};

use super::{Key, Msg, Settings};
use crate::config::SessionAction;

pub const CONFIRM: Key = &["session", "confirm"];
pub const CONFIRM_SECONDS: Key = &["session", "confirm_seconds"];
pub const ACTIONS: Key = &["session", "actions"];
pub const POLKIT: Key = &["polkit", "enabled"];
pub const HELPER: Key = &["polkit", "helper"];

pub const ALL_ACTIONS: [(SessionAction, &str, &str); 6] = [
    (SessionAction::Lock, "lock", "Lock"),
    (SessionAction::Logout, "logout", "Log out"),
    (SessionAction::Suspend, "suspend", "Suspend"),
    (SessionAction::Hibernate, "hibernate", "Hibernate"),
    (SessionAction::Reboot, "reboot", "Reboot"),
    (SessionAction::Poweroff, "poweroff", "Power off"),
];

impl Settings {
    pub(super) fn session_page(&self) -> Vec<El<Msg>> {
        let sizes = &self.theme.sizes;
        let session = &self.store.config.session;
        let polkit = &self.store.config.polkit;
        let on = polkit.enabled;
        let (first, second) = ALL_ACTIONS.split_at(3);
        let row_of = |slice: &[(SessionAction, &str, &str)]| {
            El::row(
                sizes.gap / 2.0,
                slice
                    .iter()
                    .map(|(action, word, label)| {
                        let active = session.actions.contains(action);
                        El::press(
                            6.0,
                            vec![
                                El::icon(if active { "check" } else { "plus" }).ink(if active {
                                    Ink::Primary
                                } else {
                                    Ink::OnSurfaceVariant
                                }),
                                El::text(*label, Type::Label),
                            ],
                            Some(Msg::SessionActionToggle(*action)),
                        )
                        .selected(active)
                        .padding(Edges::xy(10.0, 6.0))
                        .key(("session-action", *word))
                    })
                    .collect(),
            )
            .align(Align::Center)
        };
        let chips_grid = El::column(sizes.gap / 2.0, vec![row_of(first), row_of(second)])
            .align(Align::Start)
            .width(Size::Fill(1.0));
        vec![
            self.group(
                "Session menu",
                vec![
                    self.setting(
                        CONFIRM,
                        "Confirm destructive actions",
                        "Require a second click before logging out, rebooting, or powering off.",
                        El::toggle(
                            session.confirm,
                            false,
                            Some(Msg::Set(CONFIRM, toml::Value::Boolean(!session.confirm))),
                        ),
                    ),
                    self.setting(
                        CONFIRM_SECONDS,
                        "Confirmation timeout",
                        "Seconds before a pending confirmation resets.",
                        self.count_slider(CONFIRM_SECONDS, session.confirm_seconds, 2.0, 15.0, 1.0),
                    ),
                    self.setting_below(
                        ACTIONS,
                        "Shown actions",
                        "Actions offered in the session overlay (unavailable system actions are hidden automatically).",
                        chips_grid,
                    ),
                ],
            ),
            self.group(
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
            ),
        ]
    }
}
