// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! How Windows looks: dark or light, the accent colour, transparency, motion, night light; and do not disturb.
//! Night light and do not disturb have no official switch for other programs. Both are switched the way Windows
//! stores them, only when everything found there is as expected; otherwise the answer is "no" and the program can
//! open the right page of Settings instead (`open_settings`).
use std::{
    sync::{Arc, atomic::{AtomicBool, Ordering::SeqCst}},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use windows::{
    Foundation::TypedEventHandler,
    UI::Notifications::{ToastNotificationManager, ToastNotificationMode},
    Win32::{
        Foundation::{LPARAM, WPARAM},
        System::{Com::*, Registry::HKEY_CURRENT_USER},
        UI::WindowsAndMessaging::*,
    },
    core::{BOOL, GUID, HSTRING, PCWSTR, PWSTR, w},
};
use windows_core::{HRESULT, IUnknown, IUnknown_Vtbl, interface};
use zei_core::{Color, Sink, rgb};

use crate::{elevation, os::{self, reg}};

const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const DWM: &str = r"Software\Microsoft\Windows\DWM";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// Apps are dark.
    pub dark: bool,
    /// The taskbar and Start are dark.
    pub dark_system: bool,
    pub accent: Color,
    /// "Show accent colour on Start and taskbar".
    pub accent_on_bars: bool,
    pub transparency: bool,
    /// "Animation effects".
    pub animations: bool,
}

/// Quick enough for any thread.
pub fn look() -> Look {
    let setting = |name, otherwise: bool| reg::dword(HKEY_CURRENT_USER, PERSONALIZE, name).map_or(otherwise, |v| v != 0);
    let mut animations = BOOL(1);
    unsafe { let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut animations).cast()), Default::default()); }
    Look {
        dark: !setting("AppsUseLightTheme", true),
        dark_system: !setting("SystemUsesLightTheme", true),
        accent: reg::dword(HKEY_CURRENT_USER, DWM, "AccentColor").map_or(rgb(0x0078D4), from_abgr),
        accent_on_bars: setting("ColorPrevalence", false),
        transparency: setting("EnableTransparency", true),
        animations: animations.as_bool(),
    }
}

fn from_abgr(v: u32) -> Color { rgb((v & 0xFF) << 16 | (v & 0xFF00) | (v >> 16 & 0xFF)) }

/// Dark or light for apps and Windows alike, as the "Choose your mode" setting does it.
pub fn set_dark(dark: bool) {
    os::later(move || {
        for name in ["AppsUseLightTheme", "SystemUsesLightTheme"] { let _ = reg::set_dword(HKEY_CURRENT_USER, PERSONALIZE, name, !dark as u32); }
        // Everything open repaints itself on this. Each window gets a moment; a hung one is passed over.
        let what = w!("ImmersiveColorSet");
        unsafe { SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(what.0 as isize), SMTO_ABORTIFHUNG, 200, None); }
    });
}

/// Opens a page of Windows' Settings: "nightlight", "notifications", "colors", "powersleep", "bluetooth", ...
pub fn open_settings(page: &str) { elevation::open_as_user(&format!("ms-settings:{page}")); }

// ---- Night light ----

const STORE: &str = r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current";
const NIGHT: &str = r"default$windows.data.bluelightreduction.bluelightreductionstate\windows.data.bluelightreduction.bluelightreductionstate";
const NIGHT_PER_DEVICE: &str = "$windows.data.bluelightreduction.bluelightreductionstateperdevice";

/// Whether night light is on now, by hand or by its schedule. None if this Windows keeps it in a way we don't know.
pub fn night_light() -> Option<bool> { night().and_then(|(state, _)| state.on()) }

/// `done` hears whether it was switched; if not, `open_settings("nightlight")` lets the user do it.
pub fn set_night_light(on: bool, done: impl FnOnce(bool) + Send + 'static) {
    os::later(move || done(switch_night(on).is_some()));
}

/// The entry in force, and whether it is the one we know how to write. Windows 11 also has an entry for each
/// device, so far written once at setup and then left alone; should a later version start using it, it will be the
/// newer of the two.
fn night() -> Option<(Stored, bool)> {
    let read = |key: &str| Stored::parse(&reg::binary(HKEY_CURRENT_USER, &format!(r"{STORE}\{key}"), "Data")?);
    let own = read(NIGHT);
    let device = reg::subkeys(HKEY_CURRENT_USER, STORE).into_iter().filter(|k| k.ends_with(NIGHT_PER_DEVICE))
        .filter_map(|k| read(&format!(r"{k}\{}", &NIGHT_PER_DEVICE[1..]))).max_by_key(|s| s.time);
    match (own, device) {
        (Some(own), Some(device)) if device.time > own.time => Some((device, false)),
        (Some(own), _) => Some((own, true)),
        (None, device) => device.map(|d| (d, false)),
    }
}

fn switch_night(on: bool) -> Option<()> {
    let (state, ours) = night()?;
    if state.on()? == on { return Some(()); }
    if !ours { return None; }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    let new = state.switched(on, now)?;
    reg::set_binary(HKEY_CURRENT_USER, &format!(r"{STORE}\{NIGHT}"), "Data", &new.bytes()).ok()
}

/// An entry of Windows' settings store: Microsoft's Bond "compact binary", with the time of the change and the
/// setting itself packed as bytes inside. Night light is on when the inner part begins with field 0 (`10 00`);
/// everything after that is kept as it is.
#[derive(Clone, Debug, PartialEq)]
struct Stored { time: u64, inner: Vec<u8> }

const HEAD: [u8; 4] = [0x43, 0x42, 0x01, 0x00]; // "CB", version 1
const ON: [u8; 2] = [0x10, 0x00]; // field 0, a number, 0
const BY_HAND: [u8; 2] = [0xD0, 0x0A]; // field 10, a number
const WHEN: [u8; 2] = [0xC6, 0x14]; // field 20, a large number

impl Stored {
    /// Only exactly the known shape: writing it again gives the same bytes.
    fn parse(data: &[u8]) -> Option<Stored> {
        let rest = data.strip_prefix(&HEAD)?.strip_prefix(&[0x0A, 0x02, 0x01, 0x00, 0x2A, 0x06])?;
        let (time, rest) = number(rest)?;
        let (length, rest) = number(rest.strip_prefix(&[0x2A, 0x2B, 0x0E])?)?;
        let (inner, tail) = rest.split_at_checked(length as usize)?;
        let stored = Stored { time, inner: inner.to_vec() };
        (tail == [0, 0, 0] && inner.starts_with(&HEAD) && inner.len() > 4 && inner.ends_with(&[0]) && stored.bytes() == data).then_some(stored)
    }

    fn bytes(&self) -> Vec<u8> {
        let mut out = HEAD.to_vec();
        out.extend([0x0A, 0x02, 0x01, 0x00, 0x2A, 0x06]);
        push_number(&mut out, self.time);
        out.extend([0x2A, 0x2B, 0x0E]);
        push_number(&mut out, self.inner.len() as u64);
        out.extend(&self.inner);
        out.extend([0, 0, 0]);
        out
    }

    fn on(&self) -> Option<bool> {
        let fields = self.inner.get(4..)?;
        if fields.len() > 2 && fields.starts_with(&ON) { return Some(true); }
        // The upper three bits are the field's number; 0 and 1 are not fields but the end.
        (fields[0] >> 5 != 0 || fields[0] <= 1).then_some(false)
    }

    /// As Settings writes it when its own button is pressed: on (field 0), by hand (field 10), and when (field 20, in
    /// steps of 100 ns since 1601). Without the last two Windows stores it but does not act on it. What else is there stays.
    fn switched(&self, on: bool, now: u64) -> Option<Stored> {
        let was = self.on()?;
        let mut rest = &self.inner[4 + if was { ON.len() } else { 0 }..];
        if let Some(r) = rest.strip_prefix(&BY_HAND) { rest = r.get(1..)?; }
        if let Some(r) = rest.strip_prefix(&WHEN) { rest = number(r)?.1; }
        let mut inner = HEAD.to_vec();
        if on { inner.extend(ON); }
        inner.extend(BY_HAND);
        inner.push(2);
        inner.extend(WHEN);
        push_number(&mut inner, (now + 11_644_473_600) * 10_000_000);
        inner.extend(rest);
        // Windows takes the newer of two entries.
        Some(Stored { time: now.max(self.time + 1), inner })
    }
}

/// Seven bits to a byte, the lowest first; the top bit says that more follow.
fn number(data: &[u8]) -> Option<(u64, &[u8])> {
    let end = data.iter().take(9).position(|b| b & 0x80 == 0)?;
    let value = data[..=end].iter().rev().fold(0, |v, b| v << 7 | (b & 0x7F) as u64);
    Some((value, &data[end + 1..]))
}

fn push_number(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 { out.push(value as u8 | 0x80); value >>= 7; }
    out.push(value as u8);
}

// ---- Do not disturb ----

/// Whether Windows is holding notifications back. None before Windows 11 22H2, which has no way to ask. Blocks for
/// some milliseconds: `Watcher` reports it.
pub fn do_not_disturb() -> Option<bool> {
    Some(ToastNotificationManager::GetDefault().ok()?.NotificationMode().ok()? != ToastNotificationMode::Unrestricted)
}

/// `done` hears whether it was switched; if not, `open_settings("notifications")` lets the user do it.
pub fn set_do_not_disturb(on: bool, done: impl FnOnce(bool) + Send + 'static) {
    os::later(move || done(select_profile(if on { PRIORITY_ONLY } else { UNRESTRICTED }).is_some()));
}

/// The switch in the notification centre, as Windows' own parts use it. Undocumented, there since Windows 10 1803.
#[interface("6bff4732-81ec-4ffb-ae67-b6c1bc29631f")]
unsafe trait IQuietHoursSettings: IUnknown {
    unsafe fn selected(&self, profile: *mut PWSTR) -> HRESULT;
    unsafe fn select(&self, profile: PCWSTR) -> HRESULT;
}
const QUIET_HOURS: GUID = GUID::from_u128(0xf53321fa_34f8_4b7f_b9a3_361877cb94cf);
const UNRESTRICTED: &str = "Microsoft.QuietHoursProfile.Unrestricted";
const PRIORITY_ONLY: &str = "Microsoft.QuietHoursProfile.PriorityOnly";
const ALARMS_ONLY: &str = "Microsoft.QuietHoursProfile.AlarmsOnly";

fn quiet_hours() -> Option<IQuietHoursSettings> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&QUIET_HOURS, None, CLSCTX_LOCAL_SERVER).ok()
    }
}

/// The profile chosen now. Nothing unless it is one of the three there are: then the interface is the one we know.
fn profile(settings: &IQuietHoursSettings) -> Option<&'static str> {
    unsafe {
        let mut text = PWSTR::null();
        settings.selected(&mut text).ok().ok()?;
        if text.is_null() { return None; }
        let name = text.to_string();
        CoTaskMemFree(Some(text.0.cast()));
        let name = name.ok()?;
        [UNRESTRICTED, PRIORITY_ONLY, ALARMS_ONLY].into_iter().find(|known| name.eq_ignore_ascii_case(known))
    }
}

fn select_profile(wanted: &str) -> Option<()> {
    let settings = quiet_hours()?;
    let now = profile(&settings)?;
    // "Alarms only" is do not disturb too, only stricter.
    if now == wanted || (wanted == PRIORITY_ONLY && now == ALARMS_ONLY) { return Some(()); }
    let name = HSTRING::from(wanted);
    unsafe { settings.select(PCWSTR(name.as_ptr())).ok().ok()?; }
    (profile(&settings)? == wanted).then_some(())
}

// ---- Changes ----

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Look(Look),
    /// None: can't be told on this Windows.
    NightLight(Option<bool>),
    DoNotDisturb(Option<bool>),
}

/// Reports how things are, once, and then every change, until it is dropped. Sleeps in between.
pub struct Watcher(Arc<Stop>);
struct Stop { stop: AtomicBool, wake: os::Event }

impl Watcher {
    pub fn new(sink: Sink<Event>) -> windows::core::Result<Watcher> {
        let stop = Arc::new(Stop { stop: AtomicBool::new(false), wake: os::Event::new()? });
        let own = stop.clone();
        os::spawn("appearance", move || watch(&own, &sink));
        Ok(Watcher(stop))
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.0.stop.store(true, SeqCst);
        self.0.wake.set();
    }
}

fn watch(stop: &Arc<Stop>, sink: &Sink<Event>) {
    let mut keys = vec![PERSONALIZE.to_owned(), DWM.to_owned(), r"Control Panel\Desktop".to_owned()];
    keys.push(format!(r"{STORE}\{NIGHT}"));
    // Do not disturb has an event of its own, but only where Windows is new enough to register it.
    keys.extend(reg::subkeys(HKEY_CURRENT_USER, STORE).into_iter()
        .filter(|k| k.ends_with(NIGHT_PER_DEVICE) || k.ends_with("$windows.data.donotdisturb.quiethourssettings")).map(|k| format!(r"{STORE}\{k}")));
    let watched: Vec<reg::Watched> = keys.iter().filter_map(|k| reg::Watched::new(HKEY_CURRENT_USER, k)).collect();
    let handles: Vec<_> = std::iter::once(stop.wake.handle()).chain(watched.iter().map(|w| w.changed.handle())).collect();
    // Windows calls this from a thread of its own; it only wakes us.
    let own = stop.clone();
    let notifications = ToastNotificationManager::GetDefault().ok();
    let token = notifications.as_ref().and_then(|n| n.NotificationModeChanged(&TypedEventHandler::new(move |_, _| { own.wake.set(); Ok(()) })).ok());

    let mut told = (None, None, None);
    while !stop.stop.load(SeqCst) {
        let now = (look(), night_light(), do_not_disturb());
        if told.0.replace(now.0) != Some(now.0) { sink(Event::Look(now.0)); }
        if told.1.replace(now.1) != Some(now.1) { sink(Event::NightLight(now.1)); }
        if told.2.replace(now.2) != Some(now.2) { sink(Event::DoNotDisturb(now.2)); }
        let Some(first) = os::wait_any(&handles, None) else { break };
        if stop.stop.load(SeqCst) { break; }
        // Settings writes several values one after the other; look once they are all there.
        std::thread::sleep(Duration::from_millis(80));
        if first > 0 { watched[first - 1].arm(); }
    }
    if let (Some(n), Some(token)) = (notifications, token) { let _ = n.RemoveNotificationModeChanged(token); }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(text: &str) -> Vec<u8> { text.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect() }

    // As Windows 11 writes them: never switched by hand; on, with the time of the last change; per device.
    const PLAIN: &str = "43 42 01 00 0A 02 01 00 2A 06 80 A6 95 D5 06 2A 2B 0E 05 43 42 01 00 00 00 00 00";
    const LIT: &str = "43 42 01 00 0A 02 01 00 2A 06 F2 B1 E0 B4 06 2A 2B 0E 15 43 42 01 00 10 00 D0 0A 02 C6 14 B9 8B EE CF CF ED E5 ED 01 00 00 00 00";
    const DEVICE: &str = "43 42 01 00 0A 02 01 00 2A 06 C4 B3 AE D3 06 2A 2B 0E 06 43 42 01 00 01 00 00 00 00";

    #[test]
    fn night_light_is_read() {
        let read = |t| Stored::parse(&hex(t)).unwrap();
        assert_eq!((read(PLAIN).on(), read(PLAIN).time), (Some(false), 1_789_219_584));
        assert_eq!((read(LIT).on(), read(DEVICE).on()), (Some(true), Some(false)));
    }

    /// Written by Settings itself on Windows 11 26H2: its button pressed for on, and switched off again.
    const BY_SETTINGS: &str = "43 42 01 00 0A 02 01 00 2A 06 EE B0 C0 D9 06 2A 2B 0E 15 43 42 01 00 10 00 D0 0A 02 C6 14 90 B0 A5 E8 91 AE E5 EE 01 00 00 00 00";

    #[test]
    fn night_light_is_switched() {
        // From never used to on: the same fields in the same order as Settings writes them, only the moment differs.
        let on = Stored::parse(&hex(PLAIN)).unwrap().switched(true, 1_798_314_094).unwrap();
        let theirs = Stored::parse(&hex(BY_SETTINGS)).unwrap();
        assert_eq!((on.time, on.on(), on.inner.len()), (theirs.time, Some(true), theirs.inner.len()));
        assert_eq!(on.inner[..11], theirs.inner[..11]);
        let when = |s: &Stored| number(&s.inner[11..]).unwrap().0 / 10_000_000;
        assert!(when(&on).abs_diff(when(&theirs)) <= 2, "{} {}", when(&on), when(&theirs));
        assert_eq!(Stored::parse(&on.bytes()), Some(on.clone()));
        let off = theirs.switched(false, 1_800_000_000).unwrap();
        assert_eq!((off.on(), off.time, off.inner.len()), (Some(false), 1_800_000_000, 0x13));
        let lit = Stored::parse(&hex(LIT)).unwrap();
        assert_eq!((lit.switched(false, 5).unwrap().time, lit.switched(false, 5).unwrap().on()), (lit.time + 1, Some(false)));
    }

    #[test]
    fn anything_else_is_refused() {
        for bad in [
            "", "43 42 01 00",
            "43 42 02 00 0A 02 01 00 2A 06 80 A6 95 D5 06 2A 2B 0E 05 43 42 01 00 00 00 00 00", // another version
            "43 42 01 00 0A 02 01 00 2A 2A 00 00 00", // never used
            "43 42 01 00 0A 02 01 00 2A 06 80 A6 95 D5 06 2A 2B 0E 05 43 42 01 00 00 00 00 00 00", // something behind it
            "43 42 01 00 0A 02 01 00 2A 06 80 A6 95 D5 06 2A 2B 0E 55 43 42 01 00 00 00 00 00", // too short
            "43 42 01 00 0A 02 01 00 2A 06 80 A6 95 D5 06 2A 2B 0E 85 00 43 42 01 00 00 00 00 00", // a longer way to write 5
        ] { assert_eq!(Stored::parse(&hex(bad)), None, "{bad}"); }
        // Field 0 with another value than the one we know.
        let odd = Stored::parse(&hex("43 42 01 00 0A 02 01 00 2A 06 80 A6 95 D5 06 2A 2B 0E 07 43 42 01 00 10 02 00 00 00 00")).unwrap();
        assert_eq!((odd.on(), odd.switched(true, 9)), (None, None));
    }

    #[test]
    fn colours() { assert_eq!(from_abgr(0xFFD47800), rgb(0x0078D4)); }

    /// Only asks; proves that the undocumented interface is what we take it for.
    #[test]
    fn quiet_hours_answer() {
        let Some(quiet) = do_not_disturb() else { return }; // an older Windows
        let chosen = profile(&quiet_hours().expect("the settings object")).expect("one of the three profiles");
        assert!(quiet || chosen == UNRESTRICTED, "{chosen}");
    }
}
