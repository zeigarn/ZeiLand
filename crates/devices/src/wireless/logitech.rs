// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Logitech's HID++ 2.0 (Lightspeed, Unifying and Bolt receivers, or a device on its cable): name and type from
//! feature 0x0005, the battery from 0x1004 (or the older 0x1000 / 0x1001). Devices say when they are switched on or
//! off (notification 0x41) and when the battery changes, so most news needs no question.
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use super::{Device, Kind, Reporter, link::{Link, Protocol}};
use crate::{hid::Interface, sys::contains};

const SHORT: u8 = 0x10;
const LONG: u8 = 0x11;
/// Marks our questions, so another program's answers aren't taken for ours. ZeiLand before 1.0 used 0x0A.
const SOFTWARE_ID: u8 = 0x0B;
const NAME: u16 = 0x0005;
const UNIFIED_BATTERY: u16 = 0x1004;
const BATTERY_STATUS: u16 = 0x1000;
const BATTERY_VOLTAGE: u16 = 0x1001;

#[derive(Default)]
struct Slot { name: String, kind: Kind, battery_index: u8, battery_feature: u16, last: Option<Device> }

pub struct Logitech {
    link: Link,
    reporter: Reporter,
    product: u16,
    indexes: &'static [u8],
    slots: HashMap<u8, Slot>,
    /// Switched on, and asked at that time: it answers once it has settled.
    settling: Vec<(Instant, u8)>,
}

impl Logitech {
    pub fn new(link: Link, hid: &Interface, reporter: Reporter) -> Logitech {
        let indexes: &[u8] = if contains(&hid.name, "receiver") { &[1, 2, 3, 4, 5, 6] } else { &[0xFF] };
        Logitech { link, reporter, product: hid.product, indexes, slots: HashMap::new(), settling: Vec::new() }
    }

    fn probe(&mut self, index: u8) {
        let Some(names) = self.feature(index, NAME) else { return }; // nothing there, or switched off
        let mut slot = Slot::default();
        if let Some(count) = self.call(index, names, 0, &[]) {
            let length = count[4].min(64);
            let mut name = Vec::new();
            for offset in (0..length).step_by(16) {
                let Some(part) = self.call(index, names, 1, &[offset]) else { break };
                name.extend(part[4..].iter().take(16.min(length - offset) as usize));
            }
            slot.name = String::from_utf8_lossy(&name).trim_end_matches(['\0', ' ']).into();
        }
        if let Some(kind) = self.call(index, names, 2, &[]) { slot.kind = kind_of(kind[4]); }
        for feature in [UNIFIED_BATTERY, BATTERY_STATUS, BATTERY_VOLTAGE] {
            let Some(found) = self.feature(index, feature) else { continue };
            (slot.battery_index, slot.battery_feature) = (found, feature);
            break;
        }
        self.slots.insert(index, slot);
        self.read_battery(index);
    }

    /// False when there was no answer: asleep or switched off, which the 0x41 notifications tell.
    fn read_battery(&mut self, index: u8) -> bool {
        let Some(&Slot { battery_index, battery_feature, .. }) = self.slots.get(&index) else { return false };
        if battery_index == 0 { return true; } // no battery (a mouse on its cable, say): nothing to show
        let Some(reply) = self.call(index, battery_index, (battery_feature == UNIFIED_BATTERY) as u8, &[]) else { return false };
        let (battery, charging) = parse_battery(battery_feature, &reply);
        self.publish(index, true, battery, charging);
        true
    }

    fn publish(&mut self, index: u8, connected: bool, battery: Option<u8>, charging: bool) {
        let Some(slot) = self.slots.get_mut(&index) else { return };
        let id = if slot.name.is_empty() { format!("logitech:{:04X}:{index}", self.product) } else { format!("logitech:{}", slot.name) };
        let battery = battery.or(slot.last.as_ref().and_then(|d| d.battery));
        let device = Device { id, name: slot.name.clone(), kind: slot.kind, connected, battery, charging: connected && charging };
        slot.last = Some(device.clone());
        self.reporter.report(device);
    }

    /// Where the device keeps a feature (root feature 0x0000, function 0); None if it hasn't got it.
    fn feature(&mut self, index: u8, feature: u16) -> Option<u8> {
        self.call(index, 0, 0, &feature.to_be_bytes()).map(|r| r[4]).filter(|&at| at != 0)
    }

    fn call(&mut self, index: u8, feature: u8, function: u8, parameters: &[u8]) -> Option<Vec<u8>> {
        let call = function << 4 | SOFTWARE_ID;
        let mut request = [0; 20];
        request[..4].copy_from_slice(&[LONG, index, feature, call]);
        request[4..4 + parameters.len()].copy_from_slice(parameters);
        self.ask(&request, Duration::from_secs(1), &|_, r| verdict(r, index, feature, call))
    }
}

impl Protocol for Logitech {
    fn link(&mut self) -> &mut Link { &mut self.link }

    fn start(&mut self) { for &index in self.indexes { self.probe(index); } }

    fn refresh(&mut self) {
        for &index in self.indexes {
            if self.slots.contains_key(&index) { self.read_battery(index); }
            else { self.probe(index); } // switched on since, and its notification missed
        }
    }

    fn heard(&mut self, _: usize, r: &[u8]) {
        match notification(r) {
            Some(Said::On(index)) => {
                self.settling.retain(|s| s.1 != index);
                self.settling.push((Instant::now() + Duration::from_millis(1500), index));
            }
            Some(Said::Off(index)) => {
                self.settling.retain(|s| s.1 != index);
                if self.slots.get(&index).is_some_and(|s| s.last.is_some()) { self.publish(index, false, None, false); }
            }
            // A battery feature's event when the level or charging changes.
            Some(Said::Event(index, feature)) => if let Some(slot) = self.slots.get(&index) && slot.battery_index != 0 && slot.battery_index == feature {
                let (battery, charging) = parse_battery(slot.battery_feature, r);
                self.publish(index, true, battery, charging);
            },
            None => {}
        }
    }

    fn due(&mut self) -> Option<Instant> { self.settling.iter().map(|s| s.0).min() }

    fn ring(&mut self) {
        let now = Instant::now();
        while let Some(at) = self.settling.iter().position(|s| s.0 <= now) {
            let index = self.settling.swap_remove(at).1;
            if !self.slots.contains_key(&index) { self.probe(index); }
            else if !self.read_battery(index) { self.publish(index, true, None, false); } // on, battery not told yet
        }
    }
}

#[derive(Debug, PartialEq)]
enum Said { On(u8), Off(u8), Event(u8, u8) }

fn notification(r: &[u8]) -> Option<Said> {
    match *r {
        [SHORT, index, 0x41, _, state, ..] => Some(if state & 0x40 == 0 { Said::On(index) } else { Said::Off(index) }),
        // Function 0 and no software ID: nobody asked.
        [LONG, index, feature, call, _, _, _, ..] if call & 0x0F == 0 => Some(Said::Event(index, feature)),
        _ => None,
    }
}

fn verdict(r: &[u8], index: u8, feature: u8, call: u8) -> Option<bool> {
    match *r {
        [LONG, i, f, c, _, _, _, ..] if (i, f, c) == (index, feature, call) => Some(true),
        [LONG, i, 0xFF, f, c, ..] | [SHORT, i, 0x8F, f, c, ..] if (i, f, c) == (index, feature, call) => Some(false), // HID++ 2.0 / 1.0 error
        _ => None,
    }
}

fn kind_of(device_type: u8) -> Kind {
    match device_type { 0 | 2 => Kind::Keyboard, 3..=5 => Kind::Mouse, 8 => Kind::Headset, _ => Kind::Other }
}

/// The level and charging from a battery feature's answer or event (its data starts at byte 4).
fn parse_battery(feature: u16, r: &[u8]) -> (Option<u8>, bool) {
    let level = Some(r[4]).filter(|l| (1..=100).contains(l));
    match feature {
        // State of charge, level flags, charging status (1 charging, 2 slowly), external power.
        UNIFIED_BATTERY => (level, matches!(r[6], 1 | 2)),
        // Level, next level, status (1 recharging, 2 almost full, 4 slow recharge).
        BATTERY_STATUS => (level, matches!(r[6], 1 | 2 | 4)),
        // Millivolts, then flags (bit 7: charging).
        BATTERY_VOLTAGE => (from_voltage(u16::from_be_bytes([r[4], r[5]]) as i32), r[6] & 0x80 != 0),
        _ => (None, false),
    }
}

/// A lithium cell's voltage against its charge (the curve Solaar uses for Logitech devices).
const CURVE: [(i32, i32); 13] = [
    (4186, 100), (4067, 90), (3989, 80), (3922, 70), (3859, 60), (3811, 50),
    (3778, 40), (3751, 30), (3717, 20), (3671, 10), (3646, 5), (3579, 2), (3500, 0),
];

fn from_voltage(millivolts: i32) -> Option<u8> {
    if millivolts <= 0 { return None; }
    if millivolts >= CURVE[0].0 { return Some(100); }
    let Some(i) = CURVE.iter().position(|c| millivolts >= c.0) else { return Some(0) };
    let ((high, more), (low, less)) = (CURVE[i - 1], CURVE[i]);
    Some((less + (millivolts - low) * (more - less) / (high - low)) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn long(bytes: &[u8]) -> Vec<u8> { let mut r = bytes.to_vec(); r.resize(20, 0); r }

    #[test]
    fn answers() {
        assert_eq!(verdict(&long(&[LONG, 1, 6, 0x1B, 83]), 1, 6, 0x1B), Some(true));
        assert_eq!(verdict(&long(&[LONG, 1, 6, 0x1A, 83]), 1, 6, 0x1B), None); // another program's
        assert_eq!(verdict(&long(&[LONG, 2, 6, 0x1B, 83]), 1, 6, 0x1B), None);
        assert_eq!(verdict(&long(&[LONG, 1, 0xFF, 6, 0x1B, 5]), 1, 6, 0x1B), Some(false));
        assert_eq!(verdict(&[SHORT, 3, 0x8F, 0, 0x0B, 8, 0], 3, 0, 0x0B), Some(false));
        assert_eq!(verdict(&[SHORT, 3], 3, 0, 0x0B), None);
    }

    #[test]
    fn notifications() {
        assert_eq!(notification(&[SHORT, 1, 0x41, 0x0C, 0x02, 0, 0]), Some(Said::On(1)));
        assert_eq!(notification(&[SHORT, 1, 0x41, 0x0C, 0x42, 0, 0]), Some(Said::Off(1)));
        assert_eq!(notification(&long(&[LONG, 1, 6, 0x00, 80, 8, 1])), Some(Said::Event(1, 6)));
        assert_eq!(notification(&long(&[LONG, 1, 6, 0x1A, 80, 8, 1])), None);
        assert_eq!(notification(&[SHORT, 1, 0x41]), None);
    }

    #[test]
    fn batteries() {
        assert_eq!(parse_battery(UNIFIED_BATTERY, &long(&[LONG, 1, 6, 0, 84, 8, 0])), (Some(84), false));
        assert_eq!(parse_battery(UNIFIED_BATTERY, &long(&[LONG, 1, 6, 0, 0, 0, 2])), (None, true));
        assert_eq!(parse_battery(BATTERY_STATUS, &long(&[LONG, 1, 6, 0, 50, 30, 4])), (Some(50), true));
        assert_eq!(parse_battery(BATTERY_VOLTAGE, &long(&[LONG, 1, 6, 0, 0x0F, 0x24, 0x80])), (Some(62), true)); // 3876 mV
        assert_eq!([0, 3400, 3500, 3811, 4186, 5000].map(from_voltage), [None, Some(0), Some(0), Some(50), Some(100), Some(100)]);
    }
}
