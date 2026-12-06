//! The launcher's settings page: terminal prefix, web search URL, default
//! currency for shorthand conversions, pinned/hidden apps, and editable custom slash-modes.

use yokoso_ui::el::{Align, ButtonStyle, CardStyle, Edges, El, Ink, Size, Type};

use super::{Key, Msg, Settings};

pub const TERMINAL: Key = &["launcher", "terminal"];
pub const WEB: Key = &["launcher", "web"];
pub const CURRENCY: Key = &["launcher", "currency"];
pub const PINNED: Key = &["launcher", "pinned"];
pub const HIDDEN: Key = &["launcher", "hidden"];
pub const MODES: Key = &["launcher", "modes"];

impl Settings {
    pub(super) fn launcher_page(&self) -> Vec<El<Msg>> {
        let sizes = &self.theme.sizes;
        let launcher = &self.store.config.launcher;
        let mut custom_rows: Vec<El<Msg>> = launcher
            .modes
            .iter()
            .enumerate()
            .map(|(at, mode)| {
                let name_draft = self
                    .mode_name_drafts
                    .get(&at)
                    .cloned()
                    .unwrap_or_else(|| mode.name.clone());
                let name_ok = crate::modes::check_name(name_draft.trim()).is_ok();
                let list_draft = self
                    .mode_list_drafts
                    .get(&at)
                    .cloned()
                    .unwrap_or_else(|| mode.list.clone());
                let list_ok = !list_draft.trim().is_empty();
                let live = mode.live;
                El::card(
                    CardStyle::Outlined,
                    None,
                    sizes.gap / 2.0,
                    vec![
                        El::row(
                            sizes.gap / 2.0,
                            vec![
                                El::field(
                                    name_draft,
                                    "prefix",
                                    Some(move |text: String| Msg::ModeField(at, "name", text)),
                                )
                                .invalid(!name_ok)
                                .width(Size::Fixed(130.0))
                                .key(("mode-name", at)),
                                El::field(
                                    mode.icon.clone(),
                                    "Icon",
                                    Some(move |text: String| Msg::ModeField(at, "icon", text)),
                                )
                                .width(Size::Fixed(110.0))
                                .key(("mode-icon", at)),
                                El::text("Live", Type::Small).ink(Ink::OnSurfaceVariant),
                                El::toggle(live, false, Some(Msg::ModeLive(at, !live))).key(("mode-live", at)),
                                El::spacer().width(Size::Fill(1.0)),
                                El::press(
                                    0.0,
                                    vec![El::icon("close").ink(Ink::OnSurfaceVariant)],
                                    Some(Msg::ModeRemove(at)),
                                )
                                .padding(Edges::all(6.0))
                                .tooltip("Remove slash mode")
                                .key(("mode-remove", at)),
                            ],
                        )
                        .align(Align::Center)
                        .width(Size::Fill(1.0)),
                        El::field(
                            list_draft,
                            "List command (prints text<TAB>subtext<TAB>value)",
                            Some(move |text: String| Msg::ModeField(at, "list", text)),
                        )
                        .invalid(!list_ok)
                        .width(Size::Fill(1.0))
                        .key(("mode-list", at)),
                        El::field(
                            mode.run.clone(),
                            "Run command ($1 = value; empty copies value)",
                            Some(move |text: String| Msg::ModeField(at, "run", text)),
                        )
                        .width(Size::Fill(1.0))
                        .key(("mode-run", at)),
                    ],
                )
                .padding(Edges::all(sizes.gap))
                .width(Size::Fill(1.0))
            })
            .collect();
        custom_rows.push(El::button("Add slash mode", ButtonStyle::Tonal, Some(Msg::ModeAdd)).key("mode-add"));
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
                        "Type / in the launcher to list modes: /win, /calc, /emoji, /shot, /clip, /wall, /ps, /color, /keys, plus custom modes below. Type > for shell commands and ? for web search.",
                        Type::Small,
                    )
                    .ink(Ink::OnSurfaceVariant)
                    .width(Size::Fill(1.0)),
                    self.setting_below(
                        MODES,
                        "Custom slash modes",
                        "Script-backed /prefix modes with optional live re-querying.",
                        El::column(sizes.gap / 2.0, custom_rows)
                            .align(Align::Start)
                            .width(Size::Fill(1.0)),
                    ),
                ],
            ),
        ]
    }
}
