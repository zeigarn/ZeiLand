// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! What a Bluetooth device is: classic devices say it in their class of device, low-energy ones in their appearance.
use super::Kind;

pub fn of(class: Option<(u16, u16)>, appearance: Option<u16>, name: &str) -> Kind {
    let kind = class.map_or(Kind::Other, |(major, minor)| from_class(major, minor));
    let kind = if kind == Kind::Other { appearance.map_or(kind, from_appearance) } else { kind };
    if kind == Kind::Other { from_name(name) } else { kind }
}

fn from_class(major: u16, minor: u16) -> Kind {
    match (major, minor) {
        (1, _) => Kind::Computer,
        (2, _) => Kind::Phone,
        (4, 5 | 7 | 8 | 10) => Kind::Speaker, // loudspeaker, portable audio, car, hi-fi
        (4, 0..=3 | 6) => Kind::Headphones,
        // A peripheral's upper two bits are the pointer and the keyboard, the lower ones what else it is.
        (5, m) if matches!(m & 0xF, 1 | 2) => Kind::Controller,
        (5, m) if m & 0x10 != 0 => Kind::Keyboard,
        (5, m) if m & 0x20 != 0 => Kind::Mouse,
        (7, 1) => Kind::Watch,
        _ => Kind::Other,
    }
}

fn from_appearance(value: u16) -> Kind {
    match (value >> 6, value & 0x3F) {
        (1, _) => Kind::Phone,
        (2, _) => Kind::Computer,
        (3, _) => Kind::Watch,
        (0x0F, 1) => Kind::Keyboard,
        (0x0F, 2) => Kind::Mouse,
        (0x0F, 3 | 4) => Kind::Controller,
        (0x21, _) => Kind::Speaker,
        (0x25 | 0x29, _) => Kind::Headphones, // worn on the ear, hearing aids
        _ => Kind::Other,
    }
}

fn from_name(name: &str) -> Kind {
    let name = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
    if has(&["headphone", "headset", "earbud", "buds", "airpods"]) { Kind::Headphones }
    else if has(&["speaker", "soundbar"]) { Kind::Speaker }
    else if has(&["controller", "gamepad", "joy-con"]) { Kind::Controller }
    else if has(&["keyboard"]) { Kind::Keyboard }
    else if has(&["mouse"]) { Kind::Mouse }
    else if has(&["phone"]) { Kind::Phone }
    else { Kind::Other }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds() {
        for (class, appearance, name, is) in [
            (Some((4, 6)), None, "", Kind::Headphones), (Some((4, 1)), None, "", Kind::Headphones), (Some((4, 5)), None, "", Kind::Speaker),
            (Some((2, 3)), None, "", Kind::Phone), (Some((5, 0x10)), None, "", Kind::Keyboard), (Some((5, 0x20)), None, "", Kind::Mouse),
            (Some((5, 0x30)), None, "", Kind::Keyboard), (Some((5, 2)), None, "", Kind::Controller),
            (None, Some(0x3C1), "", Kind::Keyboard), (None, Some(0x3C2), "", Kind::Mouse), (None, Some(0x3C4), "", Kind::Controller),
            (None, Some(0x941), "", Kind::Headphones), (None, Some(0), "Xbox Wireless Controller", Kind::Controller),
            (None, None, "Galaxy Buds3", Kind::Headphones), (None, None, "Thing", Kind::Other),
        ] { assert_eq!(of(class, appearance, name), is, "{class:?} {appearance:?} {name}"); }
    }
}
