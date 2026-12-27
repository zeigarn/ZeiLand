// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Bluetooth: its switch, the paired devices, whether each is connected and how full its battery is when Windows
//! knows it (the number its own Settings show). Everything comes from Windows' device watchers as it changes;
//! nothing is polled and no search is ever started.
mod audio;
mod kinds;

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    time::{Duration, Instant},
};

use windows::{
    Devices::{
        Bluetooth::{BluetoothAdapter, BluetoothDevice, BluetoothLEDevice},
        Enumeration::{DeviceInformation, DeviceInformationKind, DeviceInformationUpdate, DeviceWatcher},
        Radios::RadioKind,
    },
    Foundation::{IPropertyValue, TypedEventHandler},
    core::{GUID, HSTRING, IInspectable, Interface, Result},
};
use windows_collections::{IIterable, IMapView};
use zei_core::Sink;

pub use crate::radio::Power;
use crate::{
    radio::{self, Switch},
    sys::{lock, thread, until},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind { Headphones, Speaker, Mouse, Keyboard, Controller, Phone, Computer, Watch, #[default] Other }

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Device {
    /// Its container, as a sound output of the same device has it too: "{xxxxxxxx-...}", lower case.
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub connected: bool,
    /// Percent; None when it is off or doesn't say.
    pub battery: Option<u8>,
}

impl Device {
    /// Windows can connect and disconnect sound devices on request; the others connect by themselves.
    pub fn switchable(&self) -> bool { matches!(self.kind, Kind::Headphones | Kind::Speaker) }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State { pub power: Power, pub devices: Vec<Device> }

#[derive(Clone, Debug)]
pub enum Event {
    /// The switch, the list or a reading in it.
    Changed,
    /// A paired device connected or disconnected (not told for those that were there at the start).
    Connection(Device),
    /// The answer to `connect` / `disconnect` when it didn't work: the device's id.
    Failed(String),
    /// Windows doesn't let us turn the radio on or off.
    Refused,
}

pub struct Bluetooth { orders: Sender<Msg>, state: Arc<Mutex<State>> }

impl Bluetooth {
    pub fn start(sink: Sink<Event>) -> Bluetooth {
        let (orders, inbox) = channel();
        let state = Arc::new(Mutex::default());
        let worker = Worker {
            outbox: orders.clone(), state: state.clone(), sink, switch: None, watchers: Vec::new(), round: 0, ends: HashMap::new(), batteries: HashMap::new(),
            listed: 0, restart: None, wanted: Vec::new(),
        };
        thread("bluetooth", move || worker.run(&inbox));
        Bluetooth { orders, state }
    }

    pub fn state(&self) -> State { lock(&self.state).clone() }
    pub fn set_power(&self, on: bool) { let _ = self.orders.send(Msg::Power(on)); }
    /// For a `switchable` device: it is asked to connect, as Windows' own sound settings do.
    pub fn connect(&self, id: &str) { let _ = self.orders.send(Msg::Want(id.into(), true)); }
    pub fn disconnect(&self, id: &str) { let _ = self.orders.send(Msg::Want(id.into(), false)); }
}

impl Drop for Bluetooth { fn drop(&mut self) { let _ = self.orders.send(Msg::Quit); } }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source { Classic, LowEnergy, Battery, Adapter }

const SOURCES: [Source; 4] = [Source::Classic, Source::LowEnergy, Source::Battery, Source::Adapter];

enum Msg {
    Power(bool), Want(String, bool), Quit,
    /// The radio was switched.
    Switched,
    /// No driver took the request to connect or disconnect this device.
    Untaken(String),
    Found(Source, String, Facts),
    Lost(Source, String),
    Listed(Source),
    /// A watcher of this round gave up (the Bluetooth service restarted, say).
    Ended(u32),
}

/// What a watcher told of a device; an update tells only what changed.
#[derive(Clone, Debug, Default, PartialEq)]
struct Facts {
    name: Option<String>,
    container: Option<GUID>,
    connected: Option<bool>,
    major: Option<u16>,
    minor: Option<u16>,
    appearance: Option<u16>,
    /// Some(None): no longer known.
    battery: Option<Option<u8>>,
}

const CONTAINER: &str = "System.Devices.ContainerId";
const AEP_CONTAINER: &str = "System.Devices.Aep.ContainerId";
const CONNECTED: &str = "System.Devices.Aep.IsConnected";
const MAJOR: &str = "System.Devices.Aep.Bluetooth.Cod.Major";
const MINOR: &str = "System.Devices.Aep.Bluetooth.Cod.Minor";
const APPEARANCE: &str = "System.Devices.Aep.Bluetooth.Le.Appearance";
const NAME: &str = "System.ItemNameDisplay";
/// DEVPKEY_Bluetooth_Battery: the percentage the device last reported over Bluetooth.
const BATTERY: &str = "{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2";

impl Facts {
    fn read(map: &IMapView<HSTRING, IInspectable>) -> Facts {
        let there = |name: &str| map.HasKey(&HSTRING::from(name)).unwrap_or(false);
        let value = |name: &str| map.Lookup(&HSTRING::from(name)).ok()?.cast::<IPropertyValue>().ok();
        let number = |name: &str| value(name)?.GetUInt16().ok();
        Facts {
            name: value(NAME).and_then(|v| v.GetString().ok()).map(|s| s.to_string_lossy()).filter(|s| !s.is_empty()),
            container: value(AEP_CONTAINER).or_else(|| value(CONTAINER)).and_then(|v| v.GetGuid().ok()).filter(|g| *g != GUID::zeroed()),
            connected: value(CONNECTED).and_then(|v| v.GetBoolean().ok()),
            major: number(MAJOR), minor: number(MINOR), appearance: number(APPEARANCE),
            battery: there(BATTERY).then(|| value(BATTERY).and_then(|v| v.GetUInt8().ok()).map(|b| b.min(100))),
        }
    }

    fn take(&mut self, new: Facts) {
        fn over<T>(old: &mut Option<T>, new: Option<T>) { if new.is_some() { *old = new; } }
        over(&mut self.name, new.name);
        over(&mut self.container, new.container);
        over(&mut self.connected, new.connected);
        over(&mut self.major, new.major);
        over(&mut self.minor, new.minor);
        over(&mut self.appearance, new.appearance);
        over(&mut self.battery, new.battery);
    }
}

struct Watch(DeviceWatcher);

impl Watch {
    fn start(source: Source, round: u32, outbox: &Sender<Msg>) -> Result<Watch> {
        crate::sys::keep_com();
        let (selector, properties, kind) = match source {
            Source::Classic => (BluetoothDevice::GetDeviceSelectorFromPairingState(true)?, vec![AEP_CONTAINER, CONNECTED, MAJOR, MINOR], DeviceInformationKind::AssociationEndpoint),
            Source::LowEnergy => (BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)?, vec![AEP_CONTAINER, CONNECTED, APPEARANCE], DeviceInformationKind::AssociationEndpoint),
            // The number is kept on one of the device's nodes, a headset's hands-free one for instance. (It can't be
            // searched for by itself: Windows takes no property without a name of its own in a selector.)
            Source::Battery => (HSTRING::from("System.Devices.DeviceInstanceId:~<\"BTH\""), vec![CONTAINER, BATTERY], DeviceInformationKind::Device),
            Source::Adapter => (BluetoothAdapter::GetDeviceSelector()?, vec![], DeviceInformationKind::DeviceInterface),
        };
        let properties: IIterable<HSTRING> = properties.into_iter().map(HSTRING::from).collect::<Vec<_>>().into();
        let watcher = DeviceInformation::CreateWatcherWithKindAqsFilterAndAdditionalProperties(&selector, &properties, kind)?;
        let o = outbox.clone();
        watcher.Added(&TypedEventHandler::new(move |_, info: windows::core::Ref<DeviceInformation>| {
            let info = info.ok()?;
            let mut facts = Facts::read(&info.Properties()?);
            facts.name = info.Name().ok().map(|n| n.to_string_lossy()).filter(|n| !n.is_empty()).or(facts.name);
            let _ = o.send(Msg::Found(source, info.Id()?.to_string_lossy(), facts));
            Ok(())
        }))?;
        let o = outbox.clone();
        watcher.Updated(&TypedEventHandler::new(move |_, info: windows::core::Ref<DeviceInformationUpdate>| {
            let info = info.ok()?;
            let _ = o.send(Msg::Found(source, info.Id()?.to_string_lossy(), Facts::read(&info.Properties()?)));
            Ok(())
        }))?;
        let o = outbox.clone();
        watcher.Removed(&TypedEventHandler::new(move |_, info: windows::core::Ref<DeviceInformationUpdate>| {
            let _ = o.send(Msg::Lost(source, info.ok()?.Id()?.to_string_lossy()));
            Ok(())
        }))?;
        let o = outbox.clone();
        watcher.EnumerationCompleted(&TypedEventHandler::new(move |_, _| { let _ = o.send(Msg::Listed(source)); Ok(()) }))?;
        let o = outbox.clone();
        watcher.Stopped(&TypedEventHandler::new(move |_, _| { let _ = o.send(Msg::Ended(round)); Ok(()) }))?;
        watcher.Start()?;
        Ok(Watch(watcher))
    }
}

impl Drop for Watch { fn drop(&mut self) { let _ = self.0.Stop(); } }

struct Worker {
    outbox: Sender<Msg>,
    state: Arc<Mutex<State>>,
    sink: Sink<Event>,
    switch: Option<Switch>,
    watchers: Vec<Watch>,
    /// How often the watchers were started: those stopped for a new round may say they ended, too.
    round: u32,
    /// The paired ends, by id: a device that speaks both kinds of Bluetooth has two.
    ends: HashMap<String, (Source, Facts)>,
    batteries: HashMap<String, Facts>,
    /// How many of the two lists of paired devices are complete: what is in them was there at the start.
    listed: u8,
    restart: Option<Instant>,
    /// Asked to connect (true) or disconnect, and until when that may take.
    wanted: Vec<(String, bool, Instant)>,
}

impl Worker {
    fn run(mut self, inbox: &Receiver<Msg>) {
        self.find_radio();
        self.watch();
        loop {
            let first = match inbox.recv_timeout(until(self.wanted.iter().map(|w| w.2).chain(self.restart).min())) {
                Ok(msg) => Some(msg),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            // A burst (the first listing, a headset with its many parts) makes one change.
            for msg in first.into_iter().chain(inbox.try_iter()) {
                match msg {
                    Msg::Quit => return,
                    Msg::Power(on) => if self.switch.as_ref().is_some_and(|s| s.set(on, Duration::from_secs(12)).is_err()) { (self.sink)(Event::Refused); },
                    Msg::Want(id, on) => self.want(id, on),
                    Msg::Switched => {}
                    Msg::Untaken(id) => { self.wanted.retain(|w| w.0 != id); (self.sink)(Event::Failed(id)); }
                    Msg::Found(Source::Battery, id, facts) => self.batteries.entry(id).or_default().take(facts),
                    Msg::Found(Source::Adapter, ..) => if self.switch.is_none() { self.find_radio(); },
                    Msg::Found(source, id, facts) => self.ends.entry(id).or_insert((source, Facts::default())).1.take(facts),
                    Msg::Lost(Source::Battery, id) => { self.batteries.remove(&id); }
                    Msg::Lost(Source::Adapter, _) => self.find_radio(),
                    Msg::Lost(_, id) => { self.ends.remove(&id); }
                    Msg::Listed(Source::Classic | Source::LowEnergy) => { self.publish(); self.listed += 1; }
                    Msg::Listed(_) => {}
                    Msg::Ended(round) => if round == self.round { self.restart = Some(Instant::now() + Duration::from_secs(5)); },
                }
            }
            if self.restart.is_some_and(|t| t <= Instant::now()) { self.restart = None; self.find_radio(); self.watch(); }
            self.publish();
        }
    }

    fn find_radio(&mut self) {
        let outbox = self.outbox.clone();
        self.switch = Switch::find(RadioKind::Bluetooth, move || { let _ = outbox.send(Msg::Switched); });
    }

    /// Starts every watcher afresh.
    fn watch(&mut self) {
        self.round += 1;
        (self.ends, self.batteries, self.listed) = Default::default();
        self.watchers = SOURCES.iter().filter_map(|s| Watch::start(*s, self.round, &self.outbox).ok()).collect();
    }

    fn publish(&mut self) {
        let new = State { power: radio::power(&self.switch), devices: devices(&self.ends, &self.batteries) };
        let mut events = Vec::new();
        {
            let mut state = lock(&self.state);
            if *state == new { drop(state); return self.settle(&new); }
            if self.listed >= 2 {
                for d in &new.devices {
                    // A device paired just now counts as off before.
                    if state.devices.iter().find(|o| o.id == d.id).is_some_and(|o| o.connected) != d.connected { events.push(Event::Connection(d.clone())); }
                }
            }
            *state = new.clone();
        }
        events.push(Event::Changed);
        for event in events { (self.sink)(event); }
        self.settle(&new);
    }

    fn want(&mut self, id: String, on: bool) {
        self.wanted.retain(|w| w.0 != id);
        self.wanted.push((id.clone(), on, Instant::now() + Duration::from_secs(15)));
        let outbox = self.outbox.clone();
        // Its own thread: the driver keeps the caller until the device has answered.
        thread("connect", move || if !audio::switch(&id, on) { let _ = outbox.send(Msg::Untaken(id)); });
    }

    /// What was asked for and has come about, or should have by now.
    fn settle(&mut self, state: &State) {
        let now = Instant::now();
        let mut late = Vec::new();
        self.wanted.retain(|(id, on, by)| {
            if state.devices.iter().any(|d| d.id == *id && d.connected == *on) { return false; }
            if *by <= now { late.push(id.clone()); }
            *by > now
        });
        for id in late { (self.sink)(Event::Failed(id)); }
    }
}

/// The paired devices, those with two ends as one, connected ones first, then by name.
fn devices(ends: &HashMap<String, (Source, Facts)>, batteries: &HashMap<String, Facts>) -> Vec<Device> {
    let mut by_container: HashMap<String, (Device, bool)> = HashMap::new();
    for (end, (source, facts)) in ends {
        let id = facts.container.map_or_else(|| end.to_lowercase(), |c| format!("{{{c:?}}}").to_lowercase());
        let name = facts.name.clone().unwrap_or_default();
        let kind = kinds::of(facts.major.zip(facts.minor), facts.appearance, &name);
        let (device, classic) = by_container.entry(id.clone()).or_insert_with(|| (Device { id, ..Default::default() }, false));
        // The classic end knows better what a headset is.
        let better = *source == Source::Classic && !*classic;
        if device.name.is_empty() || better && !name.is_empty() { device.name = name; }
        if device.kind == Kind::Other || better && kind != Kind::Other { device.kind = kind; }
        *classic |= *source == Source::Classic;
        device.connected |= facts.connected == Some(true);
        if device.battery.is_none() {
            device.battery = batteries.values().filter(|b| b.container.is_some() && b.container == facts.container).find_map(|b| b.battery.flatten());
        }
    }
    let mut list: Vec<Device> = by_container.into_values().map(|(d, _)| Device { battery: d.battery.filter(|_| d.connected), ..d }).collect();
    list.sort_by_cached_key(|d| (!d.connected, d.name.to_lowercase(), d.id.clone()));
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    fn end(source: Source, name: &str, container: u128, connected: bool, cod: Option<(u16, u16)>, appearance: Option<u16>) -> (Source, Facts) {
        (source, Facts {
            name: Some(name.into()), container: Some(GUID::from_u128(container)), connected: Some(connected),
            major: cod.map(|c| c.0), minor: cod.map(|c| c.1), appearance, battery: None,
        })
    }

    #[test]
    fn two_ends_are_one_device() {
        let ends = HashMap::from([
            ("a".to_string(), end(Source::Classic, "WH-1000XM5", 7, false, Some((4, 6)), None)),
            ("b".to_string(), end(Source::LowEnergy, "LE_WH-1000XM5", 7, true, None, Some(0))),
            ("c".to_string(), end(Source::LowEnergy, "MX Keys", 8, false, None, Some(0x3C1))),
        ]);
        let battery = |c: u128, p| Facts { container: Some(GUID::from_u128(c)), battery: Some(p), ..Default::default() };
        let batteries = HashMap::from([("x".to_string(), battery(7, Some(80))), ("y".to_string(), battery(8, Some(20)))]);
        let list = devices(&ends, &batteries);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0], Device { id: "{00000000-0000-0000-0000-000000000007}".into(), name: "WH-1000XM5".into(), kind: Kind::Headphones, connected: true, battery: Some(80) });
        assert_eq!((&*list[1].name, list[1].kind, list[1].battery), ("MX Keys", Kind::Keyboard, None)); // off: the old number says nothing
    }

    #[test]
    fn every_watcher_lists() {
        // Windows takes the selectors and gets to the end of each list, with or without a radio.
        let (outbox, inbox) = channel();
        let start = |round| SOURCES.map(|s| Watch::start(s, round, &outbox).unwrap_or_else(|e| panic!("{s:?}: {e}")));
        let watchers = start(1);
        let mut left = SOURCES.to_vec();
        while !left.is_empty() {
            if let Msg::Listed(s) = inbox.recv_timeout(Duration::from_secs(20)).expect("a list without an end") { left.retain(|l| *l != s); }
        }
        // Stopping them is no reason to start them again.
        drop(watchers);
        let _again = start(2);
        std::thread::sleep(Duration::from_millis(800));
        assert!(!inbox.try_iter().any(|m| matches!(m, Msg::Ended(2))));
    }

    #[test]
    fn updates_add_to_what_is_known() {
        let mut facts = end(Source::Classic, "Buds", 1, false, Some((4, 1)), None).1;
        facts.take(Facts { connected: Some(true), battery: Some(Some(50)), ..Default::default() });
        assert_eq!((facts.name.as_deref(), facts.connected, facts.battery), (Some("Buds"), Some(true), Some(Some(50))));
        facts.take(Facts { battery: Some(None), ..Default::default() });
        assert_eq!(facts.battery, Some(None));
    }
}
