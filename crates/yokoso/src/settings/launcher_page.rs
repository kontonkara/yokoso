//! The launcher's settings page: terminal prefix, web search URL, default
//! currency for shorthand conversions, and summary of slash-modes.

use yokoso_ui::el::{Align, Edges, El, Ink, Size, Type};

use super::{Key, Msg, Settings};

pub const TERMINAL: Key = &["launcher", "terminal"];
pub const WEB: Key = &["launcher", "web"];
pub const CURRENCY: Key = &["launcher", "currency"];
pub const PINNED: Key = &["launcher", "pinned"];
pub const HIDDEN: Key = &["launcher", "hidden"];

impl Settings {
    pub(super) fn launcher_page(&self) -> Vec<El<Msg>> {
        let sizes = &self.theme.sizes;
        let launcher = &self.store.config.launcher;
        let mut custom_rows: Vec<El<Msg>> = launcher
            .modes
            .iter()
            .map(|mode| {
                let kind = if mode.live { "live" } else { "cached" };
                El::row(
                    sizes.gap,
                    vec![
                        El::text(format!("/{}", mode.name), Type::Body)
                            .weight(500.0)
                            .width(Size::Fixed(130.0)),
                        El::text(format!("{kind} \u{b7} {}", mode.list), Type::Small)
                            .ink(Ink::OnSurfaceVariant)
                            .ellipsis()
                            .width(Size::Fill(1.0)),
                    ],
                )
                .align(Align::Center)
                .padding(Edges::xy(0.0, 2.0))
                .width(Size::Fill(1.0))
            })
            .collect();
        if custom_rows.is_empty() {
            custom_rows.push(
                El::text(
                    "None configured. Add [[launcher.modes]] in config.toml for custom /prefix modes.",
                    Type::Small,
                )
                .ink(Ink::OnSurfaceVariant)
                .width(Size::Fill(1.0)),
            );
        }
        vec![
            self.group(
                "Search & launch",
                vec![
                    self.setting_below(
                        TERMINAL,
                        "Terminal command",
                        "Prefix for terminal apps (e.g. kitty -e). Empty uses xdg-terminal-exec or the first installed terminal.",
                        self.typed_field(TERMINAL, None, "kitty -e", Size::Fill(1.0)),
                    ),
                    self.setting_below(
                        WEB,
                        "Web search URL",
                        "Address template for ? queries (%s is replaced with the search text).",
                        self.typed_field(WEB, None, "https://duckduckgo.com/?q=%s", Size::Fill(1.0)),
                    ),
                    self.setting(
                        CURRENCY,
                        "Default currency",
                        "Optional 3-letter target currency (e.g. EUR, USD) for shorthand queries like 100 usd or $50.",
                        self.typed_field(CURRENCY, None, "EUR", Size::Fixed(120.0)),
                    ),
                    self.setting_below(
                        PINNED,
                        "Pinned apps",
                        "Desktop entry IDs pinned to the top when search is empty (comma-separated, e.g. kitty, firefox).",
                        self.typed_field(PINNED, None, "kitty, firefox", Size::Fill(1.0)),
                    ),
                    self.setting_below(
                        HIDDEN,
                        "Hidden apps",
                        "Desktop entry IDs hidden from launcher results (comma-separated).",
                        self.typed_field(HIDDEN, None, "avahi-discover, bssh", Size::Fill(1.0)),
                    ),
                ],
            ),
            self.group(
                "Slash modes",
                vec![
                    El::text(
                        "Type / in the launcher to list modes: /win, /calc, /emoji, /shot, /clip, /wall, /ps, /color, plus any custom modes below. Type > for shell commands and ? for web search.",
                        Type::Small,
                    )
                    .ink(Ink::OnSurfaceVariant)
                    .width(Size::Fill(1.0)),
                    El::column(4.0, custom_rows).width(Size::Fill(1.0)),
                ],
            ),
        ]
    }
}
