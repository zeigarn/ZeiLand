// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The Recycle Bin: how much is in it, on all drives together, and emptying it.
use std::sync::{Arc, Mutex};

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        System::Com::CoTaskMemFree,
        UI::{
            Shell::*,
            WindowsAndMessaging::{KillTimer, SetTimer, WM_TIMER},
        },
    },
    core::PCWSTR,
};
use zei_core::Sink;

use crate::sys::{Duty, OURS, Pump, hwnd, lock, shell_thread};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BinState { pub count: u64, pub size: u64 }

/// Reports what is in it at the start and whenever that changes.
pub struct Bin { state: Arc<Mutex<BinState>>, pump: Pump<()> }

impl Bin {
    pub fn start(sink: Sink<BinState>) -> Bin {
        let state = Arc::new(Mutex::default());
        let theirs = state.clone();
        Bin { state, pump: Pump::start("bin", move |window| Watcher::new(window, theirs, sink)) }
    }

    /// As it was when last looked at; empty before the first event.
    pub fn state(&self) -> BinState { *lock(&self.state) }

    /// Looks again. Windows says when something changes there, but not when a cleaning program deletes behind its back.
    pub fn refresh(&self) { self.pump.send(()); }

    /// Windows asks first, the way it always does, over `owner` (a window, or 0), and shows how it gets on.
    pub fn empty(&self, owner: isize) {
        shell_thread("empty bin", move || {
            let owner = (owner != 0).then(|| hwnd(owner));
            let _ = unsafe { SHEmptyRecycleBinW(owner, PCWSTR::null(), 0) };
        });
    }
}

struct Watcher { window: HWND, state: Arc<Mutex<BinState>>, sink: Sink<BinState>, registered: u32, told: Option<BinState> }

const CHANGED: u32 = OURS;

impl Watcher {
    fn new(window: HWND, state: Arc<Mutex<BinState>>, sink: Sink<BinState>) -> Watcher {
        let registered = unsafe { watch(window) };
        let mut w = Watcher { window, state, sink, registered, told: None };
        w.look();
        w
    }

    fn look(&mut self) {
        let Some(now) = contents() else { return };
        *lock(&self.state) = now;
        if self.told.replace(now) != Some(now) { (self.sink)(now); }
    }
}

impl Duty for Watcher {
    type Order = ();
    fn order(&mut self, _: ()) { self.look(); }
    fn message(&mut self, message: u32, _: WPARAM, _: LPARAM) {
        match message {
            // Deleting a folder brings a message for every file in it: looked at once it is quiet.
            CHANGED => unsafe { SetTimer(Some(self.window), 1, 250, None); },
            WM_TIMER => { let _ = unsafe { KillTimer(Some(self.window), 1) }; self.look(); }
            _ => {}
        }
    }
}

impl Drop for Watcher { fn drop(&mut self) { if self.registered != 0 { let _ = unsafe { SHChangeNotifyDeregister(self.registered) }; } } }

/// Counted by Windows over all drives. An answer of "no bin" (a drive without one) leaves things as they were.
fn contents() -> Option<BinState> {
    let mut info = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut info) }.ok()?;
    Some(BinState { count: info.i64NumItems.max(0) as u64, size: info.i64Size.max(0) as u64 })
}

unsafe fn watch(window: HWND) -> u32 {
    unsafe {
        let Ok(folder) = SHGetKnownFolderIDList(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT.0 as u32, None) else { return 0 };
        let entry = SHChangeNotifyEntry { pidl: folder, fRecursive: true.into() };
        // What happens in the bin comes as an "extended event" only, so everything is asked for. The old way of delivery:
        // the new one brought nothing on Windows 11, and only that something happened matters.
        let id = SHChangeNotifyRegister(window, SHCNRF_ShellLevel | SHCNRF_InterruptLevel, SHCNE_ALLEVENTS.0 as i32, CHANGED, 1, &entry);
        CoTaskMemFree(Some(folder.cast()));
        id
    }
}
