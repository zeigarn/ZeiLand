// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Standing in for Windows' taskbar without ever leaving the user without one. What it was like is written down before
//! it is hidden; a second, tiny process waits for ours to end, however it ends, and puts the taskbar back.
use std::{fs, os::windows::process::CommandExt, path::{Path, PathBuf}, process::Command};

use ::windows::{
    Win32::{
        Foundation::*,
        System::Threading::*,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{BOOL, w},
};
use zei_core::Rect;

use crate::util::{class_name, hwnd};

const DETACHED: u32 = 0x0000_0008 | 0x0000_0200; // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP

/// Windows' own taskbars, one per screen; never ours, which has the same class to be found by other programs.
pub fn bars() -> Vec<isize> {
    unsafe extern "system" fn one(h: HWND, list: LPARAM) -> BOOL {
        if matches!(class_name(h).as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") && crate::util::window_process(h) != std::process::id() {
            unsafe { (*(list.0 as *mut Vec<isize>)).push(h.0 as isize) };
        }
        true.into()
    }
    let mut list: Vec<isize> = vec![];
    unsafe { let _ = EnumWindows(Some(one), LPARAM(&raw mut list as isize)); }
    list
}

pub fn main_bar() -> Option<isize> { bars().into_iter().find(|h| class_name(hwnd(*h)) == "Shell_TrayWnd") }

fn message(m: u32, h: isize, edge: u32, rect: RECT, param: isize) -> (usize, APPBARDATA) {
    let mut d = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: hwnd(h), uEdge: edge, rc: rect, lParam: LPARAM(param), ..Default::default() };
    (unsafe { SHAppBarMessage(m, &mut d) }, d)
}

fn hides_itself() -> bool { message(ABM_GETSTATE, 0, 0, RECT::default(), 0).0 & ABS_AUTOHIDE as usize != 0 }
fn set_hides_itself(on: bool) {
    if let Some(h) = main_bar() { message(ABM_SETSTATE, h, 0, RECT::default(), if on { ABS_AUTOHIDE } else { ABS_ALWAYSONTOP } as isize); }
}

/// The taskbar is ours while this lives.
pub struct Taken { note: PathBuf }

/// Hides the taskbar. `note` is where its state is kept; `program` this very program, started again as the guard.
pub fn take(note: &Path, program: &Path) -> std::io::Result<Taken> {
    // A note left over from a crash already says what it was really like.
    if !note.exists() {
        if let Some(f) = note.parent() { fs::create_dir_all(f)?; }
        fs::write(note, if hides_itself() { "auto-hide" } else { "always" })?;
    }
    // Through a helper that ends at once, so that ending our whole family of processes does not end the guard.
    // One is enough, however often the user changes their mind.
    static GUARDED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !GUARDED.load(std::sync::atomic::Ordering::Relaxed) {
        Command::new(program).args(["--guard-start", &std::process::id().to_string()]).arg(note).creation_flags(DETACHED).spawn()?.wait()?;
        GUARDED.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    let taken = Taken { note: note.to_owned() };
    set_hides_itself(true); // gives its strip of the screen back to the windows
    taken.keep_hidden();
    Ok(taken)
}

impl Taken {
    /// Explorer shows the taskbar again now and then (a new screen, a restart of its own). Not waiting for it: it may be busy.
    pub fn keep_hidden(&self) {
        for h in bars() { unsafe { if IsWindowVisible(hwnd(h)).as_bool() { let _ = ShowWindowAsync(hwnd(h), SW_HIDE); } } }
    }
}

impl Taken {
    /// Explorer has started anew and knows nothing of us.
    pub fn again(&self) { set_hides_itself(true); self.keep_hidden(); }
}

impl Drop for Taken { fn drop(&mut self) { restore(&self.note); } }

/// Puts the taskbar back as the note says. Harmless when there is nothing to do.
pub fn restore(note: &Path) {
    let Ok(was) = fs::read_to_string(note) else { return };
    // Explorer is just starting anew: the note stays, for the guard or the next start.
    if main_bar().is_none() { return; }
    for h in bars() { unsafe { let _ = ShowWindowAsync(hwnd(h), SW_SHOWNA); } }
    set_hides_itself(was.trim() == "auto-hide");
    let _ = fs::remove_file(note);
}

/// Whatever the note says or does not say: show it.
pub fn force_back(note: &Path) {
    restore(note);
    for h in bars() { unsafe { let _ = ShowWindowAsync(hwnd(h), SW_SHOWNA); } }
}

/// The guard's first half: starts the real one and ends.
pub fn guard_start(program: &Path, pid: &str, note: &str) {
    let _ = Command::new(program).args(["--guard", pid, note]).creation_flags(DETACHED).spawn();
}

/// The guard: waits for the shell to end and puts the taskbar back; after a crash starts the shell again, unless it had
/// lived for less than a minute (it would only crash again). True: that is what happened.
pub fn guard(program: &Path, pid: u32, note: &str) -> bool {
    let started = std::time::Instant::now();
    let mut code = 0u32;
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { restore(Path::new(note)); return false };
        WaitForSingleObject(process, INFINITE);
        let _ = GetExitCodeProcess(process, &mut code);
        let _ = CloseHandle(process);
    }
    let left_open = Path::new(note).exists();
    for _ in 0..60 {
        restore(Path::new(note));
        if !Path::new(note).exists() { break; }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    // Ended by the user in the task manager (1) stays ended.
    let crashed = left_open && code != 0 && code != 1;
    if crashed && started.elapsed().as_secs() > 60 { start_again(program); return false; }
    crashed
}
pub fn start_again(program: &Path) { let _ = Command::new(program).arg("--after-crash").creation_flags(DETACHED).spawn(); }

/// Our own stand-in for the taskbar (see `tray`), 0 when there is none.
pub(crate) static STAND_IN: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// Windows' request for room at an edge goes to the first taskbar it finds, with memory only that one's process may read.
/// Were that ours, Explorer could not read what we pass on and would keep nothing free, without a word. So ours steps
/// back for as long as we ask.
fn asking<T>(f: impl FnOnce() -> T) -> T {
    let ours = STAND_IN.load(std::sync::atomic::Ordering::Relaxed);
    if ours == 0 { return f(); }
    let put = |after: HWND| unsafe { let _ = SetWindowPos(hwnd(ours), Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); };
    put(HWND_BOTTOM);
    let r = f();
    put(HWND_TOPMOST);
    r
}

/// A strip along an edge of a screen that maximised windows leave free. Windows forgets it when our window goes.
pub struct Strip { h: isize, edge: u32, wanted: Option<(Rect, f32)>, last: Option<RECT> }

impl Strip {
    pub fn new(h: isize, top: bool) -> Strip {
        asking(|| message(ABM_NEW, h, 0, RECT::default(), 0));
        Strip { h, edge: if top { ABE_TOP } else { ABE_BOTTOM }, wanted: None, last: None }
    }
    pub fn reserve(&mut self, screen: Rect, height: f32) {
        let (l, r, t, b) = (screen.x as i32, screen.right() as i32, screen.y as i32, screen.bottom() as i32);
        let rc = if self.edge == ABE_TOP { RECT { left: l, right: r, top: t, bottom: t + height as i32 } } else { RECT { left: l, right: r, top: b - height as i32, bottom: b } };
        if self.last == Some(rc) { return; }
        (self.last, self.wanted) = (Some(rc), Some((screen, height)));
        asking(|| {
            let (_, d) = message(ABM_QUERYPOS, self.h, self.edge, rc, 0);
            let mut got = d.rc;
            if self.edge == ABE_TOP { got.bottom = got.top + height as i32 } else { got.top = got.bottom - height as i32 }
            message(ABM_SETPOS, self.h, self.edge, got, 0);
        });
    }
    /// Whether windows really leave it free, going by the free part of the screen. If not, asks for it anew.
    pub fn keep(&mut self, free: Rect) -> bool {
        let Some((screen, height)) = self.wanted.filter(|_| !free.is_empty()) else { return true };
        if is_free(screen, free, self.edge == ABE_TOP, height) { return true; }
        asking(|| { message(ABM_REMOVE, self.h, 0, RECT::default(), 0); message(ABM_NEW, self.h, 0, RECT::default(), 0); });
        self.last = None;
        self.reserve(screen, height);
        false
    }
}
impl Drop for Strip { fn drop(&mut self) { asking(|| message(ABM_REMOVE, self.h, 0, RECT::default(), 0)); } }

fn is_free(screen: Rect, free: Rect, top: bool, height: f32) -> bool {
    if top { free.y >= screen.y + height - 1.0 } else { free.bottom() <= screen.bottom() - height + 1.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zei_core::rect;

    #[test]
    fn a_strip_that_is_not_kept_free_is_noticed() {
        let screen = rect(0.0, 0.0, 2560.0, 1440.0);
        assert!(is_free(screen, rect(0.0, 30.0, 2560.0, 1342.0), true, 30.0) && is_free(screen, rect(0.0, 30.0, 2560.0, 1342.0), false, 68.0));
        assert!(!is_free(screen, screen, true, 30.0) && !is_free(screen, screen, false, 68.0));
        // Another program's bar at the same edge comes on top of ours.
        assert!(is_free(screen, rect(0.0, 70.0, 2560.0, 1370.0), true, 30.0));
    }

    /// `cargo test -p zei-shell room_at_the_edge -- --ignored`: asks Windows for two lines at the top of the screen, for a second.
    #[test]
    #[ignore]
    fn room_at_the_edge_though_we_stand_in_for_the_taskbar() {
        use ::windows::Win32::System::LibraryLoader::GetModuleHandleW;
        unsafe extern "system" fn plain(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            // As `tray` does it: what is asked of the taskbar goes on to Windows' own.
            if m == WM_COPYDATA && let Some(r) = main_bar() { let mut n = 0; unsafe { SendMessageTimeoutW(hwnd(r), m, w, l, SMTO_ABORTIFHUNG, 1500, Some(&mut n)); } return LRESULT(n as isize); }
            unsafe { DefWindowProcW(h, m, w, l) }
        }
        let top = || { let mut r = RECT::default(); unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, Some((&raw mut r).cast()), Default::default()).unwrap(); } rect(r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32) };
        let soon = || std::thread::sleep(std::time::Duration::from_millis(300));
        unsafe {
            let module = GetModuleHandleW(None).unwrap().into();
            RegisterClassExW(&WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(plain), hInstance: module, lpszClassName: w!("Shell_TrayWnd"), ..Default::default() });
            let ours = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("Shell_TrayWnd"), None, WS_POPUP, 0, 0, 0, 0, None, None, Some(module), None).unwrap();
            let bar = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("STATIC"), None, WS_POPUP, 0, 0, 0, 0, None, None, Some(module), None).unwrap();
            STAND_IN.store(ours.0 as isize, std::sync::atomic::Ordering::Relaxed);
            let _ = SetWindowPos(ours, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            let before = top();
            let screen = rect(0.0, 0.0, GetSystemMetrics(SM_CXSCREEN) as f32, GetSystemMetrics(SM_CYSCREEN) as f32);
            let mut s = Strip::new(bar.0 as isize, true);
            s.reserve(screen, 2.0);
            soon();
            assert_eq!(top().y, before.y + 2.0);
            // Windows forgets it: noticed, and there again.
            if before.y < 2.0 {
                asking(|| message(ABM_REMOVE, bar.0 as isize, 0, RECT::default(), 0));
                soon();
                assert!(!s.keep(top()));
                soon();
                assert!(s.keep(top()));
            }
            drop(s);
            soon();
            assert_eq!(top(), before);
            STAND_IN.store(0, std::sync::atomic::Ordering::Relaxed);
            let _ = DestroyWindow(ours);
        }
    }
}

/// Tells every program that there is a (new) taskbar, so that they add their icons again.
pub fn announce() {
    unsafe {
        let m = RegisterWindowMessageW(w!("TaskbarCreated"));
        let _ = SendNotifyMessageW(HWND_BROADCAST, m, WPARAM(0), LPARAM(0));
    }
}
