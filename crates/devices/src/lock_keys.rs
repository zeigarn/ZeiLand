// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Caps Lock and Num Lock pressed: whether it is now on or off. Windows hands a window of ours the keyboard's raw
//! input (RIDEV_INPUTSINK, without taking it from anyone); of each key only its code is looked at, and only these
//! two keys are acted on. Nothing is polled and nothing is kept.
//!
//! While a program listens to the raw keyboard, Windows leaves out that program's own keyboard hooks whenever one of its
//! windows is in front. So where such a hook runs, it tells of the two keys (`let_go`) and the raw input is off (`raw`).
use std::sync::atomic::{AtomicIsize, AtomicU8, Ordering::SeqCst};

use windows::Win32::{
    Devices::HumanInterfaceDevice::{HID_USAGE_GENERIC_KEYBOARD, HID_USAGE_PAGE_GENERIC},
    Foundation::HWND,
    UI::{
        Input::{KeyboardAndMouse::*, *},
        WindowsAndMessaging::*,
    },
};
use zei_core::Sink;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key { CapsLock, NumLock }

const KEYS: [(Key, VIRTUAL_KEY); 2] = [(Key::CapsLock, VK_CAPITAL), (Key::NumLock, VK_NUMLOCK)];

/// The key and whether it is on now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pressed { pub key: Key, pub on: bool }

/// Unlike the others it works on the window's own thread, the only one whose key state follows the keyboard; there
/// is next to nothing to do.
pub struct LockKeys { sink: Sink<Pressed>, window: AtomicIsize, released: AtomicU8 }

/// Our timer on that window.
const TIMER: usize = 0x5A65_4C4B;

impl LockKeys {
    pub fn start(sink: Sink<Pressed>) -> LockKeys { LockKeys { sink, window: AtomicIsize::new(0), released: AtomicU8::new(0) } }

    /// The window whose messages come to `message`. Until then nothing is heard; 0 stops it again. False when Windows
    /// refuses.
    pub fn attach(&self, hwnd: isize) -> bool {
        let done = register(hwnd);
        if done { self.window.store(hwnd, SeqCst); }
        done
    }

    /// Whether Windows hands us the raw keyboard; without it `let_go` has to be told.
    pub fn raw(&self, on: bool) { let window = self.window.load(SeqCst); if window != 0 { register(if on { window } else { 0 }); } }

    /// Somebody else saw this key let go of. On the window's thread.
    pub fn let_go(&self, code: u16) { if let Some(i) = KEYS.iter().position(|k| k.1.0 == code) { self.changed(i); } }

    fn changed(&self, i: usize) {
        let window = self.window.load(SeqCst);
        if window == 0 { return; }
        self.released.fetch_or(1 << i, SeqCst);
        // The key's new state is read once Windows has taken the press in.
        unsafe { SetTimer(Some(HWND(window as _)), TIMER, 40, None) };
    }

    /// Every message of that window, on its thread. DefWindowProc must still see WM_INPUT: it frees the input.
    pub fn message(&self, msg: u32, wparam: usize, lparam: isize) {
        let window = self.window.load(SeqCst);
        if window == 0 { return; }
        let window = Some(HWND(window as _));
        match msg {
            WM_INPUT => if let Some(i) = released(lparam) { self.changed(i); },
            WM_TIMER if wparam == TIMER => {
                let _ = unsafe { KillTimer(window, TIMER) };
                let released = self.released.swap(0, SeqCst);
                for (i, (key, code)) in KEYS.into_iter().enumerate() {
                    if released & 1 << i != 0 { (self.sink)(Pressed { key, on: is_on(code) }); }
                }
            }
            _ => {}
        }
    }
}

impl Drop for LockKeys { fn drop(&mut self) { if self.window.load(SeqCst) != 0 { register(0); } } }

fn is_on(code: VIRTUAL_KEY) -> bool { unsafe { GetKeyState(code.0 as i32) & 1 != 0 } }

fn register(hwnd: isize) -> bool {
    let device = RAWINPUTDEVICE {
        usUsagePage: HID_USAGE_PAGE_GENERIC, usUsage: HID_USAGE_GENERIC_KEYBOARD,
        dwFlags: if hwnd != 0 { RIDEV_INPUTSINK } else { RIDEV_REMOVE }, hwndTarget: HWND(hwnd as _),
    };
    unsafe { RegisterRawInputDevices(&[device], size_of::<RAWINPUTDEVICE>() as u32) }.is_ok()
}

/// Which of the two keys was let go, if one was.
fn released(input: isize) -> Option<usize> {
    let mut raw = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    unsafe {
        let read = GetRawInputData(HRAWINPUT(input as _), RID_INPUT, Some((&raw mut raw).cast()), &mut size, size_of::<RAWINPUTHEADER>() as u32);
        if read == u32::MAX || read == 0 || raw.header.dwType != RIM_TYPEKEYBOARD.0 { return None; }
        which(&raw.data.keyboard)
    }
}

fn which(k: &RAWKEYBOARD) -> Option<usize> {
    if k.Flags as u32 & RI_KEY_BREAK == 0 { return None; }
    KEYS.iter().position(|(_, code)| code.0 == k.VKey)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        let key = |v: VIRTUAL_KEY, flags: u32| RAWKEYBOARD { VKey: v.0, Flags: flags as u16, ..Default::default() };
        assert_eq!(which(&key(VK_CAPITAL, RI_KEY_BREAK)), Some(0));
        assert_eq!(which(&key(VK_NUMLOCK, RI_KEY_BREAK | RI_KEY_E0)), Some(1));
        assert_eq!(which(&key(VK_CAPITAL, 0)), None); // held down
        assert_eq!(which(&key(VK_A, RI_KEY_BREAK)), None);
    }
}
