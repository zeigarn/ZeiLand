// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Wireless mice, keyboards and headsets on 2.4 GHz receivers, and their batteries. Windows has no common way to
//! read these (only Bluetooth devices report a battery), so each brand's receiver is asked in its own protocol.
//! Logitech (HID++), Corsair (Bragi) and the SONiX receivers of Aula-type keyboards are spoken to directly: they are
//! found by themselves, again whenever a receiver is plugged in or out; Logitech devices announce being switched on /
//! off and battery changes. Every other brand comes from BatteryHub, a separate program shipped next to ours (see
//! `hub`). On top of the announcements every device is asked when the island opens (at most once a minute), every
//! ten minutes and when a receiver is plugged in; Corsair receivers, which don't say when the headset is switched on
//! or off, every second while that is announced (`watch_connections`).
mod corsair;
mod hub;
mod link;
mod logitech;
mod names;
#[cfg(test)]
mod played;
mod sonix;

use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::SeqCst},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    time::{Duration, Instant},
};

use windows::Win32::Devices::HumanInterfaceDevice::GUID_DEVINTERFACE_HID;
use zei_core::Sink;

use crate::{
    hid::{self, Interface},
    sys::{Arrivals, Mail, lock, thread, until},
};
use link::{Link, Order, Protocol};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind { Mouse, Keyboard, Headset, #[default] Other }

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Device {
    /// The same across restarts (it is what the settings remember), e.g. "logitech:PRO X 2".
    pub id: String,
    /// The device's own name; empty when its receiver doesn't tell (then the kind names it).
    pub name: String,
    pub kind: Kind,
    pub connected: bool,
    /// Percent, the last one known while it is off; None when the device never said.
    pub battery: Option<u8>,
    pub charging: bool,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// A device appeared (`before` is None the first time it's seen), changed, or went away with its receiver (then
    /// it is no longer in the list). `settled` is false during the first look at the receivers: devices found then
    /// were there already.
    Device { device: Device, before: Option<Device>, settled: bool },
    /// The list or a reading in it changed.
    Changed,
}

// Brands with a receiver protocol here: Logitech, Corsair, and the vendor ID SONiX receivers borrow.
const LOGITECH: u16 = 0x046D;
const CORSAIR: u16 = 0x1B1C;
const SONIX: u16 = 0x05AC;

const INTERVAL: Duration = Duration::from_secs(600);
const STALE: Duration = Duration::from_secs(60);
/// A receiver plugged in or out raises a burst of interface arrivals: one look once it settles.
const SETTLE: Duration = Duration::from_millis(1500);

/// Off until `enable`.
pub struct Wireless { orders: Sender<Msg>, shared: Arc<Shared> }

impl Wireless {
    pub fn start(sink: Sink<Event>) -> Wireless {
        let (orders, inbox) = channel();
        let shared = Arc::new(Shared { state: Mutex::default(), sink });
        let manager = Manager {
            inbox, outbox: orders.clone(), shared: shared.clone(), receivers: HashMap::new(), arrivals: None, on: false, watch: false, rest: false,
            round: 0, waiting: HashSet::new(), scanning: false, rescan_at: None, refresh_at: None, refreshed: Instant::now(),
        };
        thread("wireless", move || manager.run());
        Wireless { orders, shared }
    }

    pub fn enable(&self, on: bool) { let _ = self.orders.send(Msg::Enable(on)); }
    /// Switching on / off is announced: receivers that don't say it themselves are asked every second, one small
    /// report each.
    pub fn watch_connections(&self, on: bool) { let _ = self.orders.send(Msg::Watch(on)); }
    /// While it rests (a game runs) nobody is asked anything, and BatteryHub is not started. What the receivers say by
    /// themselves is still heard.
    pub fn rest(&self, on: bool) { let _ = self.orders.send(Msg::Rest(on)); }
    /// The island opened: fresh readings, unless the last ones are recent.
    pub fn refresh_if_stale(&self) { let _ = self.orders.send(Msg::Refresh); }

    /// Mice first, then keyboards, headsets and the rest, by name.
    pub fn devices(&self) -> Vec<Device> {
        let mut list: Vec<Device> = lock(&self.shared.state).devices.values().cloned().collect();
        list.sort_by_cached_key(|d| (d.kind, d.name.to_lowercase(), d.id.clone()));
        list
    }

    /// False until the first look at the receivers is over.
    pub fn settled(&self) -> bool { lock(&self.shared.state).settled }
}

impl Drop for Wireless { fn drop(&mut self) { let _ = self.orders.send(Msg::Quit); } }

#[derive(Default)]
struct State {
    settled: bool,
    devices: HashMap<String, Device>,
    /// Which receiver told of a device last.
    owners: HashMap<String, Owner>,
}

#[derive(Clone, PartialEq)]
struct Owner {
    key: Arc<str>,
    /// Vendor and product, "1B1C:2A08"; empty for BatteryHub.
    usb: Arc<str>,
}

struct Shared { state: Mutex<State>, sink: Sink<Event> }

impl Shared {
    fn tell(&self, events: Vec<Event>) { for event in events { (self.sink)(event); } }

    fn removed(state: &mut State, id: &str, events: &mut Vec<Event>) {
        state.owners.remove(id);
        let Some(before) = state.devices.remove(id) else { return };
        events.push(Event::Device { device: Device { connected: false, battery: None, ..before.clone() }, before: Some(before), settled: state.settled });
    }

    /// The receivers of these keys are gone, and their devices with them.
    fn drop_owned(&self, gone: impl Fn(&str) -> bool) {
        let mut events = Vec::new();
        {
            let mut state = lock(&self.state);
            let ids: Vec<String> = state.owners.iter().filter(|(_, owner)| gone(&owner.key)).map(|(id, _)| id.clone()).collect();
            for id in ids { Shared::removed(&mut state, &id, &mut events); }
        }
        if !events.is_empty() { events.push(Event::Changed); }
        self.tell(events);
    }
}

/// What a receiver tells its news through, from its own thread.
struct Reporter { shared: Arc<Shared>, owner: Owner, closed: Arc<AtomicBool> }

impl Reporter {
    fn report(&self, device: Device) {
        let mut events = Vec::new();
        {
            let mut state = lock(&self.shared.state);
            let State { settled, devices, owners } = &mut *state;
            if self.closed.load(SeqCst) { return; }
            owners.insert(device.id.clone(), self.owner.clone());
            if hub::is_copy(&device, devices.values().map(|d| (d, owners.get(&d.id).map_or("", |o| &*o.usb)))) {
                // Spoken to directly already: that one, with its announcements, is the one shown.
                if devices.remove(&device.id).is_some() { events.push(Event::Changed); }
            } else {
                let many = devices.len();
                devices.retain(|_, d| !hub::is_copy(d, [(&device, &*self.owner.usb)]));
                let before = devices.insert(device.id.clone(), device.clone());
                let news = before.as_ref() != Some(&device);
                if news { events.push(Event::Device { device, before, settled: *settled }); }
                if news || devices.len() < many { events.push(Event::Changed); }
            }
        }
        self.shared.tell(events);
    }

    fn remove(&self, id: &str) {
        let mut events = Vec::new();
        {
            let mut state = lock(&self.shared.state);
            if self.closed.load(SeqCst) || state.owners.get(id) != Some(&self.owner) { return; }
            Shared::removed(&mut state, id, &mut events);
        }
        if !events.is_empty() { events.push(Event::Changed); }
        self.shared.tell(events);
    }
}

enum Msg {
    Enable(bool), Watch(bool), Rest(bool), Refresh, Quit,
    /// A HID interface came or went.
    Arrived,
    /// A receiver's first look is over (in this round of being enabled).
    Started(u32, Arc<str>),
    /// Its device went away under it, though Windows may still list it (after a sleep, say).
    Lost(u32, Arc<str>),
}

struct Handle { mail: Arc<Mail<Order>>, closed: Arc<AtomicBool>, opened: Instant }

struct Manager {
    inbox: Receiver<Msg>,
    outbox: Sender<Msg>,
    shared: Arc<Shared>,
    receivers: HashMap<Arc<str>, Handle>,
    arrivals: Option<Arrivals>,
    on: bool,
    watch: bool,
    rest: bool,
    round: u32,
    /// Receivers whose first look isn't over.
    waiting: HashSet<Arc<str>>,
    scanning: bool,
    rescan_at: Option<Instant>,
    refresh_at: Option<Instant>,
    refreshed: Instant,
}

/// BatteryHub's place among the receivers.
const HUB: &str = "batteryhub";

impl Manager {
    fn run(mut self) {
        loop {
            match self.inbox.recv_timeout(until(self.rescan_at.into_iter().chain(self.refresh_at).min())) {
                Ok(Msg::Enable(on)) if on != self.on => { self.on = on; if on { self.open() } else { self.close() } }
                Ok(Msg::Watch(on)) => { self.watch = on; self.order(|| Order::Watch(on && !self.rest)); }
                Ok(Msg::Rest(on)) => if on != self.rest { self.rest = on; self.order(|| Order::Watch(self.watch && !on)); },
                Ok(Msg::Refresh) => if self.on && !self.scanning && self.refreshed.elapsed() > STALE { self.refresh(); },
                Ok(Msg::Arrived) => if self.on { self.rescan_at = Some(Instant::now() + SETTLE); },
                Ok(Msg::Started(round, key)) if round == self.round && self.waiting.remove(&key) => if self.waiting.is_empty() { self.looked(&key); },
                Ok(Msg::Lost(round, key)) if round == self.round => {
                    // Opened again at the next look, if it is still there; not over and over if it dies at once.
                    if self.receivers.remove(&key).is_some_and(|r| r.opened.elapsed() > 5 * SETTLE) { self.rescan_at = Some(Instant::now() + SETTLE); }
                }
                Ok(Msg::Quit) | Err(RecvTimeoutError::Disconnected) => { self.close(); return; }
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => {
                    let now = Instant::now();
                    if self.rescan_at.is_some_and(|t| t <= now) {
                        // If a look is under way: once it is over.
                        self.rescan_at = self.scanning.then_some(now + SETTLE);
                        if !self.scanning { self.rescan(); }
                    }
                    if self.refresh_at.is_some_and(|t| t <= now) { self.refresh(); }
                }
            }
        }
    }

    fn order(&self, order: impl Fn() -> Order) { for r in self.receivers.values() { r.mail.send(order()); } }

    fn open(&mut self) {
        let outbox = self.outbox.clone();
        self.arrivals = Arrivals::watch(GUID_DEVINTERFACE_HID, move || { let _ = outbox.send(Msg::Arrived); });
        self.refresh_at = Some(Instant::now() + INTERVAL);
        if let Some(exe) = hub::find() {
            let (mail, reporter, key) = self.handle(HUB, "");
            let (outbox, round) = (self.outbox.clone(), self.round);
            thread("BatteryHub", move || hub::run(&exe, &mail, &reporter, || { let _ = outbox.send(Msg::Started(round, key.clone())); }));
        }
        self.rescan();
    }

    fn close(&mut self) {
        (self.arrivals, self.rescan_at, self.refresh_at, self.scanning) = (None, None, None, false);
        self.round += 1;
        self.waiting.clear();
        {
            // Under the lock, so nothing is reported after this.
            let mut state = lock(&self.shared.state);
            for r in self.receivers.values() { r.closed.store(true, SeqCst); }
            *state = State::default();
        }
        self.order(|| Order::Close);
        self.receivers.clear();
        self.shared.tell(vec![Event::Changed]);
    }

    fn handle(&mut self, key: &str, usb: &str) -> (Arc<Mail<Order>>, Reporter, Arc<str>) {
        let (key, mail, closed) = (Arc::<str>::from(key), Arc::new(Mail::new()), Arc::new(AtomicBool::new(false)));
        self.receivers.insert(key.clone(), Handle { mail: mail.clone(), closed: closed.clone(), opened: Instant::now() });
        (mail, Reporter { shared: self.shared.clone(), owner: Owner { key: key.clone(), usb: usb.into() }, closed }, key)
    }

    /// Opens new receivers, closes the ones that are gone; then BatteryHub looks for the rest.
    fn rescan(&mut self) {
        self.scanning = true;
        let mut groups: HashMap<String, Vec<Interface>> = HashMap::new();
        for hid in hid::enumerate(&[LOGITECH, CORSAIR, SONIX]) { groups.entry(hid.group.clone()).or_default().push(hid); }
        let there = |key: &str| key == HUB || groups.contains_key(key);
        self.receivers.retain(|key, r| {
            if there(key) { return true; }
            r.closed.store(true, SeqCst);
            r.mail.send(Order::Close);
            false
        });
        self.shared.drop_owned(|key| !there(key));
        for (key, interfaces) in &groups {
            if self.receivers.contains_key(key.as_str()) || !known(interfaces) { continue; }
            let (mail, reporter, key) = self.handle(key, &format!("{:04X}:{:04X}", interfaces[0].vendor, interfaces[0].product));
            mail.send(Order::Watch(self.watch && !self.rest));
            self.waiting.insert(key.clone());
            let (outbox, round, interfaces) = (self.outbox.clone(), self.round, interfaces.clone());
            thread("receiver", move || {
                let started = || { let _ = outbox.send(Msg::Started(round, key.clone())); };
                match protocol(&interfaces, mail, reporter) {
                    Some(mut p) => if link::run(&mut *p, started) { let _ = outbox.send(Msg::Lost(round, key)); },
                    None => started(), // held by another program; looked at again when something is plugged in
                }
            });
        }
        if self.waiting.is_empty() { self.looked(""); }
    }

    /// The devices spoken to directly are known, so BatteryHub's copies of them can be left out: its turn. After
    /// that everything that was there already has been seen.
    fn looked(&mut self, last: &str) {
        if last != HUB && !self.rest && let Some(hub) = self.receivers.get(HUB) {
            hub.mail.send(Order::Refresh);
            self.waiting.insert(HUB.into());
            return;
        }
        self.refreshed = Instant::now();
        self.scanning = false;
        lock(&self.shared.state).settled = true;
    }

    fn refresh(&mut self) {
        if self.rest { self.refresh_at = Some(Instant::now() + STALE); return; }
        self.refreshed = Instant::now();
        self.refresh_at = Some(self.refreshed + INTERVAL);
        self.order(|| Order::Refresh);
    }
}

fn find(interfaces: &[Interface], page: u16, usage: u16) -> Option<&Interface> { interfaces.iter().find(|i| (i.page, i.usage) == (page, usage)) }

/// The collection a receiver is asked through, if its brand and protocol are known here.
fn asked(interfaces: &[Interface]) -> Option<&Interface> {
    match interfaces.first()?.vendor {
        LOGITECH => find(interfaces, 0xFF00, 0x0002).filter(|i| i.output == 20),
        CORSAIR => find(interfaces, 0xFF42, 0x0001).filter(|i| i.output > 5),
        SONIX => find(interfaces, 0xFF60, 0x0061).filter(|i| i.output == 33),
        _ => None,
    }
}

fn known(interfaces: &[Interface]) -> bool { asked(interfaces).is_some() }

fn protocol(interfaces: &[Interface], mail: Arc<Mail<Order>>, reporter: Reporter) -> Option<Box<dyn Protocol>> {
    let hid = asked(interfaces)?;
    // Logitech's errors and "switched on / off" come as short reports on their own collection, as Corsair's events do.
    let second = match hid.vendor { LOGITECH => find(interfaces, 0xFF00, 0x0001), CORSAIR => find(interfaces, 0xFF42, 0x0002), _ => None };
    let link = Link::open(mail, &[Some(hid), second])?;
    Some(match hid.vendor {
        LOGITECH => Box::new(logitech::Logitech::new(link, hid, reporter)),
        CORSAIR => Box::new(corsair::Corsair::new(link, hid, reporter)),
        _ => Box::new(sonix::Sonix::new(link, hid, reporter)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (Arc<Shared>, impl Fn(&str) -> Reporter, Receiver<String>) {
        let (tx, rx) = channel();
        let shared = Arc::new(Shared { state: Mutex::default(), sink: Arc::new(move |e| {
            let _ = tx.send(match e {
                Event::Changed => "changed".into(),
                Event::Device { device, before, .. } => format!("{} {}->{}", device.id, before.map_or("none".into(), |b| b.connected.to_string()), device.connected),
            });
        }) });
        let s = shared.clone();
        (shared, move |key: &str| Reporter { shared: s.clone(), owner: Owner { key: key.into(), usb: "".into() }, closed: Arc::default() }, rx)
    }

    fn device(id: &str, name: &str) -> Device { Device { id: id.into(), name: name.into(), kind: Kind::Headset, connected: true, battery: Some(50), charging: false } }

    #[test]
    fn news_once() {
        let (shared, reporter, events) = setup();
        let r = reporter("a");
        r.report(device("corsair:VOID", "VOID"));
        r.report(device("corsair:VOID", "VOID"));
        r.report(Device { connected: false, ..device("corsair:VOID", "VOID") });
        shared.drop_owned(|key| key == "a");
        r.closed.store(true, SeqCst);
        r.report(device("corsair:VOID", "VOID"));
        assert_eq!(events.try_iter().collect::<Vec<_>>(),
            ["corsair:VOID none->true", "changed", "corsair:VOID true->false", "changed", "corsair:VOID false->false", "changed"]);
        assert!(lock(&shared.state).devices.is_empty());
    }

    #[test]
    fn copies_give_way() {
        let (shared, reporter, events) = setup();
        let (own, hub) = (reporter("a"), reporter(HUB));
        hub.report(device("batteryhub:c", "Corsair VOID"));
        own.report(device("corsair:VOID", "VOID"));
        hub.report(device("batteryhub:c", "Corsair VOID"));
        assert_eq!(lock(&shared.state).devices.keys().collect::<Vec<_>>(), ["corsair:VOID"]);
        assert_eq!(events.try_iter().count(), 4);
    }

    #[test]
    fn a_device_seen_by_two_receivers_stays() {
        let (shared, reporter, _events) = setup();
        reporter("cable").report(device("logitech:PRO", "PRO"));
        reporter("air").report(device("logitech:PRO", "PRO"));
        shared.drop_owned(|key| key == "cable");
        assert_eq!(lock(&shared.state).devices.len(), 1);
    }

    #[test]
    fn brands() {
        let hid = |vendor, page, usage, output| Interface { vendor, page, usage, output, ..Default::default() };
        assert!(known(&[hid(LOGITECH, 0xFF00, 1, 7), hid(LOGITECH, 0xFF00, 2, 20)]));
        assert!(!known(&[hid(LOGITECH, 0xFF00, 1, 7)]));
        assert!(known(&[hid(SONIX, 0xFF60, 0x61, 33)]));
        assert!(!known(&[hid(SONIX, 0xFF60, 0x61, 65)])); // an Apple device
        assert!(!known(&[]));
    }
}
