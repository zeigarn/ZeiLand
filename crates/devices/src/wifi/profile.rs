// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The profile Windows keeps of a known network, as it wants it written.
use windows::Win32::NetworkManagement::WiFi::*;

/// How a network is locked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lock {
    #[default]
    Open,
    /// One password for everybody.
    Password,
    /// Sign-in with an account or a certificate (802.1X): set up in Windows' own settings.
    Account,
}

pub fn lock_of(secured: bool, auth: DOT11_AUTH_ALGORITHM) -> Lock {
    match auth {
        DOT11_AUTH_ALGO_OWE => Lock::Open, // encrypted, but nobody is asked for anything
        DOT11_AUTH_ALGO_WPA | DOT11_AUTH_ALGO_RSNA | DOT11_AUTH_ALGO_WPA3 | DOT11_AUTH_ALGO_WPA3_ENT => Lock::Account,
        _ if secured => Lock::Password,
        _ => Lock::Open,
    }
}

/// 8 to 63 characters, or the key itself as 64 hex digits.
pub fn is_password(password: &str) -> bool {
    match password.len() { 8..=63 => password.bytes().all(|b| (0x20..0x7F).contains(&b)), 64 => password.bytes().all(|b| b.is_ascii_hexdigit()), _ => false }
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

/// The profile's name: the network's, without what XML has no way to write.
pub fn name(ssid: &[u8]) -> String {
    String::from_utf8_lossy(ssid).replace(|c: char| c.is_control() || matches!(c, '\u{FFFE}' | '\u{FFFF}'), "?")
}

/// `ssid` is the network's name as it is sent, which need not be text; `hidden` when it doesn't show in the list.
pub fn xml(ssid: &[u8], auth: DOT11_AUTH_ALGORITHM, cipher: DOT11_CIPHER_ALGORITHM, password: Option<&str>, hidden: bool) -> String {
    let name = escaped(&name(ssid));
    let hex: String = ssid.iter().map(|b| format!("{b:02X}")).collect();
    let by = if cipher == DOT11_CIPHER_ALGO_TKIP { "TKIP" } else { "AES" };
    let (authentication, encryption) = match (auth, password) {
        (DOT11_AUTH_ALGO_OWE, _) => ("OWE", "AES"),
        (_, None) => ("open", "none"),
        (DOT11_AUTH_ALGO_WPA_PSK, _) => ("WPAPSK", by),
        (DOT11_AUTH_ALGO_WPA3_SAE, _) => ("WPA3SAE", "AES"),
        _ => ("WPA2PSK", by),
    };
    // Most WPA3 networks take WPA2 as well, for older devices; this lets Windows meet both.
    let both = if authentication == "WPA3SAE" { r#"<transitionMode xmlns="http://www.microsoft.com/networking/WLAN/profile/v4">true</transitionMode>"# } else { "" };
    let key = password.filter(|_| encryption != "none" && authentication != "OWE").map_or(String::new(), |p| {
        let kind = if p.len() == 64 { "networkKey" } else { "passPhrase" };
        format!("<sharedKey><keyType>{kind}</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>", escaped(p))
    });
    let hidden = if hidden { "<nonBroadcast>true</nonBroadcast>" } else { "" };
    format!(concat!(
        r#"<?xml version="1.0"?><WLANProfile xmlns="http://www.microsoft.com/networking/WLAN/profile/v1"><name>{}</name>"#,
        "<SSIDConfig><SSID><hex>{}</hex><name>{}</name></SSID>{}</SSIDConfig><connectionType>ESS</connectionType><connectionMode>auto</connectionMode>",
        "<MSM><security><authEncryption><authentication>{}</authentication><encryption>{}</encryption><useOneX>false</useOneX>{}</authEncryption>{}</security></MSM></WLANProfile>"),
        name, hex, name, hidden, authentication, encryption, both, key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::{Data::Xml::Dom::XmlDocument, core::HSTRING};

    /// The text of the first element of that name, read back by Windows.
    fn read(xml: &str, tag: &str) -> Option<String> {
        let document = XmlDocument::new().unwrap();
        document.LoadXml(&HSTRING::from(xml)).unwrap();
        Some(document.GetElementsByTagName(&HSTRING::from(tag)).unwrap().Item(0).ok()?.InnerText().unwrap().to_string())
    }

    #[test]
    fn wpa2() {
        let x = xml(b"Ev & <i\xC5\x9F>", DOT11_AUTH_ALGO_RSNA_PSK, DOT11_CIPHER_ALGO_CCMP, Some("a<b>&\"c'd e"), false);
        let get = |tag| read(&x, tag);
        assert_eq!(get("name").unwrap(), "Ev & <i\u{15f}>");
        assert_eq!(get("hex").unwrap(), "45762026203C69C59F3E");
        assert_eq!((get("authentication").unwrap(), get("encryption").unwrap()), ("WPA2PSK".into(), "AES".into()));
        assert_eq!((get("keyType").unwrap(), get("keyMaterial").unwrap()), ("passPhrase".into(), "a<b>&\"c'd e".into()));
        assert_eq!((get("transitionMode"), get("nonBroadcast")), (None, None));
    }

    #[test]
    fn others() {
        let sae = xml(b"x", DOT11_AUTH_ALGO_WPA3_SAE, DOT11_CIPHER_ALGO_CCMP, Some("12345678"), true);
        assert_eq!((read(&sae, "authentication").unwrap(), read(&sae, "transitionMode").unwrap(), read(&sae, "nonBroadcast").unwrap()), ("WPA3SAE".into(), "true".into(), "true".into()));
        let open = xml(b"cafe\x01", DOT11_AUTH_ALGO_80211_OPEN, DOT11_CIPHER_ALGO_NONE, None, false);
        assert_eq!((read(&open, "name").unwrap(), read(&open, "authentication").unwrap(), read(&open, "sharedKey")), ("cafe?".into(), "open".into(), None));
        let owe = xml(b"x", DOT11_AUTH_ALGO_OWE, DOT11_CIPHER_ALGO_CCMP, None, false);
        assert_eq!((read(&owe, "authentication").unwrap(), read(&owe, "encryption").unwrap(), read(&owe, "sharedKey")), ("OWE".into(), "AES".into(), None));
        let old = xml(b"x", DOT11_AUTH_ALGO_WPA_PSK, DOT11_CIPHER_ALGO_TKIP, Some(&"a1".repeat(32)), false);
        assert_eq!((read(&old, "authentication").unwrap(), read(&old, "encryption").unwrap(), read(&old, "keyType").unwrap()), ("WPAPSK".into(), "TKIP".into(), "networkKey".into()));
    }

    #[test]
    fn passwords() {
        assert_eq!(["1234567", "12345678", "\u{15f}ifre1234", &"x".repeat(63), &"x".repeat(64), &"f".repeat(64)].map(is_password), [false, true, false, true, false, true]);
    }

    #[test]
    fn locks() {
        assert_eq!(lock_of(false, DOT11_AUTH_ALGO_80211_OPEN), Lock::Open);
        assert_eq!(lock_of(true, DOT11_AUTH_ALGO_OWE), Lock::Open);
        assert_eq!(lock_of(true, DOT11_AUTH_ALGO_RSNA_PSK), Lock::Password);
        assert_eq!(lock_of(true, DOT11_AUTH_ALGO_WPA3_SAE), Lock::Password);
        assert_eq!(lock_of(true, DOT11_AUTH_ALGO_RSNA), Lock::Account);
    }
}
