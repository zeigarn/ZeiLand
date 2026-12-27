// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The SONiX 2.4 GHz receivers of Aula (F75 Max and others), Epomaker and AJAZZ keyboards: "20 01" asks for the
//! battery, the last byte of the report is the sum of the others, and the answer's fifth byte is the percent.
use std::time::Duration;

use super::{Device, Kind, Reporter, link::{Link, Protocol}};
use crate::{hid::Interface, sys::contains};

pub struct Sonix { link: Link, reporter: Reporter, id: String, name: String, request: Vec<u8>, last: Option<u8> }

impl Sonix {
    pub fn new(link: Link, hid: &Interface, reporter: Reporter) -> Sonix {
        // The receiver names itself ("2.4G Dongle"), not the keyboard: then the kind names it.
        let own = !["dongle", "receiver", "2.4g"].iter().any(|w| contains(&hid.name, w));
        Sonix {
            link, reporter, id: format!("sonix:{:04X}:{:04X}", hid.vendor, hid.product),
            name: if own { hid.name.clone() } else { String::new() }, request: request(hid.output_id, hid.output), last: None,
        }
    }
}

impl Protocol for Sonix {
    fn link(&mut self) -> &mut Link { &mut self.link }

    fn refresh(&mut self) {
        let request = self.request.clone();
        // No answer: asleep, and it keeps its last reading until it wakes.
        let Some(reply) = self.ask(&request, Duration::from_secs(1), &|_, r| matches!(r, [_, 0x20, 0x01, _, _, ..]).then_some(true)) else { return };
        let battery = Some(reply[4]).filter(|p| (1..=100).contains(p));
        self.last = battery.or(self.last);
        self.reporter.report(Device {
            id: self.id.clone(), name: self.name.clone(), kind: Kind::Keyboard, connected: battery.is_some(), battery: self.last, charging: false,
        });
    }
}

fn request(report_id: u8, length: usize) -> Vec<u8> {
    let mut r = vec![0; length];
    r[..3].copy_from_slice(&[report_id, 0x20, 0x01]);
    r[length - 1] = r.iter().fold(0, |sum: u8, b| sum.wrapping_add(*b));
    r
}

#[cfg(test)]
mod tests {
    #[test]
    fn checksum() {
        let r = super::request(0, 33);
        assert_eq!((r.len(), &r[..3], r[32]), (33, &[0, 0x20, 0x01][..], 0x21));
        assert_eq!(super::request(0xF0, 33)[32], 0x11);
    }
}
