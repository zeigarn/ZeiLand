// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Wi-Fi: its switch, the network it is on, the networks around, joining and leaving them; and the cable. Windows
//! tells of every change; nothing is polled.
//!
//! Since Windows 11 24H2 the networks around tell where the PC is, so listing them needs the user's consent to the
//! location: Windows asks once per program, at the first `scan`. Until then, and if it is refused, the network the
//! PC is on is still known by name, but not its signal nor the list.
mod api;
mod profile;

#[cfg(test)]
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use std::{
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    time::{Duration, Instant},
};

use windows::{
    Devices::Radios::RadioKind,
    Foundation::TypedEventHandler,
    Security::Authorization::AppCapabilityAccess::{AppCapability, AppCapabilityAccessStatus},
    Win32::{
        Foundation::ERROR_ACCESS_DENIED,
        NetworkManagement::Ndis::GUID_DEVINTERFACE_NET,
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
    },
    core::{GUID, HSTRING},
};
use zei_core::Sink;

pub use crate::{net::Wired, radio::Power};
pub use profile::Lock;
use crate::{
    card, net,
    radio::{self, Switch},
    sys::{Arrivals, lock, thread, until},
};
use api::{Adapter, Seen, Wlan};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Network {
    pub ssid: String,
    /// Percent.
    pub signal: u8,
    pub lock: Lock,
    /// Windows has a profile for it: it can be joined without a password.
    pub known: bool,
    pub connected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Current {
    pub ssid: String,
    /// Percent; None without the location consent.
    pub signal: Option<u8>,
}

/// The consent to the location, which the list of networks needs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Access {
    #[default]
    Allowed,
    /// Windows will ask at the first `scan`.
    Ask,
    /// Refused: ms-settings:privacy-location is where it can be given.
    Denied,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// The adapter's name; None if the PC has none.
    pub adapter: Option<String>,
    pub power: Power,
    pub current: Option<Current>,
    /// The one it is on, then the known ones, then by signal. Empty until the first `scan`.
    pub networks: Vec<Network>,
    pub access: Access,
    pub scanning: bool,
    /// The network being joined.
    pub joining: Option<String>,
    /// The network socket; None if the PC has none.
    pub wired: Option<Wired>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Locked and not known yet: ask for the password.
    NeedsPassword,
    WrongPassword,
    /// It wants an account or a certificate: Windows' own settings can do that.
    NeedsAccount,
    /// Not there, or too far away.
    OutOfReach,
    /// Windows doesn't let us.
    Denied,
    /// A code of Windows.
    Other(u32),
}

#[derive(Clone, Debug)]
pub enum Event {
    /// Anything in the state.
    Changed,
    /// The answer to `connect`: the network's name.
    Joined(String),
    Failed(String, Failure),
    /// Windows doesn't let us turn the radio on or off.
    Refused,
    /// Its driver hangs and doesn't switch the radio off, so the card was stopped: until it is turned on or Windows
    /// starts again.
    Stopped,
}

pub struct Wifi { orders: Sender<Msg>, state: Arc<Mutex<State>> }

impl Wifi {
    pub fn start(sink: Sink<Event>) -> Wifi {
        let (orders, inbox) = channel();
        let state = Arc::new(Mutex::default());
        let worker = Worker {
            outbox: orders.clone(), state: state.clone(), sink, wlan: None, switch: None, consent: None, adapter: None, all_news: false, seen: Vec::new(),
            current: None, refused: false, tries: 0, interest: None, scan_ends: None, join: None, look_at: None,
        };
        thread("wifi", move || worker.run(&inbox));
        Wifi { orders, state }
    }

    pub fn state(&self) -> State { lock(&self.state).clone() }
    pub fn set_power(&self, on: bool) { let _ = self.orders.send(Msg::Power(on)); }
    /// The list was opened: looks for networks, and keeps the list up to date for the next half a minute. (Call it
    /// again while the list stays open; not otherwise, since Windows shows the location in use.)
    pub fn scan(&self) { let _ = self.orders.send(Msg::Scan); }
    /// Joins a network: a known or an open one without a password; one that isn't in the list is taken for a hidden
    /// one. With a password a new profile is made (WPA2, WPA3), and taken back if it doesn't work.
    pub fn connect(&self, ssid: &str, password: Option<&str>) { let _ = self.orders.send(Msg::Connect(ssid.into(), password.map(Into::into))); }
    pub fn disconnect(&self) { let _ = self.orders.send(Msg::Disconnect); }
    /// Windows no longer knows it, nor its password.
    pub fn forget(&self, ssid: &str) { let _ = self.orders.send(Msg::Forget(ssid.into())); }
}

impl Drop for Wifi { fn drop(&mut self) { let _ = self.orders.send(Msg::Quit); } }

enum Msg {
    Power(bool), Scan, Connect(String, Option<String>), Disconnect, Forget(String), Quit,
    /// Something about the connection changed: look again.
    Look,
    /// Something about the cable or the internet did.
    Cable,
    /// An adapter came or went, or the service that knows them started.
    Adapters,
    Scanned,
    Signal(GUID, u8),
    /// The end of an attempt to join, by anyone; the reason is 0 if it worked.
    Joined { profile: String, reason: u32 },
    Consent,
}

struct Join {
    ssid: String,
    profile: String,
    /// The profile was made for this: taken back if it doesn't work.
    made: bool,
    by: Instant,
}

const INTEREST: Duration = Duration::from_secs(30);

struct Worker {
    outbox: Sender<Msg>,
    state: Arc<Mutex<State>>,
    sink: Sink<Event>,
    wlan: Option<Wlan>,
    switch: Option<Switch>,
    consent: Option<AppCapability>,
    adapter: Option<Adapter>,
    /// News of the signal and the radio are coming too.
    all_news: bool,
    seen: Vec<Seen>,
    /// The network it is on, and on which adapter. Asked for only when that may have changed: Windows shows each such
    /// question as a use of the location.
    current: Option<(GUID, Current)>,
    /// Windows refused although the consent looked given.
    refused: bool,
    /// How often it is still looked for the radio of a card that has just come.
    tries: u8,
    /// Somebody is looking at the list, until then.
    interest: Option<Instant>,
    scan_ends: Option<Instant>,
    join: Option<Join>,
    look_at: Option<Instant>,
}

impl Worker {
    fn run(mut self, inbox: &Receiver<Msg>) {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }; // for the network list
        let post = |msg: fn() -> Msg| { let o = self.outbox.clone(); move || { let _ = o.send(msg()); } };
        let _cable = net::Watch::start(post(|| Msg::Cable));
        let _adapters = Arrivals::watch(GUID_DEVINTERFACE_NET, post(|| Msg::Adapters));
        self.consent = AppCapability::Create(&HSTRING::from("wiFiControl")).ok();
        if let Some(c) = &self.consent {
            let changed = post(|| Msg::Consent);
            let _ = c.AccessChanged(&TypedEventHandler::new(move |_, _| { changed(); Ok(()) }));
        }
        self.open();
        self.look();
        loop {
            let first = match inbox.recv_timeout(until([self.look_at, self.scan_ends, self.join.as_ref().map(|j| j.by)].into_iter().flatten().min())) {
                Ok(msg) => Some(msg),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            for msg in first.into_iter().chain(inbox.try_iter()) { if !self.handle(msg) { return; } }
            let now = Instant::now();
            if self.scan_ends.is_some_and(|t| t <= now) { self.scan_ends = None; self.soon(0); }
            if self.join.as_ref().is_some_and(|j| j.by <= now) { self.joined(Err(Failure::OutOfReach)); }
            if self.look_at.is_some_and(|t| t <= now) { self.look(); }
        }
    }

    /// A look a moment from now, so a burst of news makes one.
    fn soon(&mut self, ms: u64) {
        let at = Instant::now() + Duration::from_millis(ms);
        self.look_at = Some(self.look_at.map_or(at, |t| t.min(at)));
    }

    fn handle(&mut self, msg: Msg) -> bool {
        match msg {
            Msg::Quit => return false,
            Msg::Look => { self.current = None; self.soon(150); }
            Msg::Cable => self.soon(150),
            Msg::Adapters => { self.open(); (self.current, self.tries) = (None, 8); self.soon(500); }
            Msg::Consent => { (self.refused, self.current) = (false, None); if self.interested() { self.scan(); } self.soon(0); }
            Msg::Signal(adapter, percent) => if let Some((on, current)) = &mut self.current && *on == adapter && current.signal.is_some() {
                current.signal = Some(percent);
                self.soon(150);
            },
            Msg::Power(on) => { if !self.set_power(on) { (self.sink)(Event::Refused); } self.soon(0); }
            Msg::Scan => { self.interest = Some(Instant::now() + INTEREST); self.scan(); self.soon(0); }
            Msg::Scanned => { self.scan_ends = None; self.soon(0); }
            Msg::Connect(ssid, password) => {
                self.join = None;
                match self.begin(&ssid, password.as_deref()) { Ok(join) => self.join = Some(join), Err(why) => (self.sink)(Event::Failed(ssid, why)) }
                self.soon(0);
            }
            Msg::Joined { profile, reason } => {
                if self.join.as_ref().is_some_and(|j| j.profile == profile) { self.joined(if reason == 0 { Ok(()) } else { Err(api::why(reason)) }); }
                self.current = None;
                self.soon(150);
            }
            Msg::Disconnect => { if let Some((wlan, id)) = self.on() { let _ = wlan.disconnect(id); } }
            Msg::Forget(ssid) => {
                if let Some((wlan, id)) = self.on() && let Some(profile) = self.profile(&ssid) { let _ = wlan.forget(id, &profile); }
                self.soon(150);
            }
        }
        true
    }

    fn on(&self) -> Option<(&Wlan, GUID)> { self.wlan.as_ref().zip(self.adapter.as_ref().map(|a| a.id)) }

    fn interested(&self) -> bool { self.interest.is_some_and(|t| t > Instant::now()) }

    fn open(&mut self) {
        if self.wlan.is_none() {
            let outbox = self.outbox.clone();
            self.wlan = Wlan::open(move |msg| { let _ = outbox.send(msg); }).ok();
            self.all_news = false;
        }
        let outbox = self.outbox.clone();
        self.switch = Switch::find(RadioKind::WiFi, move || { let _ = outbox.send(Msg::Look); });
    }

    fn access(&self) -> Access {
        if self.refused { return Access::Denied; }
        // Older Windows knows no such consent.
        match self.consent.as_ref().and_then(|c| c.CheckAccess().ok()) {
            Some(AppCapabilityAccessStatus::UserPromptRequired) => Access::Ask,
            Some(AppCapabilityAccessStatus::DeniedByUser | AppCapabilityAccessStatus::DeniedBySystem) => Access::Denied,
            _ => Access::Allowed,
        }
    }

    fn set_power(&mut self, on: bool) -> bool {
        if on {
            if self.adapter.is_none() { return self.run_cards(true) && self.comes_back(); }
            return self.switch.as_ref().is_some_and(|s| s.set(true, Duration::from_secs(12)).is_ok());
        }
        if self.radio_off() { return true; }
        // The driver said yes and stayed on: it hangs. The card is stopped, and obeys again once it was started anew.
        if radio::power(&self.switch) == Power::On && self.run_cards(false) {
            self.switch = None;
            (self.sink)(Event::Stopped);
            return true;
        }
        // A part of the card did go off, and would stay so.
        if let Some((wlan, id)) = self.on() { wlan.whole(id); }
        false
    }

    fn radio_off(&self) -> bool {
        #[cfg(test)]
        if tests::HANGS.load(Relaxed) > 0 { tests::HANGS.fetch_sub(1, Relaxed); return false; }
        self.switch.as_ref().is_some_and(|s| s.set(false, Duration::from_secs(3)).is_ok())
    }

    /// Needs administrator rights.
    fn run_cards(&self, on: bool) -> bool {
        let cards: Vec<_> = card::wifi().into_iter().filter(|c| c.stopped == on).collect();
        !cards.is_empty() && cards.iter().all(|c| c.run(on).is_ok())
    }

    /// A card that was started needs a few seconds until its radio is there, and nobody says when it is.
    fn comes_back(&mut self) -> bool {
        for _ in 0..40 {
            self.open();
            if radio::power(&self.switch) == Power::On { return true; }
            std::thread::sleep(Duration::from_millis(250));
        }
        self.switch.as_ref().is_some_and(|s| s.set(true, Duration::from_secs(5)).is_ok())
    }

    /// This may be the call Windows asks the user about; the answer comes as news of the consent.
    fn scan(&mut self) {
        let Some((wlan, id)) = self.on() else { return };
        let begun = wlan.scan(id);
        if begun == Err(ERROR_ACCESS_DENIED) && self.access() == Access::Allowed { self.refused = true; }
        // Drivers are done within four seconds; the end is told, but not by every one of them.
        self.scan_ends = begun.is_ok().then(|| Instant::now() + Duration::from_secs(6));
    }

    /// The profile of a known network, by the name it goes by in the list.
    fn profile(&self, ssid: &str) -> Option<String> {
        if let Some(seen) = self.seen.iter().find(|s| s.profile.is_some() && name(&s.ssid) == ssid) { return seen.profile.clone(); }
        // Not in the list, or there is none: Windows names a profile after its network.
        let (wlan, id) = self.on()?;
        wlan.profiles(id).ok()?.into_iter().find(|p| p == ssid)
    }

    fn begin(&self, ssid: &str, password: Option<&str>) -> Result<Join, Failure> {
        let (wlan, id) = self.on().ok_or(Failure::OutOfReach)?;
        let seen = self.seen.iter().filter(|s| name(&s.ssid) == ssid).max_by_key(|s| s.signal);
        let (profile, made) = match (self.profile(ssid), password) {
            (Some(profile), None) => (profile, false),
            (known, password) => {
                let kind = seen.map_or(Lock::Password, |s| profile::lock_of(s.secured, s.auth));
                match (kind, password) {
                    (Lock::Account, _) => return Err(Failure::NeedsAccount),
                    (Lock::Password, None) => return Err(Failure::NeedsPassword),
                    (Lock::Password, Some(p)) if !profile::is_password(p) => return Err(Failure::WrongPassword),
                    _ => {}
                }
                let raw = seen.map_or(ssid.as_bytes(), |s| &s.ssid);
                wlan.save(id, &api::new_profile(raw, seen, password.filter(|_| kind == Lock::Password)))?;
                let profile = profile::name(raw);
                let made = known.is_none_or(|k| k != profile);
                (profile, made)
            }
        };
        if let Err(e) = wlan.connect(id, &profile, seen.is_none()) {
            if made { let _ = wlan.forget(id, &profile); }
            return Err(api::refused(e));
        }
        Ok(Join { ssid: ssid.into(), profile, made, by: Instant::now() + Duration::from_secs(40) })
    }

    fn joined(&mut self, how: Result<(), Failure>) {
        let Some(join) = self.join.take() else { return };
        if how.is_err() && join.made && let Some((wlan, id)) = self.on() { let _ = wlan.forget(id, &join.profile); }
        self.soon(0);
        (self.sink)(match how { Ok(()) => Event::Joined(join.ssid), Err(why) => Event::Failed(join.ssid, why) });
    }

    /// Reads everything again.
    fn look(&mut self) {
        self.look_at = None;
        let mut state = State { wired: net::wired(), joining: self.join.as_ref().map(|j| j.ssid.clone()), scanning: self.scan_ends.is_some(), ..Default::default() };
        let adapters = self.wlan.as_ref().map(|w| w.adapters());
        // The service stopped: the next adapter that comes starts it again.
        if matches!(adapters, Some(Err(_))) { self.wlan = None; }
        // Some drivers show more than one; the one in use, or else the first, is the one to talk about.
        let adapters = adapters.and_then(Result::ok).unwrap_or_default();
        self.adapter = adapters.iter().find(|a| a.connected).or(adapters.first()).cloned();
        state.access = self.access();
        state.power = radio::power(&self.switch);
        let mut late = false;
        if let (Some(wlan), Some(adapter)) = (&self.wlan, &self.adapter) {
            let id = adapter.id;
            state.adapter = Some(adapter.name.clone());
            if state.power == Power::Absent {
                state.power = wlan.power(id).unwrap_or(Power::Off);
                if self.tries > 0 { late = true; }
            }
            let allowed = state.access == Access::Allowed;
            if allowed != self.all_news && (!allowed || wlan.listen(true).is_ok()) { self.all_news = allowed; }
            if !adapter.connected { self.current = None; }
            else if self.current.as_ref().is_none_or(|c| c.0 != id) {
                let current = if allowed { wlan.current(id) } else { Err(ERROR_ACCESS_DENIED) };
                if allowed && current == Err(ERROR_ACCESS_DENIED) { (self.refused, state.access) = (true, Access::Denied); }
                self.current = match current {
                    Ok((ssid, signal)) => Some(Current { ssid: name(&ssid), signal: Some(signal) }),
                    Err(_) => net::network_name(id).map(|ssid| Current { ssid, signal: None }),
                }.map(|c| (id, c));
            }
            state.current = self.current.as_ref().map(|c| c.1.clone());
            // Only read while somebody looks at it, and not before Windows may ask.
            if state.power != Power::On || state.access == Access::Denied { self.seen.clear(); }
            else if allowed && self.interest.is_some_and(|t| t > Instant::now()) && let Ok(seen) = wlan.seen(id) { self.seen = seen; }
        } else {
            self.seen.clear();
            // Not there, but in the PC: it was stopped, and can be started.
            if let Some(c) = card::wifi().into_iter().find(|c| c.stopped) { (state.adapter, state.power) = (Some(c.name), Power::Off); }
        }
        if late { self.tries -= 1; self.open(); self.soon(700); }
        state.networks = networks(&self.seen, state.current.as_ref());
        let news = { let mut old = lock(&self.state); let news = *old != state; *old = state; news };
        if news { (self.sink)(Event::Changed); }
    }
}

/// A name as it is shown; it is made of any bytes.
fn name(ssid: &[u8]) -> String { String::from_utf8_lossy(ssid).into_owned() }

/// The list to show: every name once, though Windows lists a network again for each profile it has.
fn networks(seen: &[Seen], current: Option<&Current>) -> Vec<Network> {
    let mut list: Vec<Network> = Vec::new();
    for s in seen {
        let ssid = name(&s.ssid);
        if ssid.trim_matches(['\0', ' ']).is_empty() { continue; } // hidden
        let connected = current.map_or(s.connected, |c| c.ssid == ssid);
        let network = Network { lock: profile::lock_of(s.secured, s.auth), signal: s.signal, known: s.profile.is_some(), connected, ssid };
        match list.iter_mut().find(|n| n.ssid == network.ssid) {
            Some(n) => { (n.signal, n.known) = (n.signal.max(network.signal), n.known || network.known); n.connected |= network.connected; }
            None => list.push(network),
        }
    }
    list.sort_by_cached_key(|n| (!n.connected, !n.known, 100 - n.signal, n.ssid.to_lowercase()));
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::NetworkManagement::WiFi::*;

    /// So many times the driver is taken to hang.
    pub static HANGS: AtomicU8 = AtomicU8::new(0);

    fn seen(ssid: &str, signal: u8, profile: Option<&str>) -> Seen {
        Seen { ssid: ssid.into(), signal, secured: true, connected: false, auth: DOT11_AUTH_ALGO_RSNA_PSK, cipher: DOT11_CIPHER_ALGO_CCMP, profile: profile.map(Into::into) }
    }

    /// Off and on as the user does it, with the card of this PC: as it is, then with a driver that hangs, which needs
    /// administrator rights.
    #[test]
    #[ignore]
    fn off_and_on() {
        let (tx, news) = channel();
        let tx = Mutex::new(tx);
        let wifi = Wifi::start(Arc::new(move |e| { let _ = lock(&tx).send(e); }));
        let hear = |ms: u64, enough: &dyn Fn(&Event, Power) -> bool| {
            let t = Instant::now();
            while let Ok(e) = news.recv_timeout(Duration::from_millis(ms).saturating_sub(t.elapsed())) {
                let p = wifi.state().power;
                println!("  {:>5} ms: {}, power {p:?}", t.elapsed().as_millis(), match &e { Event::Changed => "changed", Event::Refused => "REFUSED", Event::Stopped => "card stopped", _ => "other" });
                if enough(&e, p) { return; }
            }
        };
        hear(3000, &|_, p| p == Power::On);
        for (on, hangs) in [(false, 0), (true, 0), (false, 1), (true, 0), (false, 0), (true, 0)] {
            println!("to be on: {on}, hangs {hangs}");
            HANGS.store(hangs, Relaxed);
            wifi.set_power(on);
            if (wifi.state().power == Power::On) != on { hear(20_000, &|e, p| matches!(e, Event::Refused) || (p == Power::On) == on); }
            std::thread::sleep(Duration::from_millis(1500));
            println!("  then: {:?}{}", wifi.state().power, if (wifi.state().power == Power::On) == on { "" } else { "  NOT AS ASKED" });
        }
    }

    #[test]
    fn each_network_once() {
        let all = [seen("b", 90, None), seen("a", 40, Some("a")), seen("a", 60, None), seen("", 99, None), seen("c", 30, None), seen("d", 20, Some("d 2"))];
        let list = networks(&all, Some(&Current { ssid: "c".into(), signal: Some(30) }));
        assert_eq!(list.iter().map(|n| (&*n.ssid, n.signal, n.known, n.connected)).collect::<Vec<_>>(),
            [("c", 30, false, true), ("a", 60, true, false), ("d", 20, true, false), ("b", 90, false, false)]);
        assert!(list.iter().all(|n| n.lock == Lock::Password));
    }
}
