// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The brightness of every monitor that can be told: over the monitor's cable (DDC/CI), or for a laptop's own panel
//! through WMI. A screen that shows HDR takes no orders over its cable: there Windows' own brightness of ordinary
//! content is moved, as its settings do. These calls take a tenth of a second each, so while a slider is dragged only the newest value is
//! sent. Read at the start, when the monitors change or wake, and when a laptop's brightness keys are used.
mod panel;

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering::SeqCst},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Devices::Display::*,
        Foundation::{ERROR_SUCCESS, HANDLE, LPARAM, LUID, RECT},
        Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW},
        System::{
            Com::{COINIT_MULTITHREADED, CoInitializeEx},
            SystemServices::{GUID_CONSOLE_DISPLAY_STATE, GUID_VIDEO_CURRENT_MONITOR_BRIGHTNESS},
        },
        UI::WindowsAndMessaging::WM_DISPLAYCHANGE,
    },
    core::BOOL,
};
use zei_core::Sink;

use crate::sys::{Arrivals, PowerNews, lock, text, thread, until};
use panel::Panels;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Monitor {
    /// The same as long as it stays on the same socket.
    pub id: String,
    /// "DELL U2723QE"; may be empty for a laptop's panel.
    pub name: String,
    /// The laptop's own.
    pub internal: bool,
    pub percent: u8,
}

/// The list of monitors changed, or the brightness of one by itself (not by `set`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Changed;

#[derive(Default)]
struct Shared {
    list: Vec<Monitor>,
    /// What was asked for and isn't sent yet: only the newest value of each.
    wanted: HashMap<String, u8>,
}

pub struct Brightness { orders: Sender<Msg>, shared: Arc<Mutex<Shared>> }

enum Msg { Set, Read, Monitors, Quit }

impl Brightness {
    pub fn start(sink: Sink<Changed>) -> Brightness {
        let (orders, inbox) = channel();
        let shared = Arc::new(Mutex::default());
        let (outbox, s) = (orders.clone(), shared.clone());
        thread("brightness", move || Worker { shared: s, sink, screens: Vec::new(), panels: None, keys: None, outbox, set: None }.run(&inbox));
        Brightness { orders, shared }
    }

    /// Every message of a hidden top-level window.
    pub fn message(&self, msg: u32, _wparam: usize, _lparam: isize) {
        if msg == WM_DISPLAYCHANGE { let _ = self.orders.send(Msg::Monitors); }
    }

    /// The monitors whose brightness can be set, the laptop's own first.
    pub fn list(&self) -> Vec<Monitor> { lock(&self.shared).list.clone() }

    /// As often as a slider moves.
    pub fn set(&self, id: &str, percent: u8) {
        let percent = percent.min(100);
        {
            let mut shared = lock(&self.shared);
            let Some(monitor) = shared.list.iter_mut().find(|m| m.id == id) else { return };
            monitor.percent = percent;
            shared.wanted.insert(id.into(), percent);
        }
        let _ = self.orders.send(Msg::Set);
    }

    /// Reads them again: a monitor doesn't tell when its own buttons are used.
    pub fn refresh(&self) { let _ = self.orders.send(Msg::Read); }
}

impl Drop for Brightness { fn drop(&mut self) { let _ = self.orders.send(Msg::Quit); } }

/// A monitor as DDC/CI knows it.
struct Physical(HANDLE);
impl Drop for Physical { fn drop(&mut self) { let _ = unsafe { DestroyPhysicalMonitor(self.0) }; } }

enum Way { Light { adapter: LUID, target: u32 }, Cable { monitor: Physical, min: u32, max: u32 }, Panel(String) }

struct Screen { monitor: Monitor, way: Way }

struct Worker {
    shared: Arc<Mutex<Shared>>,
    sink: Sink<Changed>,
    screens: Vec<Screen>,
    panels: Option<Panels>,
    keys: Option<PowerNews>,
    outbox: Sender<Msg>,
    /// When a value was last sent.
    set: Option<Instant>,
}

/// After setting, a reading may still be the old one.
const AFTER_SET: Duration = Duration::from_secs(2);
/// A monitor plugged in or woken takes a moment to answer, and changes come in bursts.
const SETTLE: Duration = Duration::from_millis(1500);

impl Worker {
    fn run(mut self, inbox: &Receiver<Msg>) {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let (o, outbox) = (self.outbox.clone(), self.outbox.clone());
        let _arrivals = Arrivals::watch(GUID_DEVINTERFACE_MONITOR, move || { let _ = o.send(Msg::Monitors); });
        // A monitor that is asleep answers nothing: looked for again when the screens wake (0: off, 1: on, 2: dimmed).
        let before = AtomicU32::new(1);
        let _wakes = PowerNews::watch(GUID_CONSOLE_DISPLAY_STATE, move |state| if before.swap(state, SeqCst) == 0 && state != 0 { let _ = outbox.send(Msg::Monitors); });
        self.find();
        let (mut find_at, mut read_at): (Option<Instant>, Option<Instant>) = (None, None);
        // Looks left for a monitor that is there but doesn't answer yet; one without DDC/CI never will.
        let mut tries = 0;
        loop {
            match inbox.recv_timeout(until(find_at.into_iter().chain(read_at).min())) {
                Ok(Msg::Set) => while let Some((id, percent)) = self.next() { self.send(&id, percent); },
                Ok(Msg::Read) => {
                    let quiet = self.set.map_or(Instant::now(), |t| t + AFTER_SET);
                    read_at = Some(quiet.max(Instant::now() + Duration::from_millis(50)));
                }
                Ok(Msg::Monitors) => (find_at, tries) = (Some(Instant::now() + SETTLE), 2),
                Ok(Msg::Quit) | Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => {
                    if find_at.take_if(|t| *t <= Instant::now()).is_some() {
                        read_at = None;
                        if !self.find() && tries > 0 { (find_at, tries) = (Some(Instant::now() + 2 * SETTLE), tries - 1); }
                    }
                    if read_at.take_if(|t| *t <= Instant::now()).is_some() { if self.screens.is_empty() { self.find(); } else { self.read(); } }
                }
            }
        }
    }

    fn next(&self) -> Option<(String, u8)> {
        let mut shared = lock(&self.shared);
        let id = shared.wanted.keys().next()?.clone();
        shared.wanted.remove_entry(&id)
    }

    fn send(&mut self, id: &str, percent: u8) {
        if !self.write(id, percent) {
            // Its handle is no longer good (the PC slept, say): looked up again, once.
            self.find();
            self.write(id, percent);
        }
        self.set = Some(Instant::now());
    }

    fn write(&mut self, id: &str, percent: u8) -> bool {
        let Some(screen) = self.screens.iter_mut().find(|s| s.monitor.id == id) else { return false };
        let done = match &screen.way {
            Way::Light { adapter, target } => set_white(*adapter, *target, percent),
            Way::Cable { monitor, min, max } => unsafe { SetMonitorBrightness(monitor.0, from_percent(percent, *min, *max)) != 0 },
            Way::Panel(instance) => self.panels.as_ref().is_some_and(|p| p.set(instance, percent).is_ok()),
        };
        if done { screen.monitor.percent = percent; }
        done
    }

    /// Looks for the monitors afresh. False if one of them doesn't answer.
    fn find(&mut self) -> bool {
        self.screens.clear();
        let names = names();
        if names.iter().any(|n| n.internal) && self.panels.is_none() { self.panels = Panels::open().ok(); }
        let panels = self.panels.as_ref().and_then(|p| p.read().ok()).unwrap_or_default();
        for (instance, percent) in panels {
            let name = names.iter().find(|n| panel::is_same(&instance, &n.path)).or(names.iter().find(|n| n.internal));
            self.screens.push(Screen { monitor: Monitor {
                id: name.map_or(instance.clone(), |n| n.path.clone()), name: name.map_or(String::new(), |n| n.name.clone()), internal: true, percent,
            }, way: Way::Panel(instance) });
        }
        if self.keys.is_none() && !self.screens.is_empty() {
            // The laptop's brightness keys, or anybody else changing its panel.
            let outbox = self.outbox.clone();
            self.keys = PowerNews::watch(GUID_VIDEO_CURRENT_MONITOR_BRIGHTNESS, move |_| { let _ = outbox.send(Msg::Read); });
        }
        for (screen, device) in monitors() {
            // Two monitors showing the same picture are one screen with two names, in the same order.
            let mut here = names.iter().filter(|n| n.device == device);
            for physical in physicals(screen) {
                let name = here.next();
                if let Some(n) = name && let Some((adapter, target)) = n.hdr && let Some(percent) = white(adapter, target) {
                    self.screens.push(Screen { monitor: Monitor { id: n.path.clone(), name: n.name.clone(), internal: n.internal, percent }, way: Way::Light { adapter, target } });
                    continue;
                }
                if name.is_some_and(|n| n.internal) { continue; }
                let Some((min, now, max)) = read_ddc(&physical) else { continue };
                let id = name.map_or_else(|| format!("{device}:{}", self.screens.len()), |n| n.path.clone());
                self.screens.push(Screen { monitor: Monitor { id, name: name.map_or(String::new(), |n| n.name.clone()), internal: false, percent: to_percent(now, min, max) }, way: Way::Cable { monitor: physical, min, max } });
            }
        }
        self.publish();
        self.screens.len() >= names.len()
    }

    fn read(&mut self) {
        let panels = self.panels.as_ref().and_then(|p| p.read().ok()).unwrap_or_default();
        for screen in &mut self.screens {
            let now = match &screen.way {
                Way::Light { adapter, target } => white(*adapter, *target),
                Way::Cable { monitor, .. } => read_ddc(monitor).map(|(min, now, max)| to_percent(now, min, max)),
                Way::Panel(instance) => panels.iter().find(|p| p.0 == *instance).map(|p| p.1),
            };
            if let Some(now) = now { screen.monitor.percent = now; }
        }
        self.publish();
    }

    fn publish(&self) {
        let news = {
            let mut shared = lock(&self.shared);
            // A value on its way counts more than the one read.
            let list: Vec<Monitor> = self.screens.iter().map(|s| Monitor { percent: *shared.wanted.get(&s.monitor.id).unwrap_or(&s.monitor.percent), ..s.monitor.clone() }).collect();
            let news = shared.list != list;
            shared.list = list;
            news
        };
        if news { (self.sink)(Changed); }
    }
}

/// Lowest, current and highest value. A monitor misses a question now and then, so it is asked three times.
fn read_ddc(monitor: &Physical) -> Option<(u32, u32, u32)> {
    let (mut min, mut now, mut max) = (0, 0, 0);
    for attempt in 0..3 {
        if attempt > 0 { std::thread::sleep(Duration::from_millis(60)); }
        if unsafe { GetMonitorBrightness(monitor.0, &mut min, &mut now, &mut max) } != 0 && max > min { return Some((min, now, max)); }
    }
    None
}

fn to_percent(now: u32, min: u32, max: u32) -> u8 { ((now.clamp(min, max) - min) as f32 * 100.0 / (max - min) as f32).round() as u8 }
fn from_percent(percent: u8, min: u32, max: u32) -> u32 { min + (percent as f32 * (max - min) as f32 / 100.0).round() as u32 }

fn physicals(screen: HMONITOR) -> Vec<Physical> {
    let mut n = 0;
    unsafe {
        if GetNumberOfPhysicalMonitorsFromHMONITOR(screen, &mut n).is_err() || n == 0 { return Vec::new(); }
        let mut list = vec![PHYSICAL_MONITOR::default(); n as usize];
        if GetPhysicalMonitorsFromHMONITOR(screen, &mut list).is_err() { return Vec::new(); }
        list.iter().map(|m| Physical(m.hPhysicalMonitor)).collect()
    }
}

/// Every screen with its device name ("\\.\DISPLAY1").
fn monitors() -> Vec<(HMONITOR, String)> {
    unsafe extern "system" fn each(screen: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        let mut info = MONITORINFOEXW { monitorInfo: MONITORINFO { cbSize: size_of::<MONITORINFOEXW>() as u32, ..Default::default() }, ..Default::default() };
        unsafe {
            if GetMonitorInfoW(screen, (&raw mut info).cast()).as_bool() { (*(list.0 as *mut Vec<(HMONITOR, String)>)).push((screen, text(&info.szDevice))); }
        }
        true.into()
    }
    let mut list = Vec::new();
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(each), LPARAM(&raw mut list as isize)) };
    list
}

struct Name { device: String, path: String, name: String, internal: bool, /** Shows HDR now: how to speak of it. */ hdr: Option<(LUID, u32)> }

fn head(r#type: DISPLAYCONFIG_DEVICE_INFO_TYPE, size: usize, adapter: LUID, id: u32) -> DISPLAYCONFIG_DEVICE_INFO_HEADER { DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type, size: size as u32, adapterId: adapter, id } }

/// Whether HDR is on there. Colours that are only managed (without HDR) count as off.
fn shows_hdr(adapter: LUID, target: u32) -> bool {
    let mut c = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO { header: head(DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO, size_of::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>(), adapter, target), ..Default::default() };
    unsafe { DisplayConfigGetDeviceInfo(&mut c.header) == 0 && c.Anonymous.value & 0b110 == 0b010 }
}

/// White is 80 nits at 1000. Windows' slider goes from there to 480.
fn to_white(percent: u8) -> u32 { 1000 + percent.min(100) as u32 * 50 }
fn from_white(level: u32) -> u8 { ((level.clamp(1000, 6000) - 1000 + 25) / 50) as u8 }
fn white(adapter: LUID, target: u32) -> Option<u8> {
    let mut w = DISPLAYCONFIG_SDR_WHITE_LEVEL { header: head(DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL, size_of::<DISPLAYCONFIG_SDR_WHITE_LEVEL>(), adapter, target), ..Default::default() };
    (unsafe { DisplayConfigGetDeviceInfo(&mut w.header) } == 0).then(|| from_white(w.SDRWhiteLevel))
}
/// The way Windows' settings do it; it has no name in the headers.
fn set_white(adapter: LUID, target: u32, percent: u8) -> bool {
    #[repr(C)]
    struct Set { header: DISPLAYCONFIG_DEVICE_INFO_HEADER, level: u32, last: u8 }
    let s = Set { header: head(DISPLAYCONFIG_DEVICE_INFO_TYPE(0xFFFF_FFEEu32 as i32), size_of::<Set>(), adapter, target), level: to_white(percent), last: 1 };
    unsafe { DisplayConfigSetDeviceInfo(&s.header) == 0 }
}

/// What each monitor in use is called, and on which screen it is.
fn names() -> Vec<Name> {
    let (mut n, mut m) = (0, 0);
    unsafe {
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut n, &mut m) != ERROR_SUCCESS { return Vec::new(); }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); n as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); m as usize];
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut n, paths.as_mut_ptr(), &mut m, modes.as_mut_ptr(), None) != ERROR_SUCCESS { return Vec::new(); }
        paths[..n as usize].iter().filter_map(|p| {
            let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME { header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32, adapterId: p.sourceInfo.adapterId, id: p.sourceInfo.id,
            }, ..Default::default() };
            let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME { header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32, adapterId: p.targetInfo.adapterId, id: p.targetInfo.id,
            }, ..Default::default() };
            if DisplayConfigGetDeviceInfo(&mut source.header) != 0 || DisplayConfigGetDeviceInfo(&mut target.header) != 0 { return None; }
            let (adapter, id) = (p.targetInfo.adapterId, p.targetInfo.id);
            Some(Name {
                hdr: shows_hdr(adapter, id).then_some((adapter, id)),
                device: text(&source.viewGdiDeviceName), path: text(&target.monitorDevicePath), name: text(&target.monitorFriendlyDeviceName),
                internal: matches!(target.outputTechnology, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED),
            })
        }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_of_hdr() {
        assert_eq!((to_white(0), to_white(100), from_white(1000), from_white(6000), from_white(2500), from_white(0)), (1000, 6000, 0, 100, 30, 0));
        assert!((0..=100).all(|p| from_white(to_white(p)) == p));
        // Asks every screen of this PC; whatever the answer, it has to be one.
        for n in names() { if let Some((a, t)) = n.hdr { assert!(white(a, t).is_some()); } }
    }

    #[test]
    fn percents() {
        assert_eq!([(0, 0, 100), (75, 0, 100), (100, 0, 100), (30, 20, 70), (300, 0, 255)].map(|(n, a, b)| to_percent(n, a, b)), [0, 75, 100, 20, 100]);
        assert_eq!([(0, 0, 100), (50, 0, 255), (100, 20, 70), (20, 20, 70)].map(|(p, a, b)| from_percent(p, a, b)), [0, 128, 70, 30]);
        for p in 0..=100 { assert_eq!(to_percent(from_percent(p, 0, 255), 0, 255), p); }
    }

    #[test]
    fn only_the_newest_value_is_kept() {
        let (orders, inbox) = channel();
        let shared = Mutex::new(Shared { list: vec![Monitor { id: "a".into(), ..Default::default() }], ..Default::default() });
        let b = Brightness { orders, shared: Arc::new(shared) };
        for p in [10, 20, 130] { b.set("a", p); }
        b.set("unknown", 5);
        assert_eq!((b.list()[0].percent, inbox.try_iter().count()), (100, 3));
        assert_eq!(lock(&b.shared).wanted, HashMap::from([("a".into(), 100)]));
    }
}
