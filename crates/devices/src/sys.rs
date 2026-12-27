// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! What the modules share: threads, events, device interfaces, Windows' strings.
use std::{
    collections::VecDeque,
    ffi::c_void,
    sync::{Mutex, MutexGuard, Once},
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Devices::DeviceAndDriverInstallation::*,
        Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE},
        System::{
            Com::CoIncrementMTAUsage,
            Power::{DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, HPOWERNOTIFY, POWERBROADCAST_SETTING, PowerSettingRegisterNotification, PowerSettingUnregisterNotification},
            Threading::{CreateEventW, SetEvent},
        },
        UI::WindowsAndMessaging::DEVICE_NOTIFY_CALLBACK,
    },
    core::{GUID, PCWSTR},
};

/// Keeps COM's shared apartment open for as long as the program runs. Windows closes it with the last thread that asked
/// for it by name, also under the feet of those that merely use it, as every call to WinRT does: a crash, but a rare one.
pub fn keep_com() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| { let _ = unsafe { CoIncrementMTAUsage() }; });
}

pub fn thread(name: &str, work: impl FnOnce() + Send + 'static) {
    keep_com();
    std::thread::Builder::new().name(format!("devices: {name}")).spawn(work).expect("no thread left");
}

/// A sink that panicked must not take the module with it: the data behind the lock is always whole.
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }

/// How long until then; a good while when there is nothing to wait for.
pub fn until(at: Option<Instant>) -> Duration { at.map_or(Duration::from_secs(3600), |t| t.saturating_duration_since(Instant::now())) }

/// Text from a fixed buffer, up to its first zero.
pub fn text(buffer: &[u16]) -> String { String::from_utf16_lossy(&buffer[..buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len())]) }

pub fn contains(text: &str, part: &str) -> bool { text.to_ascii_lowercase().contains(&part.to_ascii_lowercase()) }

/// A Windows event, to wake a thread that waits for devices too.
pub struct Signal(HANDLE);
unsafe impl Send for Signal {}
unsafe impl Sync for Signal {}

impl Signal {
    /// Wakes one wait and is off again.
    pub fn once() -> Signal { Signal(unsafe { CreateEventW(None, false, false, None) }.expect("no event left")) }
    /// Stays on, as overlapped reads and writes want it.
    pub fn lasting() -> Signal { Signal(unsafe { CreateEventW(None, true, false, None) }.expect("no event left")) }
    pub fn set(&self) { let _ = unsafe { SetEvent(self.0) }; }
    pub fn raw(&self) -> HANDLE { self.0 }
}

impl Drop for Signal { fn drop(&mut self) { let _ = unsafe { CloseHandle(self.0) }; } }

/// Orders for a thread that waits on Windows handles.
pub struct Mail<T> { letters: Mutex<VecDeque<T>>, pub signal: Signal }

impl<T> Mail<T> {
    pub fn new() -> Mail<T> { Mail { letters: Mutex::default(), signal: Signal::once() } }
    pub fn send(&self, letter: T) { lock(&self.letters).push_back(letter); self.signal.set(); }
    pub fn take(&self) -> Option<T> { lock(&self.letters).pop_front() }
    pub fn any(&self, is: impl Fn(&T) -> bool) -> bool { lock(&self.letters).iter().any(is) }
}

type Call = Box<dyn Fn() + Send + Sync>;

/// Calls back, from a thread of Windows, whenever an interface of this class arrives or goes away. No window needed.
pub struct Arrivals { handle: HCMNOTIFICATION, _call: Box<Call> }
unsafe impl Send for Arrivals {}

impl Arrivals {
    pub fn watch(class: GUID, call: impl Fn() + Send + Sync + 'static) -> Option<Arrivals> {
        unsafe extern "system" fn arrived(_: HCMNOTIFICATION, context: *const c_void, _: CM_NOTIFY_ACTION, _: *const CM_NOTIFY_EVENT_DATA, _: u32) -> u32 {
            unsafe { (*context.cast::<Call>())() };
            0
        }
        let call: Box<Call> = Box::new(Box::new(call));
        let filter = CM_NOTIFY_FILTER {
            cbSize: size_of::<CM_NOTIFY_FILTER>() as u32, FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
            u: CM_NOTIFY_FILTER_0 { DeviceInterface: CM_NOTIFY_FILTER_0_0 { ClassGuid: class } }, ..Default::default()
        };
        let mut handle = HCMNOTIFICATION::default();
        let done = unsafe { CM_Register_Notification(&filter, Some((&raw const *call).cast()), Some(arrived), &mut handle) };
        (done == CR_SUCCESS).then_some(Arrivals { handle, _call: call })
    }
}

// Waits for a call that is under way, so the closure is free afterwards.
impl Drop for Arrivals { fn drop(&mut self) { unsafe { CM_Unregister_Notification(self.handle) }; } }

type Told = Box<dyn Fn(u32) + Send + Sync>;

/// Calls back, from a thread of Windows, with the value of a power setting: at once, and whenever it changes.
pub struct PowerNews { handle: HPOWERNOTIFY, _call: Box<Told> }
unsafe impl Send for PowerNews {}

impl PowerNews {
    pub fn watch(setting: GUID, call: impl Fn(u32) + Send + Sync + 'static) -> Option<PowerNews> {
        unsafe extern "system" fn changed(context: *const c_void, _: u32, setting: *const c_void) -> u32 {
            unsafe {
                let setting = setting.cast::<POWERBROADCAST_SETTING>();
                if !setting.is_null() && (*setting).DataLength >= 4 { (*context.cast::<Told>())((&raw const (*setting).Data).cast::<u32>().read_unaligned()); }
            }
            0
        }
        let call: Box<Told> = Box::new(Box::new(call));
        let request = DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS { Callback: Some(changed), Context: (&raw const *call).cast_mut().cast() };
        let mut handle = std::ptr::null_mut();
        let done = unsafe { PowerSettingRegisterNotification(&setting, DEVICE_NOTIFY_CALLBACK, HANDLE((&raw const request).cast_mut().cast()), &mut handle) };
        (done == ERROR_SUCCESS).then_some(PowerNews { handle: HPOWERNOTIFY(handle as _), _call: call })
    }
}

impl Drop for PowerNews { fn drop(&mut self) { let _ = unsafe { PowerSettingUnregisterNotification(self.handle) }; } }

/// The present device interfaces of a class: path and device node.
pub fn interfaces(class: &GUID) -> Vec<(String, u32)> {
    let mut found = Vec::new();
    unsafe {
        let Ok(set) = SetupDiGetClassDevsW(Some(class), PCWSTR::null(), None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE) else { return found };
        let mut item = SP_DEVICE_INTERFACE_DATA { cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..Default::default() };
        let mut i = 0;
        while SetupDiEnumDeviceInterfaces(set, None, class, i, &mut item).is_ok() {
            i += 1;
            let mut buffer = [0u32; 1024]; // u32s: the structure begins with one
            let detail = buffer.as_mut_ptr().cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
            (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            let mut node = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            if SetupDiGetDeviceInterfaceDetailW(set, &item, Some(detail), size_of_val(&buffer) as u32, None, Some(&mut node)).is_err() { continue; }
            if let Ok(path) = PCWSTR((&raw const (*detail).DevicePath).cast()).to_string() { found.push((path, node.DevInst)); }
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts() {
        assert_eq!(text(&[65, 66, 0, 67]), "AB");
        assert_eq!(text(&[65, 66]), "AB");
        assert!(contains("LIGHTSPEED Receiver", "receiver"));
    }

    #[test]
    fn mail_wakes_once() {
        let mail = Mail::new();
        mail.send(1);
        mail.send(2);
        assert_eq!((mail.take(), mail.take(), mail.take()), (Some(1), Some(2), None));
    }
}
