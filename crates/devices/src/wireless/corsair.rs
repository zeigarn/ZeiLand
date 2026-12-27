// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Corsair's newer wireless receivers (Bragi): property 0x0F is the battery in tenths of a percent, 0x10 its state
//! (1 charging). The headset is endpoint 0x09 behind the receiver; it doesn't answer while switched off, and the
//! receiver says nothing when it is switched on or off (the VOID WIRELESS v2's doesn't), so that silence is "off".
use std::time::{Duration, Instant};

use super::{Device, Kind, Reporter, link::{Link, Protocol}, names};
use crate::hid::Interface;

const DEVICE: u8 = 0x09;
const GET: u8 = 0x02;
const LEVEL: u8 = 0x0F;
const STATE: u8 = 0x10;
const EVERY: Duration = Duration::from_secs(1);
const STATE_EVERY: Duration = Duration::from_secs(10);

pub struct Corsair {
    link: Link,
    reporter: Reporter,
    report_id: u8,
    name: String,
    kind: Kind,
    last: Option<Device>,
    state_asked: Option<Instant>,
    /// Events come in bursts; one question once they've settled, at this time.
    settling: Option<Instant>,
    next_look: Option<Instant>,
    /// The last answer to a question of another program (iCUE, a second ZeiLand).
    others: Option<Instant>,
}

impl Corsair {
    pub fn new(link: Link, hid: &Interface, reporter: Reporter) -> Corsair {
        let name = names::without_receiver(&hid.name);
        let kind = names::kind(&name);
        Corsair { link, reporter, report_id: hid.output_id, name, kind, last: None, state_asked: None, settling: None, next_look: None, others: None }
    }

    /// Status and value; None when nothing answered.
    fn get(&mut self, property: u8) -> Option<(u8, u16)> {
        // The answer comes within a few tens of milliseconds; half a second without one is silence.
        let request = [self.report_id, DEVICE, GET, property, 0];
        self.ask(&request, Duration::from_millis(500), &|channel, r| is_answer(channel, r).then_some(true)).map(|r| value(&r))
    }

    fn charging(&mut self) -> bool {
        // Every program hears every answer, and an answer doesn't say what it answers: to another program's question
        // for the level, ours would read as 0%. So this one is asked right after an answer to somebody else, when
        // they are done; whether there is anybody has to be found out the first time.
        let (before, first) = (self.others, self.state_asked.is_none());
        if first || before.is_some_and(|t| t.elapsed() < STATE_EVERY) { self.listen(Duration::from_millis(1100), &|c| c.others != before); }
        self.state_asked = Some(Instant::now());
        self.get(STATE) == Some((0, 1))
    }
}

impl Protocol for Corsair {
    fn link(&mut self) -> &mut Link { &mut self.link }

    fn refresh(&mut self) {
        self.next_look = Some(Instant::now() + EVERY);
        // Switched off (or out of range), the headset doesn't answer: asked twice, so one lost answer isn't "off".
        let mut level = self.get(LEVEL).or_else(|| self.get(LEVEL));
        let known = self.last.as_ref().filter(|d| d.connected).and_then(|d| d.battery);
        // A leap is more likely the answer to another program's question: asked again before it is believed.
        if let (Some(new), Some(old)) = (level.and_then(percent), known) && new.abs_diff(old) > 5 { level = self.get(LEVEL).or(level); }
        let battery = level.and_then(percent);
        let connected = battery.is_some();
        // Charging is asked again when something changed, and at least every ten seconds (a cable plugged in).
        let mut charging = connected && self.last.as_ref().is_some_and(|d| d.charging);
        if connected && (known != battery || self.state_asked.is_none_or(|t| t.elapsed() >= STATE_EVERY)) { charging = self.charging(); }
        if self.link.over() { return; } // closed while asking: the silence was that, not the headset
        let battery = battery.or(self.last.as_ref().and_then(|d| d.battery));
        let device = Device { id: format!("corsair:{}", self.name), name: self.name.clone(), kind: self.kind, connected, battery, charging };
        if self.last.as_ref() == Some(&device) { return; }
        self.last = Some(device.clone());
        self.reporter.report(device);
    }

    fn heard(&mut self, channel: usize, r: &[u8]) {
        // The receiver's event collection: something changed (switched on / off, the battery): ask again.
        if channel == 1 { self.settling.get_or_insert(Instant::now() + Duration::from_millis(1500)); }
        else if is_answer(channel, r) { self.others = Some(Instant::now()); }
    }

    fn due(&mut self) -> Option<Instant> {
        let look = self.next_look.filter(|_| self.link.watch);
        self.settling.into_iter().chain(look).min()
    }

    fn ring(&mut self) {
        self.settling.take_if(|t| *t <= Instant::now());
        self.refresh();
    }
}

fn is_answer(channel: usize, r: &[u8]) -> bool { channel == 0 && r.len() > 5 && r[2] == GET }

fn value(r: &[u8]) -> (u8, u16) { (r[3], u16::from_le_bytes([r[4], r[5]])) }

/// Any status but 0 is an error: the receiver answers, the headset isn't there.
fn percent((status, tenths): (u8, u16)) -> Option<u8> { (status == 0).then(|| ((tenths as u32 + 5) / 10).min(100) as u8) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers() {
        let r = [0, 0, GET, 0, 0x52, 0x03, 0]; // 850
        assert!(is_answer(0, &r) && !is_answer(1, &r) && !is_answer(0, &r[..5]));
        assert_eq!(value(&r), (0, 850));
        assert_eq!([(0, 850), (0, 846), (0, 844), (0, 0), (0, 1200), (3, 850)].map(percent), [Some(85), Some(85), Some(84), Some(0), Some(100), None]);
    }
}
