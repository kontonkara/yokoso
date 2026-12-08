//! The network: Wi-Fi by its strength, a wire, or nothing; a shield while a
//! VPN is up; arcs lighting in turn while a connection comes up; a plane in
//! airplane mode. Its name, strength and address in words on resting.

use yokoso_ui::{
    el::{Edges, El, Ink, Size, Type},
    theme::Theme,
};

use super::Msg;
use crate::nm::{Link, Net, Network, is_vpn};

/// The Wi-Fi icon for `strength` percent: more arcs, more signal.
pub fn level(strength: u8) -> &'static str {
    match strength {
        67.. => "wifi",
        34.. => "wifi-2",
        1.. => "wifi-1",
        0 => "wifi-0",
    }
}

/// The VPNs that are up, by name: what NetworkManager calls one, WireGuard,
/// and the connections the config names.
pub fn vpns(network: &Network, named: &[String]) -> Vec<String> {
    network
        .up
        .iter()
        .filter(|(name, kind, vpn)| is_vpn(kind, *vpn, name, named))
        .map(|(name, _, _)| name.clone())
        .collect()
}

/// The network as it shows, `airplane` beside it: every radio blocked, as
/// the system has it, is airplane mode whatever NetworkManager says.
pub fn flying(net: &Net, airplane: bool) -> Net {
    match net {
        Net::Up(network) if airplane => Net::Up(Network {
            airplane: true,
            ..network.clone()
        }),
        other => other.clone(),
    }
}

/// Short connection name shown beside the icon when `bar.network.label` is on.
pub fn short_label(net: &Net) -> Option<String> {
    let Net::Up(network) = net else {
        return None;
    };
    if network.airplane {
        return None;
    }
    let raw = match &network.link {
        Link::Wifi { ssid, .. } if !ssid.is_empty() => ssid.as_str(),
        Link::Wired => "Wired",
        Link::Other(_) if !network.name.is_empty() => network.name.as_str(),
        _ => return None,
    };
    if raw.chars().count() <= 18 {
        Some(raw.to_owned())
    } else {
        let kept: String = raw.chars().take(17).collect();
        Some(format!("{}\u{2026}", kept.trim_end()))
    }
}

/// What of the network shows, its words on resting aside: the icon, whether
/// a VPN is up, and its short label when enabled. A change to the rest, as
/// the strength from one percent to the next, draws nothing.
pub fn looks(net: &Net, named: &[String], show_label: bool) -> (&'static str, bool, Option<String>) {
    let icon = match net {
        Net::Unknown => "unknown",
        Net::Up(network) if network.airplane => "airplane",
        Net::Up(network) => match &network.link {
            Link::Wifi { strength, .. } => level(*strength),
            Link::Wired | Link::Other(_) => "ethernet",
            Link::None if network.connecting.is_some() => "connecting",
            Link::None => "wifi-off",
        },
    };
    let vpn = matches!(net, Net::Up(network) if !vpns(network, named).is_empty());
    let label = show_label.then(|| short_label(net)).flatten();
    (icon, vpn, label)
}

/// What it says on resting.
pub fn about(net: &Net, named: &[String], tailscale: Option<&crate::tailscale::Status>) -> String {
    let Net::Up(network) = net else {
        return "No word from NetworkManager".into();
    };
    let address = network
        .address
        .as_ref()
        .map(|a| format!(" \u{b7} {a}"))
        .unwrap_or_default();
    let mut said = match &network.link {
        _ if network.airplane => "Airplane mode".to_owned(),
        Link::Wifi { ssid, strength } => format!("{ssid} \u{b7} {strength}%{address}"),
        Link::Wired => format!("Wired: {}{address}", network.name),
        Link::Other(_) => format!("{}{address}", network.name),
        Link::None => match &network.connecting {
            Some(name) => format!("Connecting to {name}"),
            None if !network.wireless => "Wi-Fi is off".into(),
            None => "Not connected".into(),
        },
    };
    let up = vpns(network, named);
    if !up.is_empty() {
        said.push_str(&format!(" \u{b7} VPN: {}", up.join(", ")));
    }
    if let Some(note) = tailscale.and_then(crate::tailscale::Status::tooltip_note) {
        said.push_str(&format!(" \u{b7} {note}"));
    }
    said
}

/// The part: always there, as no network is worth seeing too.
pub fn view(
    net: &Net,
    named: &[String],
    show_label: bool,
    tailscale: Option<&crate::tailscale::Status>,
    theme: &Theme,
    pad: Edges,
    on_click: Option<Msg>,
) -> El<Msg> {
    let faint = Ink::Own(theme.colors.on_surface.alpha(0.3));
    let mut parts = match net {
        Net::Unknown => vec![El::icon("wifi-off").ink(faint)],
        Net::Up(network) if network.airplane => vec![El::icon("airplane")],
        Net::Up(network) => match &network.link {
            Link::Wifi { strength, .. } => {
                vec![El::stack(vec![El::icon("wifi").ink(faint), El::icon(level(*strength))])]
            }
            Link::Wired | Link::Other(_) => vec![El::icon("ethernet")],
            // On its way up: the arcs light one after another, as a radio
            // looking for its network.
            Link::None if network.connecting.is_some() => vec![El::stack(vec![
                El::icon("wifi").ink(faint),
                El::icons_in_turn(&["wifi-0", "wifi-1", "wifi-2", "wifi"], 0.3),
            ])],
            Link::None => vec![El::icon("wifi-off")],
        },
    };
    let vpn_active = matches!(net, Net::Up(network) if !vpns(network, named).is_empty())
        || tailscale.is_some_and(|ts| ts.available && ts.backend.is_running());
    if vpn_active {
        parts.push(El::icon("shield").ink(Ink::Primary));
    }
    let label = show_label.then(|| short_label(net)).flatten();
    let gap = if let Some(text) = label {
        parts.push(El::text(text, Type::Body).ink(Ink::OnSurface));
        4.0
    } else {
        2.0
    };
    El::press(gap, parts, on_click)
        .key("network")
        .padding(pad)
        .height(Size::Fill(1.0))
        .tooltip(about(net, named, tailscale))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wifi(strength: u8) -> Network {
        Network {
            link: Link::Wifi {
                ssid: "HomeWiFi5G".into(),
                strength,
            },
            name: "HomeWiFi5G".into(),
            address: Some("192.168.1.5".into()),
            wireless: true,
            up: vec![
                ("HomeWiFi5G".into(), "802-11-wireless".into(), false),
                ("relay".into(), "tun".into(), false),
                ("myvpn".into(), "tun".into(), false),
            ],
            ..Network::default()
        }
    }

    #[test]
    fn every_radio_blocked_is_airplane_mode() {
        let flying = |net: &Net, airplane| matches!(flying(net, airplane), Net::Up(n) if n.airplane);
        assert!(flying(&Net::Up(Network::default()), true));
        assert!(flying(&Net::Up(wifi(70)), true));
        assert!(!flying(&Net::Up(Network::default()), false), "Wi-Fi off alone");
    }

    #[test]
    fn wifi_shows_its_strength_in_arcs() {
        assert_eq!(level(90), "wifi");
        assert_eq!(level(50), "wifi-2");
        assert_eq!(level(10), "wifi-1");
        assert_eq!(level(0), "wifi-0");
    }

    #[test]
    fn it_says_where_it_is_connected_and_which_vpn_is_up() {
        let named = vec!["myvpn".to_owned()];
        assert_eq!(
            about(&Net::Up(wifi(72)), &named, None),
            "HomeWiFi5G \u{b7} 72% \u{b7} 192.168.1.5 \u{b7} VPN: myvpn"
        );
        assert_eq!(
            about(&Net::Up(wifi(72)), &[], None),
            "HomeWiFi5G \u{b7} 72% \u{b7} 192.168.1.5"
        );
        let connecting = Network {
            connecting: Some("Cafe".into()),
            wireless: true,
            ..Network::default()
        };
        assert_eq!(about(&Net::Up(connecting), &[], None), "Connecting to Cafe");
        let off = Network::default();
        assert_eq!(about(&Net::Up(off), &[], None), "Wi-Fi is off");
        let airplane = Network {
            airplane: true,
            ..Network::default()
        };
        assert_eq!(about(&Net::Up(airplane), &[], None), "Airplane mode");
        assert_eq!(about(&Net::Unknown, &[], None), "No word from NetworkManager");
    }
}
