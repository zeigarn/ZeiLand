// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Battery and mains, Windows' power mode, and putting the PC to sleep or turning it off.
use std::sync::OnceLock;

use windows::{
    Win32::{
        Foundation::{ERROR_NOT_SUPPORTED, HANDLE, HWND, LPARAM, LocalFree, HLOCAL, WPARAM},
        Security::*,
        System::{Power::*, Shutdown::*, SystemServices::*, Threading::*},
        UI::WindowsAndMessaging::*,
    },
    core::{Error, GUID, HRESULT, Owned, Result, s, w},
};
use zei_core::Sink;

use crate::os;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Status {
    pub battery: bool,
    /// Plugged in.
    pub mains: bool,
    pub charging: bool,
    pub percent: u8,
    /// Windows' guess at how long the battery will last; it needs a few minutes on battery to make one.
    pub seconds_left: Option<u32>,
    /// Battery saver is on.
    pub saver: bool,
}

pub fn status() -> Status {
    let mut s = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut s) }.is_err() { return Status::default(); }
    let battery = s.BatteryFlag != 255 && s.BatteryFlag & 128 == 0;
    Status {
        battery,
        mains: s.ACLineStatus == 1,
        charging: battery && s.BatteryFlag & 8 != 0,
        percent: if s.BatteryLifePercent > 100 { 0 } else { s.BatteryLifePercent },
        seconds_left: (battery && s.BatteryLifeTime != u32::MAX).then_some(s.BatteryLifeTime),
        saver: s.SystemStatusFlag == 1,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// The charger was plugged in or pulled out.
    Source(Status),
    /// The battery went a percent up or down.
    Percent(Status),
    /// It fell to 20 or 10 percent without a charger.
    Low(Status),
}

/// Charger and battery events. Windows sends them to a window: the program hands its own (hidden, top-level) one to
/// `attach` and passes that window's messages on to `message`. The sink is called from there.
pub struct Power { sink: Sink<Event>, registered: Vec<Owned<HPOWERNOTIFY>>, seen: Seen }

impl Power {
    pub fn new(sink: Sink<Event>) -> Power { Power { sink, registered: Vec::new(), seen: Seen::default() } }

    pub fn attach(&mut self, window: HWND) {
        self.registered = [GUID_ACDC_POWER_SOURCE, GUID_BATTERY_PERCENTAGE_REMAINING].iter()
            .filter_map(|what| unsafe {
                Some(Owned::new(RegisterPowerSettingNotification(HANDLE(window.0), what, DEVICE_NOTIFY_WINDOW_HANDLE).ok()?))
            })
            .collect();
    }

    pub fn message(&mut self, message: u32, wparam: WPARAM, lparam: LPARAM) {
        if message != WM_POWERBROADCAST || wparam.0 as u32 != PBT_POWERSETTINGCHANGE || lparam.0 == 0 { return; }
        let setting = unsafe { &*(lparam.0 as *const POWERBROADCAST_SETTING) };
        if setting.DataLength < 4 { return; }
        let value = unsafe { setting.Data.as_ptr().cast::<u32>().read_unaligned() };
        let change = match setting.PowerSetting {
            GUID_ACDC_POWER_SOURCE => self.seen.source(value),
            GUID_BATTERY_PERCENTAGE_REMAINING => self.seen.percent(value),
            _ => return,
        };
        let now = status();
        match change {
            Change::None => {}
            Change::Source => (self.sink)(Event::Source(now)),
            Change::Percent { crossed } => {
                (self.sink)(Event::Percent(now));
                if crossed && !now.mains { (self.sink)(Event::Low(now)); }
            }
        }
    }
}

#[derive(Debug, PartialEq)]
enum Change { None, Source, Percent { crossed: bool } }

/// Registering reports the present state straight away; only what differs from it is news.
#[derive(Default)]
struct Seen { source: Option<u32>, percent: Option<u32> }

impl Seen {
    fn source(&mut self, now: u32) -> Change {
        match self.source.replace(now) { Some(before) if before != now => Change::Source, _ => Change::None }
    }

    fn percent(&mut self, now: u32) -> Change {
        match self.percent.replace(now) {
            Some(before) if before != now => Change::Percent { crossed: [20, 10].iter().any(|limit| before > *limit && now <= *limit) },
            _ => Change::None,
        }
    }
}

// ---- Power mode ----

/// Settings > System > Power > Power mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode { Efficiency, Balanced, Performance }

const EFFICIENCY: GUID = GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a);
const BETTER: GUID = GUID::from_u128(0x3af9b8d9_7c97_431d_ad78_34a8bfea439f); // "better performance", Windows 10 only
const PERFORMANCE: GUID = GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238);

/// Not in Microsoft's headers, but what its own Settings page calls, unchanged since Windows 10 1709.
struct Overlay { get: unsafe extern "system" fn(*mut GUID) -> u32, set: unsafe extern "system" fn(*const GUID) -> u32 }

fn overlay() -> Option<&'static Overlay> {
    static FOUND: OnceLock<Option<Overlay>> = OnceLock::new();
    FOUND.get_or_init(|| unsafe {
        let library = os::system_library(w!("powrprof.dll"))?;
        Some(Overlay {
            get: os::symbol(library, s!("PowerGetEffectiveOverlayScheme"))?,
            set: os::symbol(library, s!("PowerSetActiveOverlayScheme"))?,
        })
    }).as_ref()
}

/// The mode in effect. None where Windows has none to offer: the modes are shades of the "Balanced" plan, and with
/// another plan (High performance, ...) Settings greys them out too.
pub fn mode() -> Option<Mode> {
    if !balanced_plan() { return None; }
    let mut id = GUID::zeroed();
    unsafe { if (overlay()?.get)(&mut id) != 0 { return None; } }
    Some(mode_of(id))
}

fn mode_of(id: GUID) -> Mode {
    match id { EFFICIENCY => Mode::Efficiency, PERFORMANCE | BETTER => Mode::Performance, _ => Mode::Balanced }
}

/// For the present power source, as in Settings. The change is done when this returns.
pub fn set_mode(mode: Mode) -> Result<()> {
    let id = match mode { Mode::Efficiency => EFFICIENCY, Mode::Balanced => GUID::zeroed(), Mode::Performance => PERFORMANCE };
    let overlay = overlay().ok_or_else(|| Error::from_hresult(HRESULT::from_win32(ERROR_NOT_SUPPORTED.0)))?;
    HRESULT::from_win32(unsafe { (overlay.set)(&id) }).ok()
}

/// Whether the active plan is Balanced or one made from it.
fn balanced_plan() -> bool {
    unsafe {
        let mut plan = std::ptr::null_mut();
        if PowerGetActiveScheme(None, &mut plan).is_err() || plan.is_null() { return false; }
        let (mut personality, mut size) = (GUID::zeroed(), size_of::<GUID>() as u32);
        let read = PowerReadACValue(None, Some(plan), Some(&NO_SUBGROUP_GUID), Some(&GUID_POWERSCHEME_PERSONALITY), None,
            Some((&raw mut personality).cast()), Some(&mut size));
        LocalFree(Some(HLOCAL(plan.cast())));
        read.is_ok() && personality == GUID_TYPICAL_POWER_SAVINGS // that is what Balanced is called inside
    }
}

// ---- Leaving ----

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action { Lock, Sleep, Hibernate, Restart, ShutDown, SignOut }

/// Whether this PC offers it: not every one can sleep, and hibernation is often turned off.
pub fn available(action: Action) -> bool {
    let mut can = SYSTEM_POWER_CAPABILITIES::default();
    match action {
        Action::Sleep | Action::Hibernate if !unsafe { GetPwrCapabilities(&mut can) } => false,
        Action::Sleep => can.SystemS1 || can.SystemS2 || can.SystemS3 || can.AoAc,
        Action::Hibernate => can.SystemS4 && can.HiberFilePresent,
        _ => true,
    }
}

/// Does it, on a thread of its own (sleeping returns after waking up). Open apps are asked, not forced: one with
/// unsaved work can hold up a restart, as from the Start menu. `done` hears whether Windows accepted.
pub fn run(action: Action, done: impl FnOnce(Result<()>) + Send + 'static) { os::spawn("power", move || done(perform(action))); }

fn perform(action: Action) -> Result<()> {
    // "Other (planned)" in the event log.
    let reason = SHTDN_REASON_MAJOR_OTHER | SHTDN_REASON_MINOR_OTHER | SHTDN_REASON_FLAG_PLANNED;
    unsafe {
        match action {
            Action::Lock => LockWorkStation(),
            Action::SignOut => ExitWindowsEx(EWX_LOGOFF, reason),
            Action::Restart => { shutdown_privilege()?; ExitWindowsEx(EWX_REBOOT, reason) }
            // Hybrid: the fast startup the Start menu's own command uses, when it is turned on.
            Action::ShutDown => { shutdown_privilege()?; ExitWindowsEx(EWX_SHUTDOWN | EWX_POWEROFF | EWX_HYBRID_SHUTDOWN, reason) }
            Action::Sleep | Action::Hibernate => {
                shutdown_privilege()?;
                if SetSuspendState(action == Action::Hibernate, false, false) { return Ok(()); }
                let error = Error::from_thread();
                let mut can = SYSTEM_POWER_CAPABILITIES::default();
                if action == Action::Sleep && GetPwrCapabilities(&mut can) && can.AoAc {
                    // A PC with modern standby has no sleep state to enter; it dozes off when the screen goes dark.
                    return PostMessageW(Some(HWND_BROADCAST), WM_SYSCOMMAND, WPARAM(SC_MONITORPOWER as usize), LPARAM(2));
                }
                Err(error)
            }
        }
    }
}

/// Everyone may turn the PC off, but a program has to say that it means to.
fn shutdown_privilege() -> Result<()> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token)?;
        let token = Owned::new(token);
        let mut wanted = TOKEN_PRIVILEGES { PrivilegeCount: 1, ..Default::default() };
        LookupPrivilegeValueW(None, SE_SHUTDOWN_NAME, &mut wanted.Privileges[0].Luid)?;
        wanted.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
        AdjustTokenPrivileges(*token, false, Some(&wanted), 0, None, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_changes_are_news() {
        let mut seen = Seen::default();
        assert_eq!(seen.source(0), Change::None);
        assert_eq!(seen.source(1), Change::Source);
        assert_eq!(seen.source(1), Change::None);
    }

    #[test]
    fn low_battery() {
        let mut seen = Seen::default();
        let mut crossed = |now| matches!(seen.percent(now), Change::Percent { crossed: true });
        // Starting at 15 is no crossing; falling through 20 and through 10 each is one, even in a leap.
        assert_eq!([15, 14, 30, 21, 20, 19, 11, 9, 8, 25, 5].map(&mut crossed),
            [false, false, false, false, true, false, false, true, false, false, true]);
    }

    #[test]
    fn modes() {
        assert_eq!([EFFICIENCY, GUID::zeroed(), BETTER, PERFORMANCE].map(mode_of),
            [Mode::Efficiency, Mode::Balanced, Mode::Performance, Mode::Performance]);
    }

    #[test]
    fn registering() {
        let window = os::test_window::open(WINDOW_STYLE(0));
        let mut power = Power::new(std::sync::Arc::new(|_| {}));
        power.attach(window);
        assert_eq!(power.registered.len(), 2);
    }

    #[test]
    fn messages_of_others_are_ignored() {
        let mut power = Power::new(std::sync::Arc::new(|e| panic!("{e:?}")));
        power.message(WM_POWERBROADCAST, WPARAM(PBT_APMRESUMEAUTOMATIC as usize), LPARAM(0));
        power.message(WM_CLOSE, WPARAM(0), LPARAM(0));
        // The present state, reported on registering, is no news either.
        #[repr(C)]
        struct Setting { what: GUID, length: u32, value: u32 }
        let first = Setting { what: GUID_ACDC_POWER_SOURCE, length: 4, value: 1 };
        power.message(WM_POWERBROADCAST, WPARAM(PBT_POWERSETTINGCHANGE as usize), LPARAM(&raw const first as isize));
        assert_eq!(power.seen.source, Some(1));
    }
}
