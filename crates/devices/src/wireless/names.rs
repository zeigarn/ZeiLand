// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! What a receiver's name tells about its device.
use super::Kind;

fn drop_end<'a>(s: &'a str, word: &str) -> Option<&'a str> {
    let at = s.len().checked_sub(word.len())?;
    (s.is_char_boundary(at) && s[at..].eq_ignore_ascii_case(word)).then(|| &s[..at])
}

/// "Gaming Receiver", "2.4G" and the like off the end: the receiver's name, not the device's. What is left may be
/// empty (a receiver called just "2.4G"); then the kind names the device.
pub fn without_receiver(name: &str) -> String {
    let mut s = name.trim();
    if let Some(rest) = drop_end(s, "receiver").or_else(|| drop_end(s, "dongle")) {
        s = rest;
        for word in ["usb", "gaming"] {
            // A word of its own only.
            let t = s.trim_end();
            if t.len() < s.len() && let Some(rest) = drop_end(t, word) { s = rest; }
        }
        s = s.trim_end();
    }
    if let Some(rest) = drop_end(s, "ghz").or_else(|| drop_end(s, "g")).and_then(|t| drop_end(t.trim_end(), "2.4")) { s = rest; }
    s.trim_end().into()
}

/// A model such as "M75" or "HS80" at the start of a word.
fn model(name: &str, letters: &str, digits: usize) -> bool {
    name.match_indices(letters).any(|(at, _)| {
        !name[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_')
            && name.as_bytes()[at + letters.len()..].iter().take_while(|b| b.is_ascii_digit()).count() >= digits
    })
}

pub fn kind(name: &str) -> Kind {
    let name = name.to_ascii_uppercase();
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
    if has(&["HEADSET", "VOID", "VIRTUOSO"]) || model(&name, "HS", 1) { Kind::Headset }
    else if has(&["MOUSE", "DARKCORE", "DARK CORE", "HARPOON", "IRONCLAW", "SABRE", "KATAR", "SCIMITAR", "NIGHTSWORD"]) || model(&name, "M", 2) { Kind::Mouse }
    else if has(&["KEYBOARD"]) || model(&name, "K", 2) { Kind::Keyboard }
    else { Kind::Other }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receivers_leave_the_name() {
        for (full, own) in [
            ("CORSAIR VOID WIRELESS v2 Gaming Receiver", "CORSAIR VOID WIRELESS v2"), ("HS80 USB Receiver", "HS80"), ("K70 Gaming USB dongle ", "K70"),
            ("2.4G", ""), ("2.4GHz Receiver", ""), ("Aula F75 2.4 G Dongle", "Aula F75"), ("Lamzu Maya 2.4GHz", "Lamzu Maya"),
            ("Pulsar X2", "Pulsar X2"), ("Gaming", "Gaming"), ("MyReceiver", "My"), ("Razer Viper", "Razer Viper"), ("", ""), ("Fareler\u{131}G", "Fareler\u{131}G"),
        ] { assert_eq!(without_receiver(full), own, "{full}"); }
    }

    #[test]
    fn kinds() {
        for (name, is) in [
            ("CORSAIR VOID WIRELESS v2", Kind::Headset), ("HS80 RGB", Kind::Headset), ("Dark Core RGB", Kind::Mouse), ("M75 AIR", Kind::Mouse),
            ("K100 AIR", Kind::Keyboard), ("Some keyboard", Kind::Keyboard), ("ARM75", Kind::Other), ("M7", Kind::Other), ("Slipstream", Kind::Other),
        ] { assert_eq!(kind(name), is, "{name}"); }
    }
}
