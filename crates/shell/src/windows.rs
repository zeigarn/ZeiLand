// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
use std::{cell::RefCell, collections::{HashMap, HashSet}, path::PathBuf};

use ::windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        Storage::EnhancedStorage::PKEY_AppUserModel_ID,
        System::Threading::*,
        UI::{Accessibility::*, Shell::{PropertiesSystem::*, *}, WindowsAndMessaging::*},
    },
    core::{BOOL, PWSTR, w},
};
use zei_core::Rect;

use crate::{Apps, apps, util::*};

/// A program window as the taskbar would show it.
#[derive(Clone, Debug, PartialEq)]
pub struct Win {
    pub hwnd: isize,
    pub title: String,
    /// Which program it belongs to: the app's id, or "path:…" for one the Start menu does not know.
    pub app: String,
    pub program: Option<PathBuf>,
    pub pid: u32,
    pub minimized: bool,
    pub screen: isize,
}

/// The open windows, newest use first in `recent`. Kept up to date from Windows' own events; nothing is polled.
#[derive(Default)]
pub struct Windows {
    pub list: Vec<Win>,
    pub active: isize,
    pub recent: Vec<isize>,
    pub flashing: HashSet<isize>,
    /// Names of programs outside the Start menu, by "path:…".
    pub names: HashMap<String, String>,
    known: HashMap<isize, Known>,
}

struct Known { app: String, program: Option<PathBuf>, pid: u32, sure: bool }

thread_local! { static EVENTS: RefCell<Vec<(u32, isize)>> = const { RefCell::new(vec![]) }; }

/// What happened to windows since the last call. Filled while the thread that called `watch` handles its messages.
pub fn events() -> Vec<(u32, isize)> { EVENTS.take() }
/// Whether there are any.
pub fn heard() -> bool { EVENTS.with_borrow(|e| !e.is_empty()) }

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, event: u32, h: HWND, object: i32, child: i32, _: u32, _: u32) {
    if object != OBJID_WINDOW.0 || child != 0 || h.is_invalid() { return; }
    EVENTS.with_borrow_mut(|e| {
        if e.last() != Some(&(event, h.0 as isize)) { e.push((event, h.0 as isize)); }
    });
}

pub struct Watch(Vec<HWINEVENTHOOK>);

/// Listens to windows coming, going, changing name and focus. Needs a message loop on this thread.
pub fn watch() -> Watch {
    let hook = |from: u32, to: u32| unsafe { SetWinEventHook(from, to, None, Some(on_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS) };
    Watch([
        hook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND), hook(EVENT_SYSTEM_CAPTURESTART, EVENT_SYSTEM_CAPTUREEND), hook(EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
        hook(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND), hook(EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
        hook(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE), hook(EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
    ].into_iter().filter(|h| !h.is_invalid()).collect())
}

/// Moves and sizes of one program's windows only: heard from every program they would wake us at each mouse move.
pub fn watch_moves(pid: u32) -> Watch {
    let h = unsafe { SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, None, Some(on_event), pid, 0, WINEVENT_OUTOFCONTEXT) };
    Watch(if h.is_invalid() { vec![] } else { vec![h] })
}

impl Drop for Watch {
    fn drop(&mut self) { for h in &self.0 { unsafe { let _ = UnhookWinEvent(*h); } } }
}

fn long(h: HWND, index: WINDOW_LONG_PTR_INDEX) -> u32 { unsafe { GetWindowLongPtrW(h, index) as u32 } }

pub fn is_cloaked(h: HWND) -> bool {
    let mut v = 0u32;
    unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut v).cast(), 4).is_ok() && v != 0 }
}

/// Windows' own rules for what stands on the taskbar and in Alt+Tab.
fn is_program_window(h: HWND) -> bool { could_be_program(h) && !is_cloaked(h) }

/// The same, wherever it is: also on another desktop.
pub fn could_be_program(h: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() { return false; }
        let ex = long(h, GWL_EXSTYLE);
        let app = ex & WS_EX_APPWINDOW.0 != 0;
        if !app && (ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0 || GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid())) { return false; }
        if GetWindowTextLengthW(h) == 0 { return false; }
        if !GetPropW(h, w!("ITaskList_Deleted")).is_invalid() { return false; }
        let class = class_name(h);
        !matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Windows.UI.Core.CoreWindow" | "XamlExplorerHostIslandWindow")
    }
}

fn window_app_id(h: HWND) -> Option<String> {
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(h).ok()?;
        let value = store.GetValue(&PKEY_AppUserModel_ID).ok()?;
        let text = value.to_string();
        (!text.is_empty()).then_some(text)
    }
}

fn process_app_id(pid: u32) -> Option<String> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut b = [0u16; 256];
        let mut n = b.len() as u32;
        let r = ::windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId(process, &mut n, Some(PWSTR(b.as_mut_ptr())));
        let _ = CloseHandle(process);
        (r.is_ok() && n > 1).then(|| String::from_utf16_lossy(&b[..n as usize - 1]))
    }
}

impl Windows {
    fn identify(&mut self, h: HWND, apps: &Apps) {
        let id = h.0 as isize;
        if self.known.get(&id).is_some_and(|k| k.sure) { return; }
        let pid = window_process(h);
        let program = process_path(pid);
        let named = window_app_id(h);
        let app = named.as_deref().and_then(|n| apps.by_id(n))
            .or_else(|| process_app_id(pid).and_then(|n| apps.by_id(&n)))
            .or_else(|| program.as_deref().and_then(|p| apps.by_path(p)))
            .map(|a| a.id.clone());
        let sure = app.is_some();
        let app = app.unwrap_or_else(|| match &program {
            Some(p) => {
                let key = format!("path:{}", p.to_string_lossy().to_lowercase());
                self.names.entry(key.clone()).or_insert_with(|| apps::program_name(p));
                key
            }
            None => format!("window:{}", class_name(h)),
        });
        self.known.insert(id, Known { app, program, pid, sure });
    }

    /// Looks at every window again. Milliseconds; called once after a burst of events. True if anything changed.
    pub fn refresh(&mut self, apps: &Apps) -> bool {
        unsafe extern "system" fn one(h: HWND, list: LPARAM) -> BOOL {
            unsafe { (*(list.0 as *mut Vec<HWND>)).push(h) };
            true.into()
        }
        let mut all: Vec<HWND> = vec![];
        unsafe { let _ = EnumWindows(Some(one), LPARAM(&raw mut all as isize)); }
        let own = std::process::id();
        let mut found: Vec<Win> = vec![];
        for h in all {
            if !is_program_window(h) || window_process(h) == own { continue; }
            self.identify(h, apps);
            let id = h.0 as isize;
            let Some(k) = self.known.get(&id) else { continue };
            found.push(Win {
                hwnd: id, title: window_title(h), app: k.app.clone(), program: k.program.clone(), pid: k.pid,
                minimized: unsafe { IsIconic(h).as_bool() }, screen: unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST).0 as isize },
            });
        }
        self.known.retain(|h, _| found.iter().any(|w| w.hwnd == *h));
        // Windows keep their place; new ones go to the end.
        let place: HashMap<isize, usize> = self.list.iter().enumerate().map(|(i, w)| (w.hwnd, i)).collect();
        found.reverse(); // Windows lists the topmost first; the first sight should be in order of opening.
        found.sort_by_key(|w| place.get(&w.hwnd).copied().unwrap_or(usize::MAX));
        let active = unsafe { GetForegroundWindow().0 as isize };
        let changed = found != self.list || active != self.active;
        self.list = found;
        self.focus(active);
        self.recent.retain(|h| self.list.iter().any(|w| w.hwnd == *h));
        for w in &self.list { if !self.recent.contains(&w.hwnd) { self.recent.push(w.hwnd); } }
        self.flashing.retain(|h| self.list.iter().any(|w| w.hwnd == *h));
        changed
    }

    pub fn focus(&mut self, h: isize) {
        self.active = h;
        self.flashing.remove(&h);
        if self.list.iter().any(|w| w.hwnd == h) {
            self.recent.retain(|r| *r != h);
            self.recent.insert(0, h);
        }
    }

    /// The Start menu's list was read (again): names may now be known better.
    pub fn forget_names(&mut self) { self.known.clear(); }

    pub fn of<'a>(&'a self, app: &'a str) -> impl Iterator<Item = &'a Win> { self.list.iter().filter(move |w| w.app.eq_ignore_ascii_case(app)) }
    pub fn get(&self, h: isize) -> Option<&Win> { self.list.iter().find(|w| w.hwnd == h) }
}

/// The desktop itself was called to the front and lies over what stands at this point (Win+D does that).
pub fn desktop_over(p: zei_core::Vec2) -> bool {
    let is = |h: HWND| matches!(class_name(h).as_str(), "Progman" | "WorkerW");
    unsafe { is(GetForegroundWindow()) && is(GetAncestor(WindowFromPoint(POINT { x: p.x as i32, y: p.y as i32 }), GA_ROOT)) }
}
/// The desktop is in front, or nothing is.
pub fn on_desktop() -> bool { let h = unsafe { GetForegroundWindow() }; h.is_invalid() || matches!(class_name(h).as_str(), "Progman" | "WorkerW") }
/// A window hides the whole free part of a screen: nothing under it is worth drawing.
pub fn hides(list: &[Win], screen: isize, free: Rect) -> bool {
    list.iter().any(|w| !w.minimized && w.screen == screen && { let r = seen_rect(w.hwnd); r.x <= free.x + 3.0 && r.y <= free.y + 3.0 && r.right() >= free.right() - 3.0 && r.bottom() >= free.bottom() - 3.0 })
}

/// The program a window belongs to, for ending it.
pub fn process_of(h: isize) -> Option<u32> { Some(window_process(hwnd(h))).filter(|p| *p != 0) }
pub fn activate(h: isize) {
    let h = hwnd(h);
    unsafe {
        if IsIconic(h).as_bool() { let _ = ShowWindowAsync(h, SW_RESTORE); }
        // A program's open question stands in front of its window.
        let front = GetLastActivePopup(h);
        let front = if front.is_invalid() || !IsWindowVisible(front).as_bool() { h } else { front };
        if !SetForegroundWindow(front).as_bool() { SwitchToThisWindow(front, true); }
    }
}
pub fn minimize(h: isize) { unsafe { let _ = ShowWindowAsync(hwnd(h), SW_MINIMIZE); } }
pub fn close(h: isize) { unsafe { let _ = PostMessageW(Some(hwnd(h)), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0)); } }
pub fn toggle_maximized(h: isize) {
    let h = hwnd(h);
    unsafe { let _ = ShowWindowAsync(h, if IsZoomed(h).as_bool() { SW_RESTORE } else { SW_MAXIMIZE }); }
}

/// Where a window is seen, without the invisible borders Windows keeps around it.
pub fn seen_rect(h: isize) -> Rect {
    let mut r = RECT::default();
    unsafe {
        if DwmGetWindowAttribute(hwnd(h), DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size_of::<RECT>() as u32).is_err() {
            let _ = GetWindowRect(hwnd(h), &mut r);
        }
    }
    to_rect(r)
}

/// Width by height, also of a minimised window: as it will be when it comes back.
pub fn shape(h: isize) -> f32 {
    let r = if unsafe { IsIconic(hwnd(h)) }.as_bool() {
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        unsafe {
            let _ = GetWindowPlacement(hwnd(h), &mut p);
            if p.flags.0 & WPF_RESTORETOMAXIMIZED.0 != 0 && GetMonitorInfoW(MonitorFromWindow(hwnd(h), MONITOR_DEFAULTTONEAREST), &mut info).as_bool() { to_rect(info.rcWork) } else { to_rect(p.rcNormalPosition) }
        }
    } else { seen_rect(h) };
    if r.w > 40.0 && r.h > 40.0 { r.w / r.h } else { 1.6 }
}

/// Something in front fills a whole screen: a game, a film, a presentation. Returns that screen and the window.
pub fn full_screen() -> Option<(isize, isize)> {
    unsafe {
        let h = GetForegroundWindow();
        if h.is_invalid() { return None; }
        if SHQueryUserNotificationState().is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN) { return Some((MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST).0 as isize, h.0 as isize)); }
        fills(h).map(|s| (s, h.0 as isize))
    }
}
/// The topmost large window fills its screen, whether it is in front or not.
pub fn covered() -> bool {
    unsafe extern "system" fn one(h: HWND, found: LPARAM) -> BOOL {
        let skip = !unsafe { IsWindowVisible(h) }.as_bool() || unsafe { IsIconic(h) }.as_bool() || is_cloaked(h) || long(h, GWL_EXSTYLE) & WS_EX_TRANSPARENT.0 != 0 || window_process(h) == std::process::id();
        let r = if skip { Rect::ZERO } else { seen_rect(h.0 as isize) };
        if r.w * r.h < 640.0 * 480.0 { return true.into(); }
        unsafe { *(found.0 as *mut bool) = fills(h).is_some() };
        false.into()
    }
    let mut found = false;
    unsafe { let _ = EnumWindows(Some(one), LPARAM(&raw mut found as isize)); }
    found
}

/// The process of the window in front, unless that is the desktop or one of ours.
pub fn in_front() -> Option<u32> {
    let h = unsafe { GetForegroundWindow() };
    let pid = window_process(h);
    (pid != 0 && pid != std::process::id() && !matches!(class_name(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd")).then_some(pid)
}

/// The same window while a sheet of ours is in front of it: does it fill its screen still?
pub fn still_full(h: isize) -> Option<(isize, isize)> {
    if window_process(unsafe { GetForegroundWindow() }) != std::process::id() { return None; }
    fills(hwnd(h)).map(|s| (s, h))
}

/// The pointer can be seen and may go everywhere: no game holds it.
pub fn pointer_is_free() -> bool {
    let (mut c, mut r) = (CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() }, RECT::default());
    unsafe {
        GetCursorInfo(&mut c).is_ok() && c.flags == CURSOR_SHOWING && !c.hCursor.is_invalid() && GetClipCursor(&mut r).is_ok()
            && r.right - r.left >= GetSystemMetrics(SM_CXVIRTUALSCREEN) && r.bottom - r.top >= GetSystemMetrics(SM_CYVIRTUALSCREEN)
    }
}

/// Screens without the window in front that something fills all the same: a film goes on there while the user works here.
pub fn filled_elsewhere() -> Vec<isize> {
    unsafe extern "system" fn one(h: HWND, seen: LPARAM) -> BOOL {
        let seen = unsafe { &mut *(seen.0 as *mut Vec<(isize, bool)>) };
        // What the pointer goes through (a dimmer, the sign of a recorder) covers nothing.
        if !is_program_window(h) || unsafe { IsIconic(h) }.as_bool() || long(h, GWL_EXSTYLE) & WS_EX_TRANSPARENT.0 != 0 { return true.into(); }
        let m = unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) };
        if seen.iter().any(|s| s.0 == m.0 as isize) { return true.into(); }
        // The topmost large window decides; a small one may well float over a film.
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !unsafe { GetMonitorInfoW(m, &mut info) }.as_bool() { return true.into(); }
        let (a, r) = (to_rect(info.rcMonitor), seen_rect(h.0 as isize));
        if r.w * r.h > a.w * a.h * 0.4 { seen.push((m.0 as isize, fills(h).is_some())); }
        true.into()
    }
    unsafe {
        let mut seen: Vec<(isize, bool)> = vec![(MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY).0 as isize, false)];
        let _ = EnumWindows(Some(one), LPARAM(&raw mut seen as isize));
        seen.into_iter().filter(|s| s.1).map(|s| s.0).collect()
    }
}

/// Where everything that can be seen stands, the topmost first.
pub fn seen() -> Vec<Rect> {
    unsafe extern "system" fn one(h: HWND, list: LPARAM) -> BOOL {
        let list = unsafe { &mut *(list.0 as *mut Vec<Rect>) };
        let skip = !unsafe { IsWindowVisible(h) }.as_bool() || unsafe { IsIconic(h) }.as_bool() || is_cloaked(h) || long(h, GWL_EXSTYLE) & WS_EX_TRANSPARENT.0 != 0 || window_process(h) == std::process::id()
            || matches!(class_name(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd");
        let r = if skip { Rect::ZERO } else { seen_rect(h.0 as isize) };
        if r.w >= 24.0 && r.h >= 24.0 { list.push(r); }
        true.into()
    }
    let mut list: Vec<Rect> = vec![];
    unsafe { let _ = EnumWindows(Some(one), LPARAM(&raw mut list as isize)); }
    list
}

/// The screen this window fills to its edges, if it does.
fn fills(h: HWND) -> Option<isize> {
    unsafe {
        let m = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        if window_process(h) == std::process::id() || matches!(class_name(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "XamlExplorerHostIslandWindow" | "MultitaskingViewFrame" | "ForegroundStaging" | "Windows.UI.Core.CoreWindow") { return None; }
        let style = long(h, GWL_STYLE);
        if !IsWindowVisible(h).as_bool() || style & WS_CAPTION.0 == WS_CAPTION.0 && IsZoomed(h).as_bool() { return None; }
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let mut r = RECT::default();
        if !GetMonitorInfoW(m, &mut info).as_bool() || GetWindowRect(h, &mut r).is_err() { return None; }
        let a = info.rcMonitor;
        // Only maximised, by a program with a frame of its own: Windows lets such a one reach a little beyond the screen.
        if style & WS_THICKFRAME.0 != 0 && r.left < a.left && r.top < a.top && IsZoomed(h).as_bool() { return None; }
        (r.left <= a.left && r.top <= a.top && r.right >= a.right && r.bottom >= a.bottom && !is_cloaked(h) && !picks_on_screen(h)).then_some(m.0 as isize)
    }
}

/// Programs that call for attention are told to this window with the message this returns; see `flashes`.
pub fn hear_flashes(ours: isize) -> u32 { unsafe { let _ = RegisterShellHookWindow(hwnd(ours)); RegisterWindowMessageW(w!("SHELLHOOK")) } }
/// Whether such a message means that a window wants to be looked at.
pub fn flashes(what: usize) -> bool { what as u32 == HSHELL_REDRAW | HSHELL_HIGHBIT }

/// Covers the screen only for a moment, to let something be chosen on it: a part of the screen, a colour, a length.
pub fn picks_on_screen(h: HWND) -> bool {
    process_path(window_process(h)).and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()))
        .is_some_and(|n| matches!(n.as_str(), "snippingtool.exe" | "screenclippinghost.exe" | "sharex.exe" | "lightshot.exe" | "greenshot.exe" | "powertoys.colorpickerui.exe" | "powertoys.measuretoolui.exe" | "powertoys.powerocr.exe" | "magnify.exe" | "textinputhost.exe"))
}

/// A game has the screen for itself alone: nothing of ours can show over it, and trying may knock it out of full screen.
pub fn holds_the_screen() -> bool { unsafe { ::windows::Win32::UI::Shell::SHQueryUserNotificationState() }.is_ok_and(|s| s == ::windows::Win32::UI::Shell::QUNS_RUNNING_D3D_FULL_SCREEN) }

/// The process to end when a window's program hangs. None for Explorer, which is the desktop too, and for the frame
/// that all Store apps share, unless the app inside it can be told apart.
pub fn ending(h: isize) -> Option<u32> {
    unsafe extern "system" fn inside(h: HWND, found: LPARAM) -> BOOL {
        let (frame, other) = unsafe { &mut *(found.0 as *mut (u32, u32)) };
        let pid = window_process(h);
        if pid != *frame { *other = pid; }
        BOOL::from(*other == 0)
    }
    let pid = window_process(hwnd(h));
    let name = process_path(pid)?.file_name()?.to_string_lossy().to_lowercase();
    match name.as_str() {
        "explorer.exe" => None,
        "applicationframehost.exe" => {
            let mut found = (pid, 0u32);
            let _ = unsafe { EnumChildWindows(Some(hwnd(h)), Some(inside), LPARAM(&raw mut found as isize)) };
            (found.1 != 0).then_some(found.1)
        }
        _ => Some(pid),
    }
}

/// Ends a program without asking it; unsaved work is lost.
pub fn end_process(pid: u32) {
    if pid == 0 || pid == std::process::id() { return; }
    unsafe {
        if let Ok(p) = OpenProcess(PROCESS_TERMINATE, false, pid) { let _ = TerminateProcess(p, 1); let _ = CloseHandle(p); }
    }
}
