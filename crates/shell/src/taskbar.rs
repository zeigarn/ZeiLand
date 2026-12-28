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

fn hides_itself() -> bool { asking(|| message(ABM_GETSTATE, 0, 0, RECT::default(), 0)).0 & ABS_AUTOHIDE as usize != 0 }
fn set_hides_itself(on: bool) {
    if let Some(h) = main_bar() { asking(|| message(ABM_SETSTATE, h, 0, RECT::default(), if on { ABS_AUTOHIDE } else { ABS_ALWAYSONTOP } as isize)); }
}

/// What is written down: whether it hid itself before (nothing while Explorer had none yet), and whose note it is.
fn noted(was: Option<bool>) -> String { format!("{}\n{}", match was { Some(true) => "auto-hide", Some(false) => "always", None => "unknown" }, std::process::id()) }
/// What a note says. One of an older version has no owner.
fn read_note(text: &str) -> (Option<bool>, Option<u32>) {
    let mut lines = text.lines().map(str::trim);
    (match lines.next() { Some("auto-hide") => Some(true), Some("unknown") => None, _ => Some(false) }, lines.next().and_then(|p| p.parse().ok()))
}

/// The note of the one that stands in now, for the moment Windows ends.
static NOTE: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
/// Gives the taskbar back at once: Windows is ending, and will not wait for the rest of us.
pub fn give_back() { let note = NOTE.lock().unwrap_or_else(|e| e.into_inner()).take(); if let Some(n) = note { restore(&n); } }

/// The taskbar is ours while this lives.
pub struct Taken { note: PathBuf, was: Option<bool> }

/// Hides the taskbar. `note` is where its state is kept; `program` this very program, started again as the guard.
pub fn take(note: &Path, program: &Path) -> std::io::Result<Taken> {
    // A note left over from a crash already says what it was really like.
    let old = fs::read_to_string(note).ok().map(|t| read_note(&t).0);
    if old.is_none() && let Some(f) = note.parent() { fs::create_dir_all(f)?; }
    let was = old.flatten().or_else(|| main_bar().is_some().then(hides_itself));
    // In our name from now on: the guard of the one before leaves it alone.
    fs::write(note, noted(was))?;
    // Through a helper that ends at once, so that ending our whole family of processes does not end the guard.
    // One is enough, however often the user changes their mind.
    static GUARDED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !GUARDED.load(std::sync::atomic::Ordering::Relaxed) {
        let helped = (|| {
            let mut helper = Command::new(program).args(["--guard-start", &std::process::id().to_string()]).arg(note).creation_flags(DETACHED).spawn()?;
            // It takes a moment; a virus scanner that looks at it first takes longer, but not for ever.
            for _ in 0..500 { if let Some(end) = helper.try_wait()? { return if end.success() { Ok(()) } else { Err(std::io::Error::other("no guard")) }; } std::thread::sleep(std::time::Duration::from_millis(20)); }
            Err(std::io::Error::other("the guard does not start"))
        })();
        // Without a guard it stays: a crash would leave the user with none.
        if let Err(e) = helped { restore(note); return Err(e); }
        GUARDED.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    let taken = Taken { note: note.to_owned(), was };
    *NOTE.lock().unwrap_or_else(|e| e.into_inner()) = Some(note.to_owned());
    set_hides_itself(true); // gives its strip of the screen back to the windows
    taken.keep_hidden();
    Ok(taken)
}

impl Taken {
    /// Explorer shows the taskbar again now and then (a new screen, a restart of its own). Not waiting for it: it may be busy.
    pub fn keep_hidden(&self) {
        // Given back already.
        if NOTE.lock().unwrap_or_else(|e| e.into_inner()).is_none() { return; }
        for h in bars() { unsafe { if IsWindowVisible(hwnd(h)).as_bool() { let _ = ShowWindowAsync(hwnd(h), SW_HIDE); } } }
    }
}

impl Taken {
    /// Sets the free part of a screen itself, when asking did not help.
    pub fn make_room(&self, free: Rect) -> bool {
        // Written down first: whoever gives the taskbar back has to know.
        if !fs::read_to_string(&self.note).is_ok_and(|t| made_room(&t)) && fs::write(&self.note, format!("{}\n{ROOM}", noted(self.was))).is_err() { return false; }
        make_room(free, false)
    }
    /// Explorer has started anew and knows nothing of us.
    pub fn again(&mut self) {
        // Now that there is one it can be asked what it is like.
        if self.was.is_none() && main_bar().is_some() { self.was = Some(hides_itself()); let _ = fs::write(&self.note, noted(self.was)); }
        set_hides_itself(true);
        self.keep_hidden();
    }
}

impl Drop for Taken {
    fn drop(&mut self) {
        // Somebody took the note away: it is given back all the same.
        if NOTE.lock().unwrap_or_else(|e| e.into_inner()).take().is_some() && !self.note.exists() { show(self.was); } else { restore(&self.note); }
    }
}

fn show(was: Option<bool>) {
    for h in bars() { unsafe { let _ = ShowWindowAsync(hwnd(h), SW_SHOWNA); } }
    if let Some(was) = was { set_hides_itself(was); }
}

/// Explorer does not keep the strips free, however often it is asked (it cannot read what is asked of it when we run as
/// somebody else than the one it runs for): then the free part of the screen is set without it, as it would do it. When
/// Explorer is told, it sets its own again at once; and unlike it Windows moves nobody, so the windows are taken along here.
pub fn make_room(free: Rect, tell: bool) -> bool {
    let mut r = RECT { left: free.x as i32, top: free.y as i32, right: free.right() as i32, bottom: free.bottom() as i32 };
    let done = unsafe { SystemParametersInfoW(SPI_SETWORKAREA, 0, Some((&raw mut r).cast()), if tell { SPIF_SENDCHANGE } else { Default::default() }) }.is_ok();
    if done { take_along(free); }
    done
}

/// Every maximised window of that screen fills what is free of it now.
fn take_along(free: Rect) {
    unsafe extern "system" fn one(h: HWND, list: LPARAM) -> BOOL {
        if unsafe { IsZoomed(h).as_bool() && !IsIconic(h).as_bool() && IsWindowVisible(h).as_bool() } { unsafe { (*(list.0 as *mut Vec<HWND>)).push(h) }; }
        true.into()
    }
    let Some(screen) = crate::screens::areas().into_iter().find(|s| s.contains(zei_core::vec2(free.cx(), free.cy()))) else { return };
    let mut list: Vec<HWND> = vec![];
    unsafe { let _ = EnumWindows(Some(one), LPARAM(&raw mut list as isize)); }
    for h in list {
        let mut r = RECT::default();
        if crate::util::window_process(h) == std::process::id() || unsafe { GetWindowRect(h, &mut r) }.is_err() { continue; }
        let framed = unsafe { GetWindowLongPtrW(h, GWL_STYLE) } as u32 & WS_CAPTION.0 == WS_CAPTION.0;
        if let Some(to) = place_in(crate::util::to_rect(r), screen, free, framed) {
            // One that does not answer must not hold us up.
            unsafe { let _ = SetWindowPos(h, None, to.x as i32, to.y as i32, to.w as i32, to.h as i32, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS); }
        }
    }
}

/// Where a maximised window goes: its frame stands out over the free part by as much as at the sides. None: it stays, as
/// what fills the whole screen without a frame does (a film, a game).
fn place_in(win: Rect, screen: Rect, free: Rect, framed: bool) -> Option<Rect> {
    let out = free.x - win.x;
    if win.intersect(&screen).is_empty() || !framed && win == screen || !(0.0..=24.0).contains(&out) || (win.right() - free.right() - out).abs() > 1.0 { return None; }
    let to = Rect { y: free.y - out, h: free.h + 2.0 * out, ..win };
    (to != win).then_some(to)
}

/// What is free of a screen with this taskbar on it, wherever it stands.
fn beside(screen: Rect, bar: Rect) -> Rect {
    let b = bar.intersect(&screen);
    // One that hides itself leaves a line or two.
    if b.w.min(b.h) < 8.0 { return screen; }
    if b.w >= b.h {
        if b.cy() < screen.cy() { Rect { y: b.bottom(), h: screen.bottom() - b.bottom(), ..screen } } else { Rect { h: b.y - screen.y, ..screen } }
    } else if b.cx() < screen.cx() { Rect { x: b.right(), w: screen.right() - b.right(), ..screen } } else { Rect { w: b.x - screen.x, ..screen } }
}

/// The room we made ourselves is given back: each screen has again what Windows' own taskbar leaves of it.
fn give_room_back() {
    let bars: Vec<Rect> = bars().into_iter().filter_map(|h| { let mut r = RECT::default(); unsafe { GetWindowRect(hwnd(h), &mut r) }.ok()?; Some(crate::util::to_rect(r)) }).collect();
    for s in crate::screens::areas() {
        make_room(bars.iter().find(|b| !b.intersect(&s).is_empty()).map_or(s, |b| beside(s, *b)), true);
    }
}

/// Written into the note, so that the guard knows it too.
const ROOM: &str = "room";
fn made_room(note: &str) -> bool { note.lines().any(|l| l.trim() == ROOM) }

/// Whether Explorer runs for the same user as we do; None: Windows does not tell.
pub fn same_user() -> Option<bool> { Some(crate::util::user_of(crate::util::window_process(hwnd(main_bar()?)))? == crate::util::user_of(std::process::id())?) }

/// Puts the taskbar back as the note says. Harmless when there is nothing to do.
pub fn restore(note: &Path) {
    let Ok(was) = fs::read_to_string(note) else { return };
    // Explorer is just starting anew: the note stays, for the guard or the next start.
    if main_bar().is_none() { return; }
    show(read_note(&was).0);
    if made_room(&was) { give_room_back(); }
    let _ = fs::remove_file(note);
}

/// Whatever the note says or does not say: show it.
pub fn force_back(note: &Path) {
    restore(note);
    for h in bars() { unsafe { let _ = ShowWindowAsync(hwnd(h), SW_SHOWNA); } }
}

/// The guard's first half: starts the real one and ends.
pub fn guard_start(program: &Path, pid: &str, note: &str) -> bool {
    Command::new(program).args(["--guard", pid, note]).creation_flags(DETACHED).spawn().is_ok()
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
    // The next copy (after a new driver, or as administrator) may stand there already, with a guard of its own.
    if fs::read_to_string(note).is_ok_and(|t| read_note(&t).1.is_some_and(|p| p != pid)) { return false; }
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
    /// What is left of a screen without this strip.
    pub fn leaves(&self, free: Rect) -> Rect {
        let Some((screen, height)) = self.wanted.filter(|(s, _)| !s.intersect(&free).is_empty()) else { return free };
        if self.edge == ABE_TOP { let y = free.y.max(screen.y + height); Rect { y, h: free.bottom() - y, ..free } } else { Rect { h: free.bottom().min(screen.bottom() - height) - free.y, ..free } }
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
    fn maximised_windows_go_along() {
        let (screen, free) = (rect(0.0, 0.0, 1920.0, 1080.0), rect(0.0, 30.0, 1920.0, 970.0));
        assert_eq!(place_in(rect(-8.0, -8.0, 1936.0, 1036.0), screen, free, true), Some(rect(-8.0, 22.0, 1936.0, 986.0)));
        // Without a frame, and one that is there already.
        assert_eq!(place_in(rect(0.0, 0.0, 1920.0, 1020.0), screen, free, false), Some(free));
        assert_eq!(place_in(rect(-8.0, 22.0, 1936.0, 986.0), screen, free, true), None);
        // What fills the screen, and what is on another one or only half as wide.
        assert_eq!(place_in(screen, screen, free, false), None);
        assert_eq!(place_in(rect(1912.0, -8.0, 1936.0, 1036.0), screen, free, true), None);
        assert_eq!(place_in(rect(0.0, 0.0, 960.0, 1020.0), screen, free, true), None);
    }

    /// `cargo test -p zei-shell room_without_explorer -- --ignored`: 40 pixels less at the top and bottom of the first screen for two seconds.
    #[test]
    #[ignore]
    fn room_without_explorer() {
        let work = || { let mut r = RECT::default(); unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, Some((&raw mut r).cast()), Default::default()).unwrap(); } crate::util::to_rect(r) };
        let before = work();
        let less = Rect { y: before.y + 40.0, h: before.h - 80.0, ..before };
        assert!(make_room(less, false));
        std::thread::sleep(std::time::Duration::from_secs(2));
        let then = work();
        make_room(before, true);
        std::thread::sleep(std::time::Duration::from_millis(600));
        assert_eq!((then, work()), (less, before));
    }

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

    #[test]
    fn room_beside_any_taskbar() {
        let s = rect(0.0, 0.0, 1920.0, 1080.0);
        assert_eq!(beside(s, rect(0.0, 1020.0, 1920.0, 60.0)), rect(0.0, 0.0, 1920.0, 1020.0));
        assert_eq!(beside(s, rect(0.0, 0.0, 1920.0, 60.0)), rect(0.0, 60.0, 1920.0, 1020.0));
        assert_eq!(beside(s, rect(0.0, 0.0, 70.0, 1080.0)), rect(70.0, 0.0, 1850.0, 1080.0));
        assert_eq!(beside(s, rect(1850.0, 0.0, 70.0, 1080.0)), rect(0.0, 0.0, 1850.0, 1080.0));
        // Hides itself: a line of it is left. On another screen: nothing to do with this one.
        assert!(beside(s, rect(0.0, 1078.0, 1920.0, 60.0)) == s && beside(s, rect(1920.0, 1020.0, 1920.0, 60.0)) == s);
        let strip = |edge, h| std::mem::ManuallyDrop::new(Strip { h: 0, edge, wanted: Some((s, h)), last: None });
        let free = strip(ABE_BOTTOM, 100.0).leaves(strip(ABE_TOP, 38.0).leaves(s));
        assert!(free == rect(0.0, 38.0, 1920.0, 942.0) && is_free(s, free, true, 38.0) && is_free(s, free, false, 100.0));
        assert!(made_room(&format!("{}\n{ROOM}", noted(Some(true)))) && !made_room(&noted(None)));
        assert_eq!(read_note(&format!("{}\n{ROOM}", noted(Some(true)))), (Some(true), Some(std::process::id())));
    }

    #[test]
    fn notes() {
        for was in [Some(true), Some(false), None] { assert_eq!(read_note(&noted(was)), (was, Some(std::process::id()))); }
        // As versions up to 1.2.4 wrote them.
        assert_eq!((read_note("auto-hide"), read_note("always")), ((Some(true), None), (Some(false), None)));
    }

    /// The copy that ends (after a new driver, say) leaves the next one's note and taskbar alone.
    #[test]
    fn the_next_one_has_its_own_guard() {
        let note = std::env::temp_dir().join(format!("zeiland-note-{}.txt", std::process::id()));
        fs::write(&note, noted(Some(true))).unwrap();
        let mut gone = Command::new("cmd.exe").args(["/d", "/c", "exit 5"]).creation_flags(0x0800_0000).spawn().unwrap();
        let pid = gone.id();
        gone.wait().unwrap();
        assert!(!guard(Path::new("none.exe"), pid, note.to_str().unwrap()) && note.exists());
        fs::remove_file(note).unwrap();
    }
}

/// Tells every program that there is a (new) taskbar, so that they add their icons again.
pub fn announce() {
    unsafe {
        let m = RegisterWindowMessageW(w!("TaskbarCreated"));
        let _ = SendNotifyMessageW(HWND_BROADCAST, m, WPARAM(0), LPARAM(0));
    }
}
