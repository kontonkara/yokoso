//! A connection's settings, as NetworkManager passes them: sections of named
//! values. What is secret in them is kept apart, as the manager keeps it,
//! and given only to who asks for secrets.

use std::collections::HashMap;

use zbus::{OwnedVariant, Variant};

use crate::names::{Fault, secret};

pub type Section = HashMap<String, OwnedVariant>;
pub type Settings = HashMap<String, Section>;

pub const CONNECTION: &str = "connection";
pub const WIFI: &str = "802-11-wireless";
pub const SECURITY: &str = "802-11-wireless-security";
pub const ENTERPRISE: &str = "802-1x";
pub const VPN: &str = "vpn";
pub const WIREGUARD: &str = "wireguard";

/// The keys that hold secrets, by section.
const SECRETS: [(&str, &[&str]); 4] = [
    (
        SECURITY,
        &["psk", "wep-key0", "wep-key1", "wep-key2", "wep-key3", "leap-password"],
    ),
    (
        ENTERPRISE,
        &["password", "private-key-password", "phase2-private-key-password", "pin"],
    ),
    (VPN, &["secrets"]),
    (WIREGUARD, &["private-key"]),
];

/// A value as the bus carries it.
pub fn own<'a>(value: impl Into<Variant<'a>>) -> OwnedVariant {
    value.into().try_into_owned().expect("a value with no file in it")
}

pub fn text(settings: &Settings, section: &str, key: &str) -> Option<String> {
    let value = settings.get(section)?.get(key)?;
    <&str>::try_from(value).ok().map(str::to_owned)
}

pub fn bytes(settings: &Settings, section: &str, key: &str) -> Option<Vec<u8>> {
    let value = settings.get(section)?.get(key)?;
    Vec::<u8>::try_from(value.clone()).ok()
}

pub fn flag(settings: &Settings, section: &str, key: &str) -> Option<bool> {
    bool::try_from(settings.get(section)?.get(key)?).ok()
}

pub fn number(settings: &Settings, section: &str, key: &str) -> Option<u64> {
    let value = settings.get(section)?.get(key)?;
    u64::try_from(value)
        .ok()
        .or_else(|| u32::try_from(value).ok().map(u64::from))
}

pub fn put<'a>(settings: &mut Settings, section: &str, key: &str, value: impl Into<Variant<'a>>) {
    settings
        .entry(section.to_owned())
        .or_default()
        .insert(key.to_owned(), own(value));
}

/// Takes the secrets out of `settings` and returns them: what is left is
/// what anyone may read.
pub fn part(settings: &mut Settings) -> Settings {
    let mut secrets = Settings::new();
    for (section, keys) in SECRETS {
        let Some(values) = settings.get_mut(section) else {
            continue;
        };
        for key in keys {
            if let Some(value) = values.remove(*key) {
                secrets
                    .entry(section.to_owned())
                    .or_default()
                    .insert((*key).to_owned(), value);
            }
        }
    }
    secrets
}

/// The secret a connection cannot come up without: its section and key.
pub fn needed(settings: &Settings) -> Option<(&'static str, &'static str)> {
    let (section, key) = match text(settings, SECURITY, "key-mgmt")?.as_str() {
        "wpa-psk" | "sae" => (SECURITY, "psk"),
        "wpa-eap" | "wpa-eap-suite-b-192" | "ieee8021x" => (ENTERPRISE, "password"),
        // A key that never changes: WEP.
        "none" => (SECURITY, "wep-key0"),
        _ => return None,
    };
    (kept(settings, section, key) & secret::NOT_REQUIRED == 0).then_some((section, key))
}

/// How the secret `key` is kept: the flags beside it, none where unsaid.
pub fn kept(settings: &Settings, section: &str, key: &str) -> u32 {
    number(settings, section, &format!("{key}-flags")).unwrap_or(0) as u32
}

/// A passphrase as WPA takes one: eight to sixty-three characters, or the
/// key itself, sixty-four hex digits.
pub fn psk_fits(psk: &str) -> bool {
    (8..=63).contains(&psk.len()) || (psk.len() == 64 && psk.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

fn invalid(kind: &str, what: &str, why: &str) -> Fault {
    Fault::new(&format!("Settings.Connection.{kind}"), format!("{what}: {why}"))
}

/// Whether `settings`, with their `secrets`, make a connection the manager
/// would keep.
pub fn check(settings: &Settings, secrets: &Settings) -> Result<(), Fault> {
    if !settings.contains_key(CONNECTION) {
        return Err(invalid("MissingSetting", CONNECTION, "setting is missing"));
    }
    for key in ["id", "type"] {
        if text(settings, CONNECTION, key).is_none_or(|value| value.is_empty()) {
            return Err(invalid(
                "MissingProperty",
                &format!("connection.{key}"),
                "property is missing",
            ));
        }
    }
    let kind = text(settings, CONNECTION, "type").unwrap_or_default();
    if kind == WIFI {
        match bytes(settings, WIFI, "ssid") {
            None => {
                return Err(invalid(
                    "MissingProperty",
                    "802-11-wireless.ssid",
                    "property is missing",
                ));
            }
            Some(ssid) if ssid.is_empty() || ssid.len() > 32 => {
                return Err(invalid(
                    "InvalidProperty",
                    "802-11-wireless.ssid",
                    "SSID length is out of range <1-32> bytes",
                ));
            }
            Some(_) => {}
        }
    } else if kind == VPN && !settings.contains_key(VPN) {
        return Err(invalid("MissingSetting", VPN, "setting is missing"));
    }
    if settings.contains_key(SECURITY) && text(settings, SECURITY, "key-mgmt").is_none() {
        return Err(invalid(
            "MissingProperty",
            "802-11-wireless-security.key-mgmt",
            "property is missing",
        ));
    }
    if let Some(psk) = text(secrets, SECURITY, "psk")
        && text(settings, SECURITY, "key-mgmt").as_deref() == Some("wpa-psk")
        && !psk_fits(&psk)
    {
        return Err(invalid(
            "InvalidProperty",
            "802-11-wireless-security.psk",
            "property is invalid",
        ));
    }
    Ok(())
}

/// The settings of a Wi-Fi network called `ssid`, protected by a passphrase
/// where `protected`.
#[cfg(test)]
pub fn wifi(ssid: &str, protected: bool) -> Settings {
    let mut settings = Settings::new();
    put(&mut settings, CONNECTION, "id", ssid);
    put(&mut settings, CONNECTION, "type", WIFI);
    put(&mut settings, WIFI, "ssid", ssid.as_bytes().to_vec());
    if protected {
        put(&mut settings, SECURITY, "key-mgmt", "wpa-psk");
    }
    settings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_come_back_as_they_went_in() {
        let mut settings = wifi("zyxw Cafe", true);
        put(&mut settings, CONNECTION, "autoconnect", false);
        put(&mut settings, CONNECTION, "timestamp", 1700000000u64);
        assert_eq!(text(&settings, CONNECTION, "id").as_deref(), Some("zyxw Cafe"));
        assert_eq!(bytes(&settings, WIFI, "ssid").as_deref(), Some(&b"zyxw Cafe"[..]));
        assert_eq!(flag(&settings, CONNECTION, "autoconnect"), Some(false));
        assert_eq!(number(&settings, CONNECTION, "timestamp"), Some(1700000000));
        assert_eq!(text(&settings, CONNECTION, "nothing"), None);
        assert_eq!(text(&settings, "nowhere", "id"), None);
        // A value of another type is not that text.
        assert_eq!(text(&settings, WIFI, "ssid"), None);
    }

    #[test]
    fn secrets_are_taken_out_and_the_rest_left() {
        let mut settings = wifi("zyxw Cafe", true);
        put(&mut settings, SECURITY, "psk", "open sesame");
        let secrets = part(&mut settings);
        assert_eq!(text(&secrets, SECURITY, "psk").as_deref(), Some("open sesame"));
        assert_eq!(secrets.len(), 1);
        assert_eq!(text(&settings, SECURITY, "psk"), None);
        assert_eq!(text(&settings, SECURITY, "key-mgmt").as_deref(), Some("wpa-psk"));
        // Nothing secret, nothing taken.
        assert!(part(&mut settings).is_empty());
    }

    #[test]
    fn the_secret_needed_goes_by_how_the_network_is_protected() {
        assert_eq!(needed(&wifi("a", false)), None);
        assert_eq!(needed(&wifi("a", true)), Some((SECURITY, "psk")));
        let mut settings = wifi("a", true);
        put(&mut settings, SECURITY, "key-mgmt", "sae");
        assert_eq!(needed(&settings), Some((SECURITY, "psk")));
        put(&mut settings, SECURITY, "key-mgmt", "wpa-eap");
        assert_eq!(needed(&settings), Some((ENTERPRISE, "password")));
        put(&mut settings, ENTERPRISE, "password-flags", secret::NOT_REQUIRED);
        assert_eq!(needed(&settings), None);
        put(&mut settings, SECURITY, "key-mgmt", "owe");
        assert_eq!(needed(&settings), None);
        put(&mut settings, SECURITY, "key-mgmt", "none");
        assert_eq!(needed(&settings), Some((SECURITY, "wep-key0")));
    }

    #[test]
    fn a_passphrase_is_eight_to_sixty_three_long_or_the_key_in_hex() {
        assert!(!psk_fits("short"));
        assert!(psk_fits("12345678"));
        assert!(psk_fits(&"a".repeat(63)));
        assert!(!psk_fits(&"z".repeat(64)));
        assert!(psk_fits(&"0f".repeat(32)));
        assert!(!psk_fits(&"a".repeat(65)));
    }

    #[test]
    fn a_connection_needs_a_name_a_type_and_what_the_type_needs() {
        let none = Settings::new();
        assert!(check(&wifi("zyxw Cafe", true), &none).is_ok());
        let fault = check(&Settings::new(), &none).unwrap_err();
        assert_eq!(
            fault.name,
            "org.freedesktop.NetworkManager.Settings.Connection.MissingSetting"
        );
        let mut settings = wifi("zyxw Cafe", false);
        settings.get_mut(CONNECTION).unwrap().remove("id");
        assert!(check(&settings, &none).unwrap_err().name.ends_with(".MissingProperty"));
        let mut settings = wifi("zyxw Cafe", false);
        settings.remove(WIFI);
        assert!(
            check(&settings, &none)
                .unwrap_err()
                .text
                .starts_with("802-11-wireless.ssid")
        );
        let mut settings = wifi("zyxw Cafe", true);
        put(&mut settings, SECURITY, "psk", "short");
        let secrets = part(&mut settings);
        let fault = check(&settings, &secrets).unwrap_err();
        assert_eq!(
            fault.name,
            "org.freedesktop.NetworkManager.Settings.Connection.InvalidProperty"
        );
        assert_eq!(fault.text, "802-11-wireless-security.psk: property is invalid");
        let mut vpn = Settings::new();
        put(&mut vpn, CONNECTION, "id", "zyxw office");
        put(&mut vpn, CONNECTION, "type", VPN);
        assert!(check(&vpn, &none).unwrap_err().name.ends_with(".MissingSetting"));
        put(&mut vpn, VPN, "service-type", "org.freedesktop.NetworkManager.openvpn");
        assert!(check(&vpn, &none).is_ok());
    }
}
