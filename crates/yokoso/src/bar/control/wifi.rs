//! The control center's Wi-Fi page: the switch, the networks in reach with
//! the one it is on first, a row unfolding to what can be done with its
//! network (a password typed, joined, left, forgotten), where a try at one
//! is and why it failed, and the VPNs, a switch each. What it shows comes
//! from the Wi-Fi's thread; what is pressed here goes to it, and nothing
//! waits for an answer.

use std::cell::Cell;

use serde_json::{Value, json};
use yokoso_ui::{
    app::Ui,
    el::{Align, ButtonStyle, Edges, El, Ink, Size, Type},
};

use super::{
    super::{Bar, Message, Msg as Sent, network},
    Page, Tile,
};
use crate::{
    lang::{Phrase, t},
    nm,
    nm_wifi::{self, Ask, Point, Step, Vpn, Wifi},
};

const ROW: f32 = 44.0;
const LABEL: f32 = 28.0;
const PAD: f32 = 10.0;
/// Rows of networks shown at once; more scroll.
const SHOWN: f32 = 7.0;
/// The fewest characters a password has.
const SHORTEST: usize = 8;

/// What the page keeps, as `bar.control.wifi`.
#[derive(Default)]
pub struct State {
    /// The Wi-Fi as its thread last said it.
    pub wifi: Wifi,
    asks: Option<async_channel::Sender<Ask>>,
    /// Whether the thread was told something looks at the Wi-Fi.
    watching: Cell<bool>,
    /// The network whose row is unfolded.
    open: Option<String>,
    /// The password being typed for it. Never dumped, never logged.
    draft: String,
    /// The account name of a company network. Never dumped.
    identity: String,
    /// The password shown as typed, not as dots.
    reveal: bool,
    /// The hidden-network row is unfolded.
    hidden_open: bool,
    /// The name typed for a network that does not broadcast.
    name: String,
    /// How that hidden network is locked: 0 open, 1 a password, 2 a company.
    kind: u8,
    /// The Wi-Fi asked on or off, until it is.
    wanted: Option<bool>,
    /// Generated QR code for sharing the currently connected Wi-Fi network.
    qr: Option<(String, yokoso_ui::picture::Picture)>,
}

impl State {
    fn ask(&self, ask: Ask) {
        if let Some(asks) = &self.asks {
            let _ = asks.try_send(ask);
        }
    }

    /// Tells the thread something looks at the Wi-Fi: from then on it says
    /// what changes. The first look starts a scan.
    fn watch(&self) {
        if !self.watching.replace(true) {
            self.ask(Ask::Watch(true));
            self.ask(Ask::Scan);
        }
    }

    fn fold(&mut self, ssid: Option<String>) {
        self.open = ssid;
        self.draft.clear();
        self.identity.clear();
        self.reveal = false;
        self.hidden_open = false;
        self.qr = None;
    }
}

/// What its controls send.
#[derive(Clone, PartialEq)]
pub enum Msg {
    Enable(bool),
    Scan,
    /// A network's row pressed: unfolded, or folded again.
    Row(String),
    /// The password as typed so far.
    Draft(String),
    /// The account name as typed so far.
    Identity(String),
    Reveal,
    Connect(String),
    /// The hidden-network row, unfolded or folded.
    Hidden,
    /// Its name as typed so far.
    Name(String),
    /// Open, a password, or a company network.
    Kind(u8),
    /// Open the captive-portal sign-in page.
    Portal,
    Cancel,
    Disconnect,
    Forget(String),
    Qr(String),
    Vpn(String, bool),
    TailscaleToggle(bool),
}

/// By its name alone: one of them carries a password.
impl std::fmt::Debug for Msg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Msg::Enable(_) => "Enable",
            Msg::Scan => "Scan",
            Msg::Row(_) => "Row",
            Msg::Draft(_) => "Draft",
            Msg::Identity(_) => "Identity",
            Msg::Reveal => "Reveal",
            Msg::Connect(_) => "Connect",
            Msg::Hidden => "Hidden",
            Msg::Name(_) => "Name",
            Msg::Kind(_) => "Kind",
            Msg::Portal => "Portal",
            Msg::Cancel => "Cancel",
            Msg::Disconnect => "Disconnect",
            Msg::Forget(_) => "Forget",
            Msg::Qr(_) => "Qr",
            Msg::Vpn(..) => "Vpn",
            Msg::TailscaleToggle(_) => "TailscaleToggle",
        })
    }
}

/// What its service sends from its thread.
pub enum Heard {
    /// The Wi-Fi as it is now.
    Now(Wifi),
    /// Generated Wi-Fi QR code picture for `ssid`.
    Qr(String, Option<yokoso_ui::picture::Picture>),
}

/// `msg` as an element sends it.
pub fn say(msg: Msg) -> Sent {
    Sent::Control(super::Msg::Wifi(msg))
}

/// The page.
pub fn page() -> Option<Page> {
    Some(Page {
        id: "wifi",
        title: crate::lang::t(crate::lang::Phrase::Wifi),
        view,
        tile: Some(tile),
        dump: |bar| dump(&bar.control.wifi),
    })
}

/// Starts the Wi-Fi's thread.
pub fn start(ui: &mut Ui<Bar>, bar: &mut Bar) {
    let sender = ui.sender();
    bar.control.wifi.asks = Some(nm_wifi::listen(move |wifi| {
        sender
            .send(Message::Control(super::Heard::Wifi(Heard::Now(wifi))))
            .is_ok()
    }));
}

/// Takes in what the thread said. A network asking for its password
/// unfolds its row.
pub fn heard(bar: &mut Bar, _ui: &mut Ui<Bar>, heard: Heard) {
    let state = &mut bar.control.wifi;
    match heard {
        Heard::Now(wifi) => {
            if let Some(trying) = &wifi.trying
                && matches!(trying.step, Step::Password { .. })
                && state.open.as_deref() != Some(trying.ssid.as_str())
            {
                state.fold(Some(trying.ssid.clone()));
            }
            state.wifi = wifi;
        }
        Heard::Qr(ssid, pic) => {
            state.qr = pic.map(|pic| (ssid, pic));
        }
    }
}

/// Does what its controls ask.
pub fn update(bar: &mut Bar, ui: &mut Ui<Bar>, msg: &Msg) {
    let state = &mut bar.control.wifi;
    match msg {
        Msg::Enable(on) => {
            state.wanted = Some(*on);
            state.ask(Ask::Enable(*on));
        }
        Msg::Scan => state.ask(Ask::Scan),
        Msg::Row(ssid) => {
            let open = (state.open.as_ref() != Some(ssid)).then(|| ssid.clone());
            state.fold(open);
        }
        Msg::Draft(text) => state.draft = text.clone(),
        Msg::Identity(text) => state.identity = text.clone(),
        Msg::Reveal => state.reveal = !state.reveal,
        Msg::Connect(ssid) => {
            let password = (!state.draft.is_empty()).then(|| std::mem::take(&mut state.draft));
            let identity = (!state.identity.is_empty()).then(|| std::mem::take(&mut state.identity));
            state.reveal = false;
            // Said at once; the thread says where it got to.
            state.wifi.trying = Some(nm_wifi::Trying {
                ssid: ssid.clone(),
                step: Step::Connecting,
            });
            let hidden = state.hidden_open && state.name == *ssid;
            state.ask(Ask::Connect {
                ssid: ssid.clone(),
                password,
                identity,
                hidden,
            });
        }
        Msg::Hidden => {
            state.hidden_open = !state.hidden_open;
            state.open = None;
            state.draft.clear();
            state.identity.clear();
            state.name.clear();
            state.kind = 0;
            state.reveal = false;
        }
        Msg::Name(text) => state.name = text.clone(),
        Msg::Kind(kind) => {
            state.kind = *kind;
            if *kind == 0 {
                state.draft.clear();
                state.identity.clear();
            } else if *kind == 1 {
                state.identity.clear();
            }
        }
        Msg::Portal => {
            let uri = if state.wifi.portal_uri.is_empty() {
                "http://nmcheck.gnome.org/".to_owned()
            } else {
                state.wifi.portal_uri.clone()
            };
            let _ = std::process::Command::new("xdg-open")
                .arg(uri)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
        }
        Msg::Cancel => {
            state.wifi.trying = None;
            state.ask(Ask::Cancel);
        }
        Msg::Disconnect => {
            state.qr = None;
            state.ask(Ask::Disconnect);
        }
        Msg::Forget(ssid) => {
            state.ask(Ask::Forget(ssid.clone()));
            state.fold(None);
        }
        Msg::Qr(ssid) => {
            if state.qr.as_ref().is_some_and(|(s, _)| s == ssid) {
                state.qr = None;
            } else {
                let secured = state
                    .wifi
                    .points
                    .iter()
                    .find(|p| p.ssid == *ssid)
                    .is_some_and(|p| p.security.secured());
                let ssid = ssid.clone();
                let sender = ui.sender();
                std::thread::spawn(move || {
                    let psk = if secured {
                        std::process::Command::new("nmcli")
                            .args(["-s", "-g", "802-11-wireless-security.psk", "connection", "show", &ssid])
                            .stdin(std::process::Stdio::null())
                            .stderr(std::process::Stdio::null())
                            .output()
                            .ok()
                            .filter(|out| out.status.success())
                            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
                            .filter(|s| !s.is_empty())
                    } else {
                        None
                    };
                    let payload = crate::qr::wifi_payload(&ssid, psk.as_deref());
                    let pic = crate::qr::render(&payload, 176);
                    let _ = sender.send(Message::Control(super::Heard::Wifi(Heard::Qr(ssid, pic))));
                });
            }
        }
        Msg::Vpn(name, on) => state.ask(Ask::Vpn(name.clone(), *on)),
        Msg::TailscaleToggle(up) => {
            let up = *up;
            let sender = ui.sender();
            let _ = std::thread::Builder::new()
                .name("tailscale-toggle".into())
                .spawn(move || {
                    let status = crate::tailscale::toggle(up);
                    let _ = sender.send(Message::Tailscale(status));
                });
        }
    }
}

/// What `yokoso msg control wifi …` asks: the page's own doings by words,
/// answered with the Wi-Fi as it is known now. What was asked shows in a
/// later answer, as it happens.
pub fn answer(bar: &mut Bar, words: &[String]) -> Result<Value, String> {
    let state = &mut bar.control.wifi;
    state.watch();
    let word = |at: usize, usage: &str| words.get(at).cloned().ok_or_else(|| usage.to_owned());
    match words.first().map(String::as_str) {
        None | Some("list") => {}
        Some("scan") => state.ask(Ask::Scan),
        Some("enable") => state.ask(Ask::Enable(true)),
        Some("disable") => state.ask(Ask::Enable(false)),
        Some("connect") => state.ask(Ask::Connect {
            ssid: word(1, "connect <ssid> [password] [identity]")?,
            password: words.get(2).cloned(),
            identity: words.get(3).cloned(),
            hidden: false,
        }),
        Some("hidden") => {
            let ssid = word(1, "hidden <ssid> open|password|enterprise [password] [identity]")?;
            let kind = word(2, "hidden <ssid> open|password|enterprise [password] [identity]")?;
            let (password, identity) = match kind.as_str() {
                "open" => (None, None),
                "password" => (words.get(3).cloned(), None),
                "enterprise" => (words.get(3).cloned(), words.get(4).cloned()),
                other => {
                    return Err(format!(
                        "hidden <ssid> open|password|enterprise [password] [identity], not {other}"
                    ));
                }
            };
            state.ask(Ask::Connect {
                ssid,
                password,
                identity,
                hidden: true,
            });
        }
        Some("cancel") => state.ask(Ask::Cancel),
        Some("disconnect") => state.ask(Ask::Disconnect),
        Some("forget") => state.ask(Ask::Forget(word(1, "forget <ssid>")?)),
        Some("vpn") => {
            let name = word(1, "vpn <name> on|off")?;
            let on = match word(2, "vpn <name> on|off")?.as_str() {
                "on" => true,
                "off" => false,
                other => return Err(format!("vpn <name> on|off, not {other}")),
            };
            state.ask(Ask::Vpn(name, on));
        }
        Some(other) => {
            return Err(format!(
                "list, scan, enable, disable, connect <ssid> [password] [identity], hidden <ssid> open|password|enterprise [password] [identity], cancel, disconnect, forget <ssid> or vpn <name> on|off, not {other}"
            ));
        }
    }
    Ok(dump(state))
}

/// What the dump says of it. A password typed is told by its length alone.
fn dump(state: &State) -> Value {
    let wifi = &state.wifi;
    json!({
        "known": wifi.known,
        "device": wifi.device,
        "enabled": wifi.enabled,
        "hardware": wifi.hardware,
        "networks": wifi.points.iter().map(|point| json!({
            "ssid": point.ssid,
            "strength": point.strength,
            "security": point.security.name(),
            "saved": point.saved,
            "active": point.active,
        })).collect::<Vec<_>>(),
        "vpns": wifi.vpns.iter().map(|vpn| json!({
            "name": vpn.name,
            "up": vpn.up,
            "connecting": vpn.connecting,
        })).collect::<Vec<_>>(),
        "trying": wifi.trying.as_ref().map(|trying| json!({
            "ssid": trying.ssid,
            "step": match &trying.step {
                Step::Connecting => "connecting",
                Step::Password { wrong: false, .. } => "password",
                Step::Password { wrong: true, .. } => "wrong-password",
                Step::Failed(_) => "failed",
            },
            "why": match &trying.step {
                Step::Failed(why) => Some(*why),
                Step::Password { wrong: true, .. } => Some(t(Phrase::WrongPassword)),
                _ => None,
            },
        })),
        "portal": wifi.portal,
        "open": state.open,
        "typed": state.draft.chars().count(),
        "named": state.identity.chars().count(),
        "reveal": state.reveal,
        "hidden": state.hidden_open,
        "hidden_ssid": state.name,
        "watching": state.watching.get(),
    })
}

/// Whether the Wi-Fi is on, by the network's status where it is known: it
/// is read whether or not this page was ever looked at.
fn enabled(bar: &Bar) -> bool {
    match &bar.net {
        nm::Net::Up(network) => network.wireless,
        nm::Net::Unknown => bar.control.wifi.wifi.enabled,
    }
}

/// Its tile: on with the Wi-Fi, the network it is on under its name; a
/// press turns the Wi-Fi on or off.
fn tile(bar: &Bar) -> Tile {
    let on = enabled(bar);
    let line = match &bar.net {
        nm::Net::Up(network) if !on || network.airplane => t(Phrase::Off).to_owned(),
        nm::Net::Up(network) => match &network.link {
            nm::Link::Wifi { ssid, .. } => ssid.clone(),
            _ if network.connecting.is_some() => t(Phrase::Connecting).to_owned(),
            _ => "On".to_owned(),
        },
        nm::Net::Unknown => t(Phrase::NotAvailable).to_owned(),
    };
    Tile {
        on,
        pending: bar.control.wifi.wanted.is_some_and(|wanted| wanted != on),
        line,
        press: matches!(bar.net, nm::Net::Up(_)).then(|| say(Msg::Enable(!on))),
    }
}

/// What a network's row unfolds to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fold {
    /// On its way: a way to give up.
    Connecting,
    /// A password to type, and Connect.
    Password,
    /// The one it is on: Disconnect, Forget.
    Active,
    /// Known: Connect, Forget.
    Saved,
    /// Open to all: Connect.
    Open,
    /// One that can't be joined from here yet.
    Unsupported,
}

fn fold(point: &Point, wifi: &Wifi) -> Fold {
    let step = wifi
        .trying
        .as_ref()
        .filter(|trying| trying.ssid == point.ssid)
        .map(|trying| &trying.step);
    match step {
        Some(Step::Connecting) => Fold::Connecting,
        Some(Step::Password { .. }) => Fold::Password,
        _ if point.active => Fold::Active,
        _ if point.saved => Fold::Saved,
        _ if !point.security.supported() => Fold::Unsupported,
        _ if point.security.secured() => Fold::Password,
        _ => Fold::Open,
    }
}

/// How many rows a network takes: its own, and what it unfolds to.
fn rows(point: &Point, state: &State) -> f32 {
    if state.open.as_deref() != Some(point.ssid.as_str()) {
        return 1.0;
    }
    match fold(point, &state.wifi) {
        Fold::Password
            if point.security == nm_wifi::Security::Enterprise
                || state.wifi.trying.as_ref().is_some_and(|trying| {
                    trying.ssid == point.ssid && matches!(trying.step, Step::Password { named: true, .. })
                }) =>
        {
            4.0
        }
        Fold::Password => 3.0,
        _ => 2.0,
    }
}

/// What the page says in place of the networks, where there are none to
/// show.
fn note(bar: &Bar) -> Option<&'static str> {
    let wifi = &bar.control.wifi.wifi;
    if bar.airplane {
        Some(t(Phrase::AirplaneOn))
    } else if !wifi.known {
        Some(t(Phrase::WaitingForNetworkManager))
    } else if !wifi.device {
        Some("No Wi-Fi device")
    } else if !wifi.hardware {
        Some(t(Phrase::TurnedOffBySwitch))
    } else if !enabled(bar) {
        Some("Wi-Fi is off")
    } else if wifi.points.is_empty() {
        Some(t(Phrase::NoNetworks))
    } else {
        None
    }
}

/// How tall the networks are, all of them, and as much of that as shows.
fn networks_height(state: &State) -> (f32, f32) {
    let all: f32 = state.wifi.points.iter().map(|point| rows(point, state)).sum::<f32>() * ROW;
    (all, all.min(SHOWN * ROW))
}

fn view(bar: &Bar) -> El<Sent> {
    let state = &bar.control.wifi;
    state.watch();
    let faint = Ink::Own(bar.theme.colors.on_surface.alpha(0.6));
    let dim = Ink::Own(bar.theme.colors.on_surface.alpha(0.3));
    let on = enabled(bar);
    let head = El::row(
        8.0,
        vec![
            El::text(t(Phrase::Wifi), Type::Body)
                .weight(600.0)
                .width(Size::Fill(1.0))
                .key("wifi:title"),
            El::button(t(Phrase::Scan), ButtonStyle::Text, on.then(|| say(Msg::Scan))).key("wifi:scan"),
            El::toggle(
                on,
                state.wanted.is_some_and(|wanted| wanted != on),
                Some(say(Msg::Enable(!on))),
            )
            .key("wifi:switch"),
        ],
    )
    .align(Align::Center)
    .width(Size::Fill(1.0))
    .height(Size::Fixed(ROW));
    let mut all = vec![head];
    if state.wifi.portal && on {
        all.push(
            El::row(
                8.0,
                vec![
                    El::text(t(Phrase::ThisNetworkWantsSignIn), Type::Body)
                        .ellipsis()
                        .width(Size::Fill(1.0)),
                    El::button(t(Phrase::SignIn), ButtonStyle::Filled, Some(say(Msg::Portal))).key("wifi:portal"),
                ],
            )
            .align(Align::Center)
            .padding(Edges::xy(8.0, 0.0))
            .width(Size::Fill(1.0))
            .height(Size::Fixed(ROW)),
        );
    }
    match note(bar) {
        Some(words) => all.push(
            El::row(0.0, vec![El::text(words, Type::Body).ink(faint).key("wifi:note")])
                .align(Align::Center)
                .width(Size::Fill(1.0))
                .height(Size::Fixed(ROW)),
        ),
        None => {
            let mut networks = Vec::new();
            for point in &state.wifi.points {
                networks.push(point_row(point, state, faint, dim));
                if state.open.as_deref() == Some(point.ssid.as_str()) {
                    networks.extend(unfolded(point, state, faint));
                }
            }
            let (whole, shown) = networks_height(state);
            let list = El::column(0.0, networks).width(Size::Fill(1.0));
            all.push(if whole > shown {
                El::scroll(list).height(Size::Fixed(shown)).key("wifi:networks")
            } else {
                list.height(Size::Fixed(shown)).key("wifi:networks")
            });
        }
    }
    if on && state.wifi.known && state.wifi.device && state.wifi.hardware && !bar.airplane {
        all.extend(hidden_rows(state));
    }
    if let Some((ssid, pic)) = &state.qr {
        all.push(
            El::column(
                6.0,
                vec![
                    El::picture(pic.clone())
                        .width(Size::Fixed(176.0))
                        .height(Size::Fixed(176.0))
                        .key("wifi:qr"),
                    El::text(format!("Scan to join {ssid}"), Type::Small).ink(faint),
                ],
            )
            .align(Align::Center)
            .width(Size::Fill(1.0))
            .padding(Edges::xy(0.0, 8.0)),
        );
    }
    if !state.wifi.vpns.is_empty() {
        all.push(
            El::row(
                0.0,
                vec![El::text(t(Phrase::Vpn), Type::Label).ink(faint).key("wifi:vpn-label")],
            )
            .align(Align::End)
            .width(Size::Fill(1.0))
            .height(Size::Fixed(LABEL)),
        );
        all.extend(state.wifi.vpns.iter().map(|vpn| vpn_row(vpn, faint)));
    }
    if bar.config.bar.network.tailscale && bar.tailscale.available {
        let up = bar.tailscale.backend.is_running();
        let summary = bar.tailscale.summary();
        let name = if bar.tailscale.tailnet.is_empty() {
            t(Phrase::Tailscale).to_owned()
        } else {
            format!("Tailscale \u{b7} {}", bar.tailscale.tailnet)
        };
        all.push(
            El::row(
                0.0,
                vec![
                    El::text(t(Phrase::Tailscale), Type::Label)
                        .ink(faint)
                        .key("wifi:ts-label"),
                ],
            )
            .align(Align::End)
            .width(Size::Fill(1.0))
            .height(Size::Fixed(LABEL)),
        );
        all.push(
            El::row(
                10.0,
                vec![
                    El::icon("shield").ink(if up { Ink::Primary } else { faint }),
                    El::column(
                        2.0,
                        vec![
                            El::text(name, Type::Body).ellipsis().width(Size::Fill(1.0)),
                            El::text(summary, Type::Small)
                                .ink(faint)
                                .ellipsis()
                                .width(Size::Fill(1.0)),
                        ],
                    )
                    .width(Size::Fill(1.0)),
                    El::toggle(up, false, Some(say(Msg::TailscaleToggle(!up)))).key("wifi:ts-toggle"),
                ],
            )
            .align(Align::Center)
            .padding(Edges::xy(8.0, 4.0))
            .width(Size::Fill(1.0))
            .key("wifi:ts-row"),
        );
    }
    El::column(0.0, all).padding(Edges::all(PAD)).width(Size::Fill(1.0))
}

/// The hidden-network row, and what it unfolds to: a name, how it is
/// locked, and Connect.
fn hidden_rows(state: &State) -> Vec<El<Sent>> {
    let line = |parts: Vec<El<Sent>>| {
        El::row(8.0, parts)
            .align(Align::Center)
            .padding(Edges::xy(8.0, 0.0))
            .width(Size::Fill(1.0))
            .height(Size::Fixed(ROW))
    };
    let mut lines = vec![
        El::press(
            10.0,
            vec![
                El::icon("wifi-off"),
                El::text(t(Phrase::HiddenNetwork), Type::Body).width(Size::Fill(1.0)),
            ],
            Some(say(Msg::Hidden)),
        )
        .selected(state.hidden_open)
        .align(Align::Center)
        .key("wifi:hidden")
        .padding(Edges::xy(8.0, 0.0))
        .width(Size::Fill(1.0))
        .height(Size::Fixed(ROW)),
    ];
    if !state.hidden_open {
        return lines;
    }
    lines.push(line(vec![
        El::field(
            state.name.clone(),
            t(Phrase::NetworkName),
            Some(|text: String| say(Msg::Name(text))),
        )
        .key("wifi:hidden-name")
        .width(Size::Fill(1.0)),
    ]));
    let pick = |label: &str, kind: u8| {
        El::button(
            label,
            if state.kind == kind {
                ButtonStyle::Filled
            } else {
                ButtonStyle::Text
            },
            Some(say(Msg::Kind(kind))),
        )
        .key(("wifi:kind", label))
    };
    lines.push(line(vec![
        pick(t(Phrase::Open), 0),
        pick(t(Phrase::Password), 1),
        pick(t(Phrase::Company), 2),
    ]));
    if state.kind == 2 {
        lines.push(line(vec![
            El::field(
                state.identity.clone(),
                t(Phrase::Account),
                Some(|text: String| say(Msg::Identity(text))),
            )
            .key("wifi:hidden-identity")
            .width(Size::Fill(1.0)),
        ]));
    }
    if state.kind != 0 {
        let mut field = El::field(
            state.draft.clone(),
            t(Phrase::Password),
            Some(|text: String| say(Msg::Draft(text))),
        )
        .key("wifi:hidden-password")
        .width(Size::Fill(1.0));
        if !state.reveal {
            field = field.password();
        }
        lines.push(line(vec![
            field,
            El::button(
                if state.reveal { t(Phrase::Hide) } else { t(Phrase::Show) },
                ButtonStyle::Text,
                Some(say(Msg::Reveal)),
            )
            .key("wifi:hidden-reveal"),
        ]));
    }
    let ready = !state.name.trim().is_empty()
        && match state.kind {
            0 => true,
            1 => state.draft.chars().count() >= SHORTEST,
            _ => !state.identity.trim().is_empty() && !state.draft.is_empty(),
        };
    lines.push(line(vec![
        El::spacer().width(Size::Fill(1.0)),
        El::button(
            t(Phrase::Connect),
            ButtonStyle::Filled,
            ready.then(|| say(Msg::Connect(state.name.clone()))),
        )
        .key("wifi:hidden-connect"),
    ]));
    lines
}

/// A network's row: its strength in arcs, lighting in turn while it is
/// tried, its name, where a try at it is, a lock if it wants a password and
/// a check on the one the Wi-Fi is on.
fn point_row(point: &Point, state: &State, faint: Ink, dim: Ink) -> El<Sent> {
    let step = state
        .wifi
        .trying
        .as_ref()
        .filter(|trying| trying.ssid == point.ssid)
        .map(|trying| &trying.step);
    let arcs = if step == Some(&Step::Connecting) {
        El::icons_in_turn(&["wifi-0", "wifi-1", "wifi-2", "wifi"], 0.3)
    } else {
        El::icon(network::level(point.strength))
    };
    let mut parts = vec![
        El::stack(vec![El::icon("wifi").ink(dim), arcs]),
        El::text(point.ssid.clone(), Type::Body)
            .ellipsis()
            .width(Size::Fill(1.0)),
    ];
    match step {
        Some(Step::Connecting) => parts.push(El::text(t(Phrase::Connecting), Type::Small).ink(faint)),
        Some(Step::Failed(why)) => parts.push(El::text(*why, Type::Small).ink(Ink::Error)),
        Some(Step::Password { wrong: true, .. }) => {
            parts.push(El::text(t(Phrase::WrongPassword), Type::Small).ink(Ink::Error));
        }
        Some(Step::Password { wrong: false, .. }) | None => {}
    }
    if point.security.secured() {
        parts.push(El::icon("padlock").ink(faint));
    }
    if point.active {
        parts.push(El::icon("check").ink(Ink::Primary));
    }
    El::press(10.0, parts, Some(say(Msg::Row(point.ssid.clone()))))
        .selected(state.open.as_deref() == Some(point.ssid.as_str()))
        .align(Align::Center)
        .key(("wifi:row", point.ssid.as_str()))
        .padding(Edges::xy(8.0, 0.0))
        .width(Size::Fill(1.0))
        .height(Size::Fixed(ROW))
}

/// What a network's row unfolds to: a row of what can be done with it,
/// under a password to type where it wants one.
fn unfolded(point: &Point, state: &State, faint: Ink) -> Vec<El<Sent>> {
    let ssid = &point.ssid;
    let button = |label: &str, style, msg: Option<Msg>| {
        El::button(label, style, msg.map(say)).key(("wifi:do", label.to_owned(), ssid.as_str()))
    };
    let forget = || button(t(Phrase::Forget), ButtonStyle::Text, Some(Msg::Forget(ssid.clone())));
    let connect = |ready: bool| {
        button(
            t(Phrase::Connect),
            ButtonStyle::Filled,
            ready.then(|| Msg::Connect(ssid.clone())),
        )
    };
    let words = |text: &str| El::text(text, Type::Label).ink(faint).width(Size::Fill(1.0));
    let line = |parts: Vec<El<Sent>>| {
        El::row(8.0, parts)
            .align(Align::Center)
            .padding(Edges::xy(8.0, 0.0))
            .width(Size::Fill(1.0))
            .height(Size::Fixed(ROW))
    };
    let mut lines = Vec::new();
    let actions = match fold(point, &state.wifi) {
        Fold::Connecting => vec![
            words(t(Phrase::Connecting)),
            button(t(Phrase::Cancel), ButtonStyle::Text, Some(Msg::Cancel)),
        ],
        Fold::Password => {
            let wrong = state.wifi.trying.as_ref().is_some_and(|trying| {
                trying.ssid == *ssid && matches!(trying.step, Step::Password { wrong: true, .. })
            });
            let named = point.security == nm_wifi::Security::Enterprise
                || state.wifi.trying.as_ref().is_some_and(|trying| {
                    trying.ssid == *ssid && matches!(trying.step, Step::Password { named: true, .. })
                });
            if named {
                lines.push(line(vec![
                    El::field(
                        state.identity.clone(),
                        t(Phrase::Account),
                        Some(|text: String| say(Msg::Identity(text))),
                    )
                    .key("wifi:identity")
                    .width(Size::Fill(1.0)),
                ]));
            }
            let submit = ssid.clone();
            let mut field = El::field(
                state.draft.clone(),
                t(Phrase::Password),
                Some(|text: String| say(Msg::Draft(text))),
            )
            .invalid(wrong && state.draft.is_empty())
            .on_submit(say(Msg::Connect(submit)))
            .key("wifi:password")
            .width(Size::Fill(1.0));
            if !state.reveal {
                field = field.password();
            }
            lines.push(line(vec![
                field,
                button(
                    if state.reveal { t(Phrase::Hide) } else { t(Phrase::Show) },
                    ButtonStyle::Text,
                    Some(Msg::Reveal),
                ),
            ]));
            let ready = if named {
                !state.identity.trim().is_empty() && !state.draft.is_empty()
            } else {
                state.draft.chars().count() >= SHORTEST
            };
            let mut actions = vec![El::spacer().width(Size::Fill(1.0))];
            if point.saved {
                actions.push(forget());
            }
            actions.push(connect(ready));
            actions
        }
        Fold::Active => vec![
            button(
                if state.qr.as_ref().is_some_and(|(s, _)| s == ssid) {
                    "Hide QR"
                } else {
                    "QR"
                },
                ButtonStyle::Text,
                Some(Msg::Qr(ssid.clone())),
            ),
            El::spacer().width(Size::Fill(1.0)),
            forget(),
            button(t(Phrase::Disconnect), ButtonStyle::Tonal, Some(Msg::Disconnect)),
        ],
        Fold::Saved => vec![El::spacer().width(Size::Fill(1.0)), forget(), connect(true)],
        Fold::Open => vec![words(t(Phrase::OpenToAll)), connect(true)],
        Fold::Unsupported => vec![words(t(Phrase::NotSupportedYet))],
    };
    lines.push(line(actions));
    lines
}

/// A VPN's row: its name and its switch.
fn vpn_row(vpn: &Vpn, faint: Ink) -> El<Sent> {
    El::row(
        10.0,
        vec![
            El::icon("shield").ink(if vpn.up { Ink::Primary } else { faint }),
            El::text(vpn.name.clone(), Type::Body).ellipsis().width(Size::Fill(1.0)),
            El::toggle(vpn.up, vpn.connecting, Some(say(Msg::Vpn(vpn.name.clone(), !vpn.up))))
                .key(("wifi:vpn", vpn.name.as_str())),
        ],
    )
    .align(Align::Center)
    .padding(Edges::xy(8.0, 0.0))
    .width(Size::Fill(1.0))
    .height(Size::Fixed(ROW))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nm_wifi::{Security, Trying};

    fn point(ssid: &str, security: Security, saved: bool, active: bool) -> Point {
        Point {
            ssid: ssid.into(),
            strength: 60,
            security,
            saved,
            active,
            path: "/".into(),
        }
    }

    #[test]
    fn a_row_unfolds_to_what_its_network_can_do() {
        let mut wifi = Wifi::default();
        assert_eq!(fold(&point("a", Security::Open, false, false), &wifi), Fold::Open);
        assert_eq!(
            fold(&point("a", Security::Personal, false, false), &wifi),
            Fold::Password
        );
        assert_eq!(fold(&point("a", Security::Personal, true, false), &wifi), Fold::Saved);
        assert_eq!(fold(&point("a", Security::Personal, true, true), &wifi), Fold::Active);
        assert_eq!(
            fold(&point("a", Security::Enterprise, false, false), &wifi),
            Fold::Password
        );
        // A saved one of a kind not joined from here is still NetworkManager's to bring up.
        assert_eq!(fold(&point("a", Security::Enterprise, true, false), &wifi), Fold::Saved);
        wifi.trying = Some(Trying {
            ssid: "a".into(),
            step: Step::Password {
                wrong: true,
                named: false,
            },
        });
        // A saved one whose password was turned down asks for it again; the others stay as they were.
        assert_eq!(
            fold(&point("a", Security::Personal, true, false), &wifi),
            Fold::Password
        );
        assert_eq!(fold(&point("b", Security::Personal, true, false), &wifi), Fold::Saved);
        wifi.trying = Some(Trying {
            ssid: "a".into(),
            step: Step::Connecting,
        });
        assert_eq!(
            fold(&point("a", Security::Personal, true, false), &wifi),
            Fold::Connecting
        );
    }

    #[test]
    fn the_dump_tells_a_password_by_its_length_alone() {
        let state = State {
            draft: "hunter2hunter2".into(),
            open: Some("Home".into()),
            ..State::default()
        };
        let said = dump(&state).to_string();
        assert!(!said.contains("hunter2"), "{said}");
        assert!(said.contains("\"typed\":14"), "{said}");
        assert_eq!(format!("{:?}", Msg::Draft("hunter2hunter2".into())), "Draft");
    }

    #[test]
    fn an_unfolded_row_is_as_tall_as_what_it_shows() {
        let mut state = State::default();
        let home = point("Home", Security::Personal, false, false);
        assert_eq!(rows(&home, &state), 1.0);
        state.open = Some("Home".into());
        // Its row, the password, and Connect under it.
        assert_eq!(rows(&home, &state), 3.0);
        state.open = Some("Office".into());
        // A company network adds the account name above the password.
        assert_eq!(rows(&point("Office", Security::Enterprise, false, false), &state), 4.0);
        state.open = Some("Home".into());
        assert_eq!(rows(&point("Home", Security::Open, false, false), &state), 2.0);
        assert_eq!(rows(&point("Cafe", Security::Open, false, false), &state), 1.0);
    }
}
