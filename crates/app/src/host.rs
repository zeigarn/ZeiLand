// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Our windows and the loop that feeds them. Windows' messages are only noted down here; the program works through
//! them afterwards, so nothing of ours ever runs in the middle of something else.
use std::{cell::{Cell, RefCell}, collections::VecDeque, sync::{Arc, atomic::{AtomicBool, Ordering}, mpsc}, time::Instant};

use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::DwmFlush, Gdi::*},
        System::{LibraryLoader::*, Threading::*},
        UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
    core::{PCWSTR, Result, s, w},
};
use zei_core::{Rect, vec2};
use zei_gfx::{Gpu, Surface};

use crate::ui::{Button, Pointer, UiState};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyPress { pub code: u16, pub ctrl: bool, pub shift: bool, pub alt: bool }

#[derive(Clone, Debug)]
pub enum Raw {
    Pointer(isize, Pointer),
    /// A key going down, with what is held.
    Key(isize, KeyPress),
    Char(isize, char),
    Focus(isize, bool),
    /// Files were dropped there; `dropped` hands them over.
    Files(isize, zei_core::Vec2),
    /// Everything else a window gets that someone may want: message, wparam, lparam.
    Other(isize, u32, usize, isize),
    /// Another program says something.
    Said(crate::said::Said),
}

thread_local! {
    static QUEUE: RefCell<VecDeque<Raw>> = const { RefCell::new(VecDeque::new()) };
    static HIGH: Cell<u16> = const { Cell::new(0) };
    static LETTING_GO: Cell<bool> = const { Cell::new(false) };
    /// Answers messages that need one at once (another program is waiting): the tray host.
    pub static ANSWER: RefCell<Option<Box<dyn Fn(u32, usize, isize) -> Option<isize>>>> = const { RefCell::new(None) };
}

type Hear = Box<dyn Fn(u32, usize, isize)>;
thread_local! { static HEAR: RefCell<Option<(isize, Hear)>> = const { RefCell::new(None) }; }
/// `f` gets every message of that window at once, while what the message points at is still there.
pub fn hear(window: isize, f: impl Fn(u32, usize, isize) + 'static) { HEAR.set(Some((window, Box::new(f)))); }

/// Set while the program plays on a stage of its own (for tests and pictures): nothing appears on the real screen,
/// nothing takes the keyboard, and the pointer is a pretended one.
pub static STAGE: AtomicBool = AtomicBool::new(false);
/// For tests that look at the real screen: nothing hides from pictures.
pub static SEEN: AtomicBool = AtomicBool::new(false);
pub fn on_stage() -> bool { STAGE.load(Ordering::Relaxed) }

thread_local! { static DROPPED: RefCell<Vec<std::path::PathBuf>> = const { RefCell::new(vec![]) }; }
pub fn dropped() -> Vec<std::path::PathBuf> { DROPPED.take() }

pub fn next() -> Option<Raw> { QUEUE.with_borrow_mut(|q| q.pop_front()) }
pub fn push(r: Raw) {
    QUEUE.with_borrow_mut(|q| {
        // Only the last of several moves in a row matters.
        if let (Raw::Pointer(h, Pointer::Move(_)), Some(Raw::Pointer(g, Pointer::Move(_)))) = (&r, q.back()) && h == g { q.pop_back(); }
        q.push_back(r);
    })
}

unsafe extern "system" fn procedure(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let id = h.0 as isize;
    let at = || vec2((lp.0 & 0xFFFF) as i16 as f32, (lp.0 >> 16 & 0xFFFF) as i16 as f32);
    let pointer = |p: Pointer| push(Raw::Pointer(id, p));
    unsafe {
        match m {
            WM_MOUSEMOVE => {
                let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut t);
                pointer(Pointer::Move(at()));
            }
            WM_MOUSELEAVE => pointer(Pointer::Leave),
            // Windows then asks our own window below.
            WM_NCHITTEST => if let Some(r) = TOUCH.with_borrow(|t| t.get(&id).copied()) {
                let mut p = POINT { x: at().x as i32, y: at().y as i32 };
                let _ = ScreenToClient(h, &mut p);
                if !r.contains(vec2(p.x as f32, p.y as f32)) { return LRESULT(HTTRANSPARENT as isize); }
            },
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
                SetCapture(h);
                pointer(Pointer::Down(if m == WM_LBUTTONDOWN { Button::Left } else if m == WM_RBUTTONDOWN { Button::Right } else { Button::Middle }, at()));
            }
            WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => {
                pointer(Pointer::Up(if m == WM_LBUTTONUP { Button::Left } else if m == WM_RBUTTONUP { Button::Right } else { Button::Middle }, at()));
                LETTING_GO.set(true);
                let _ = ReleaseCapture();
                LETTING_GO.set(false);
            }
            // Somebody else took the pointer while a button was held: the release will never come.
            WM_CAPTURECHANGED => if !LETTING_GO.get() && lp.0 != h.0 as isize { pointer(Pointer::Cancel); },
            WM_MOUSEWHEEL => {
                let mut p = POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: (lp.0 >> 16 & 0xFFFF) as i16 as i32 };
                let _ = ScreenToClient(h, &mut p);
                pointer(Pointer::Wheel(vec2(p.x as f32, p.y as f32), (wp.0 >> 16) as i16 as f32 / 120.0));
            }
            // A card stays under every window, whoever wants to lift it; only we do.
            WM_WINDOWPOSCHANGING if LOW.with_borrow(|l| l.contains(&id)) => { let p = &mut *(lp.0 as *mut WINDOWPOS); if p.flags & SWP_NOZORDER == Default::default() && !LIFT.get() { p.hwndInsertAfter = HWND_BOTTOM; } return LRESULT(0); }
            WM_MOUSEACTIVATE => {
                let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
                return LRESULT(if ex & WS_EX_NOACTIVATE.0 != 0 { MA_NOACTIVATE } else { MA_ACTIVATE } as isize);
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let held = |k: VIRTUAL_KEY| GetKeyState(k.0 as i32) < 0;
                push(Raw::Key(id, KeyPress { code: wp.0 as u16, ctrl: held(VK_CONTROL), shift: held(VK_SHIFT), alt: held(VK_MENU) }));
                if m == WM_KEYDOWN { return LRESULT(0); }
            }
            WM_DROPFILES => {
                let drop = HDROP(wp.0 as _);
                let mut p = POINT::default();
                let _ = DragQueryPoint(drop, &mut p);
                let files = (0..DragQueryFileW(drop, u32::MAX, None)).map(|i| {
                    let mut name = vec![0u16; DragQueryFileW(drop, i, None) as usize + 1];
                    DragQueryFileW(drop, i, Some(&mut name));
                    name.pop();
                    std::path::PathBuf::from(<std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(&name))
                }).collect();
                DragFinish(drop);
                DROPPED.set(files);
                push(Raw::Files(id, vec2(p.x as f32, p.y as f32)));
                return LRESULT(0);
            }
            WM_CHAR => {
                let unit = wp.0 as u16;
                if (0xD800..0xDC00).contains(&unit) { HIGH.set(unit); return LRESULT(0); }
                let units = if (0xDC00..0xE000).contains(&unit) { vec![HIGH.take(), unit] } else { vec![unit] };
                for c in char::decode_utf16(units).flatten() { push(Raw::Char(id, c)); }
                return LRESULT(0);
            }
            WM_GETOBJECT => if let Some(a) = crate::speak::answer(id, wp.0, lp.0) { return LRESULT(a); },
            WM_ACTIVATE => push(Raw::Focus(id, wp.0 & 0xFFFF != 0)),
            WM_ERASEBKGND => return LRESULT(1),
            // Begun and ended, not only declared valid: a window the pointer goes through is asked again for ever otherwise.
            WM_PAINT => { let mut p = PAINTSTRUCT::default(); BeginPaint(h, &mut p); let _ = EndPaint(h, &p); return LRESULT(0); }
            // What it points at is gone once we have answered.
            WM_COPYDATA => { if let Some(s) = crate::said::read(lp.0) { push(Raw::Said(s)); return LRESULT(1); } }
            // Windows may end us as soon as we have answered: the taskbar has to be back by then.
            WM_ENDSESSION if wp.0 != 0 => { zei_shell::taskbar::give_back(); push(Raw::Other(id, m, wp.0, lp.0)); return LRESULT(0); }
            WM_CLOSE => { push(Raw::Other(id, m, wp.0, lp.0)); return LRESULT(0); }
            _ => {
                HEAR.with(|f| if let Ok(f) = f.try_borrow() && let Some((w, f)) = &*f && *w == id { f(m, wp.0, lp.0); });
                if let Some(answer) = ANSWER.try_with(|a| a.try_borrow().ok().and_then(|a| a.as_ref().and_then(|f| f(m, wp.0, lp.0)))).ok().flatten() { return LRESULT(answer); }
                if m >= WM_APP || m == taskbar_created() || matches!(m, WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DEVICECHANGE | WM_POWERBROADCAST | WM_INPUT | WM_HOTKEY | WM_CLIPBOARDUPDATE
                    | WM_THEMECHANGED | WM_DPICHANGED | WM_DWMCOLORIZATIONCOLORCHANGED | WM_DWMCOMPOSITIONCHANGED | WM_WTSSESSION_CHANGE | WM_ENDSESSION | WM_INPUTLANGCHANGE | WM_TIMER) {
                    push(Raw::Other(id, m, wp.0, lp.0));
                }
            }
        }
        DefWindowProcW(h, m, wp, lp)
    }
}

thread_local! {
    static LOW: RefCell<std::collections::HashSet<isize>> = RefCell::default();
    static LIFT: Cell<bool> = const { Cell::new(false) };
    /// The part of a window that takes the pointer, where that is not all of it.
    static TOUCH: RefCell<std::collections::HashMap<isize, Rect>> = RefCell::default();
    /// The pretended pointer of the stage.
    pub static AT: Cell<zei_core::Vec2> = const { Cell::new(zei_core::Vec2::ZERO) };
}

/// The window has the keyboard.
pub fn has_keys(h: isize) -> bool { on_stage() || unsafe { GetForegroundWindow() }.0 as isize == h }

const CLASS: PCWSTR = w!("ZeiLand");

pub fn register() -> Result<()> {
    unsafe {
        let module = GetModuleHandleW(None)?;
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(procedure), hInstance: module.into(), lpszClassName: CLASS,
            hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default()
        };
        RegisterClassExW(&class);
        Ok(())
    }
}

/// A window drawn by the card and put on screen by the compositor, transparent where nothing is drawn.
pub struct Window {
    pub hwnd: isize,
    pub surface: Surface,
    /// Where it stands, in pixels of the desktop.
    pub area: Rect,
    pub scale: f32,
    pub ui: UiState,
    pub visible: bool,
    pub dirty: bool,
    pub last: Option<Instant>,
    region: Option<Rect>,
    /// Not in pictures of the screen, as Windows was told last.
    kept_out: Cell<bool>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind { /** Never takes the keyboard. */ Passive, /** Can be typed into. */ Active, /** Nothing but a picture: the pointer goes through it. */ Ghost }

impl Window {
    pub fn new(gpu: &Gpu, title: &str, area: Rect, scale: f32, kind: Kind, topmost: bool) -> Result<Window> {
        unsafe {
            let mut ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW;
            if topmost { ex |= WS_EX_TOPMOST; }
            if kind != Kind::Active { ex |= WS_EX_NOACTIVATE; }
            if kind == Kind::Ghost { ex |= WS_EX_LAYERED | WS_EX_TRANSPARENT; }
            let title = windows::core::HSTRING::from(title);
            let h = CreateWindowExW(ex, CLASS, &title, WS_POPUP, area.x as i32, area.y as i32, area.w as i32, area.h as i32, None, None,
                Some(GetModuleHandleW(None)?.into()), None)?;
            // Windows shows a layered window only once this has been said.
            if kind == Kind::Ghost { let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA); }
            // Without something to draw on the window is of no use.
            let surface = Surface::window(gpu, h.0 as isize, area.w as u32, area.h as u32).inspect_err(|_| { let _ = DestroyWindow(h); })?;
            Ok(Window { hwnd: h.0 as isize, surface, area, scale, ui: UiState::default(), visible: false, dirty: true, last: None, region: None, kept_out: Cell::new(false) })
        }
    }

    fn h(&self) -> HWND { HWND(self.hwnd as _) }

    pub fn place(&mut self, area: Rect) {
        if area == self.area { return; }
        let resized = (area.w, area.h) != (self.area.w, self.area.h);
        self.area = area;
        unsafe { let _ = SetWindowPos(self.h(), None, area.x as i32, area.y as i32, area.w as i32, area.h as i32, SWP_NOZORDER | SWP_NOACTIVATE); }
        if resized { if let Err(e) = self.surface.resize(area.w as u32, area.h as u32) { crate::start::jot(&format!("resize: {e}")); } self.dirty = true; }
    }

    pub fn show(&mut self) {
        if self.visible { return; }
        self.visible = true;
        self.dirty = true;
        self.last = None;
        if on_stage() { return; }
        let low = LOW.with_borrow(|l| l.contains(&self.hwnd));
        unsafe { let _ = SetWindowPos(self.h(), Some(if low { HWND_BOTTOM } else { HWND_TOPMOST }), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW); }
    }
    /// Lies on the desktop, under all windows, from now on.
    pub fn lie_low(&self) { LOW.with_borrow_mut(|l| l.insert(self.hwnd)); }
    /// When the desktop itself comes to the front (Win+D) it covers what lies on it: then up over it, else down again.
    pub fn lift(&self, up: bool) {
        LIFT.set(true);
        unsafe {
            let _ = SetWindowPos(self.h(), Some(if up { HWND_TOPMOST } else { HWND_NOTOPMOST }), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            if !up { let _ = SetWindowPos(self.h(), Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); }
        }
        LIFT.set(false);
    }
    pub fn hide(&mut self) {
        if !self.visible { return; }
        self.visible = false;
        self.ui.pointer(Pointer::Leave);
        self.ui.cancel();
        self.surface.forget();
        unsafe { let _ = ShowWindow(self.h(), SW_HIDE); }
    }
    /// Files may be dropped on it, also from Explorer when we have more rights than it.
    pub fn take_files(&self) {
        unsafe {
            for m in [WM_DROPFILES, WM_COPYDATA, 0x0049] { let _ = ChangeWindowMessageFilterEx(self.h(), m, MSGFLT_ALLOW, None); }
            DragAcceptFiles(self.h(), true);
        }
    }
    pub fn to_top(&self) { unsafe { let _ = SetWindowPos(self.h(), Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); } }
    /// Right below another window, above everything that one is above of.
    pub fn under(&self, other: isize) { if !on_stage() { unsafe { let _ = SetWindowPos(self.h(), Some(HWND(other as _)), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); } } }
    pub fn take_focus(&self) {
        if on_stage() { return; }
        unsafe {
            let _ = SetForegroundWindow(self.h());
            let _ = SetFocus(Some(self.h()));
        }
    }

    /// The part that takes the pointer and is seen, in window pixels; outside of it clicks go to what is behind.
    pub fn set_region(&mut self, r: Option<Rect>) {
        let r = r.map(|r| { let (x, y) = (r.x.floor(), r.y.floor()); zei_core::rect(x, y, r.right().ceil() - x, r.bottom().ceil() - y) });
        if r == self.region { return; }
        self.region = r;
        unsafe {
            let region = r.map(|r| CreateRectRgn(r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32));
            SetWindowRgn(self.h(), region, false);
        }
    }

    /// Only this part of it takes the pointer (in window pixels); None: all that is seen.
    pub fn take_only(&self, r: Option<Rect>) { TOUCH.with_borrow_mut(|t| match r { Some(r) => { t.insert(self.hwnd, r); } None => { t.remove(&self.hwnd); } }); }
    /// Where on the desktop it takes the pointer.
    pub fn touched(&self) -> Rect { TOUCH.with_borrow(|t| t.get(&self.hwnd).copied()).map_or(self.area, |r| r.offset(self.area.x, self.area.y)) }

    /// Whether a point of the desktop is on what is seen of it.
    pub fn holds(&self, p: zei_core::Vec2) -> bool { self.visible && self.area.contains(p) && self.region.is_none_or(|r| r.contains(zei_core::vec2(p.x - self.area.x, p.y - self.area.y))) }

    /// Leaves it out of pictures taken of the screen, so the glass does not see itself.
    pub fn hide_from_capture(&self, on: bool) {
        if SEEN.load(std::sync::atomic::Ordering::Relaxed) || self.kept_out.replace(on) == on { return; }
        unsafe { let _ = SetWindowDisplayAffinity(self.h(), if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE }); }
    }
}

impl Drop for Window { fn drop(&mut self) { let _ = LOW.try_with(|l| l.borrow_mut().remove(&self.hwnd)); let _ = TOUCH.try_with(|t| t.borrow_mut().remove(&self.hwnd)); crate::speak::gone(self.hwnd); unsafe { let _ = DestroyWindow(self.h()); } } }

/// How other threads wake this one: a message in the channel and a flag Windows can wait for.
pub struct Mail<T> { sender: mpsc::Sender<T>, receiver: mpsc::Receiver<T>, wake: Wake }

#[derive(Clone)]
pub struct Wake(Arc<OwnedEvent>);
struct OwnedEvent(HANDLE);
unsafe impl Send for OwnedEvent {}
unsafe impl Sync for OwnedEvent {}
impl Drop for OwnedEvent { fn drop(&mut self) { unsafe { let _ = CloseHandle(self.0); } } }
impl Wake { pub fn ring(&self) { unsafe { let _ = SetEvent(self.0.0); } } }

impl<T: Send + 'static> Mail<T> {
    pub fn new() -> Result<Mail<T>> {
        let (sender, receiver) = mpsc::channel();
        let event = unsafe { CreateEventW(None, false, false, None)? };
        Ok(Mail { sender, receiver, wake: Wake(Arc::new(OwnedEvent(event))) })
    }
    pub fn take(&self) -> Option<T> { self.receiver.try_recv().ok() }
    /// A sender that also wakes us.
    pub fn post(&self) -> impl Fn(T) + Send + Sync + Clone + 'static {
        let (sender, wake) = (self.sender.clone(), self.wake.clone());
        move |t| { let _ = sender.send(t); wake.ring(); }
    }

    /// Sleeps until something happens, or until `until`.
    /// False: only the time was up.
    pub fn sleep(&self, until: Option<Instant>) -> bool {
        let ms = until.map_or(INFINITE, |t| t.saturating_duration_since(Instant::now()).as_micros().div_ceil(1000).min(1 << 30) as u32);
        unsafe { MsgWaitForMultipleObjectsEx(Some(&[self.wake.0.0]), ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE) != windows::Win32::Foundation::WAIT_TIMEOUT }
    }
}

/// Who wants it: each takes back only its own wish.
#[derive(Clone, Copy)]
pub enum Awake { Display, Program }

/// While on, neither the screen nor the PC goes to sleep by itself.
pub fn keep_screen_on(who: Awake, on: bool) {
    use windows::Win32::System::Power::*;
    static FOR: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
    let bit = 1 << who as u8;
    let was = if on { FOR.fetch_or(bit, std::sync::atomic::Ordering::Relaxed) } else { FOR.fetch_and(!bit, std::sync::atomic::Ordering::Relaxed) };
    let on = if on { was | bit } else { was & !bit } != 0;
    unsafe { SetThreadExecutionState(if on { ES_CONTINUOUS | ES_DISPLAY_REQUIRED } else { ES_CONTINUOUS }); }
}

/// Where the pointer is on the desktop.
pub fn pointer() -> zei_core::Vec2 { if on_stage() { return AT.get(); } let mut p = POINT::default(); unsafe { let _ = GetCursorPos(&mut p); } vec2(p.x as f32, p.y as f32) }

/// Handles what Windows has for this thread. False: the program should end.
pub fn pump() -> bool {
    unsafe {
        let mut m = MSG::default();
        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
            if m.message == WM_QUIT { return false; }
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        true
    }
}

/// Waits for the screen's next picture, so animations take exactly the steps it can show.
pub fn wait_for_picture() {
    type WaitForClock = unsafe extern "system" fn(u32, *const HANDLE, u32) -> u32;
    thread_local! {
        static CLOCK: Option<WaitForClock> = unsafe {
            let module = GetModuleHandleW(w!("dcomp.dll")).ok();
            module.and_then(|m| GetProcAddress(m, s!("DCompositionWaitForCompositorClock"))).map(|f| std::mem::transmute(f))
        };
    }
    CLOCK.with(|c| unsafe {
        match c {
            Some(wait) => { wait(0, std::ptr::null(), 50); }
            None => { let _ = DwmFlush(); }
        }
    });
}

/// Seconds since the last frame, for the springs. One long frame should not make things jump, but where every frame is
/// long (a slow machine, a game that takes the whole card) a panel still has to open and close within a few of them.
pub fn frame_time(last: &mut Option<Instant>, hz: u32) -> f32 {
    let now = Instant::now();
    let usual = 1.0 / hz.max(30) as f32;
    let dt = last.map_or(usual, |l| (now - l).as_secs_f32());
    *last = Some(now);
    if dt > 0.1 { (dt * 0.25).min(0.25) } else { dt.max(0.0005) }
}

/// A window nobody sees, for what Windows tells every program.
pub fn listener() -> Result<isize> {
    unsafe {
        let h = CreateWindowExW(WS_EX_TOOLWINDOW, CLASS, w!("ZeiLand Host"), WS_POPUP, 0, 0, 0, 0, None, None, Some(GetModuleHandleW(None)?.into()), None)?;
        // Also from programs with fewer rights than we may have.
        for m in [taskbar_created(), crate::start::show_message(), WM_COPYDATA] { let _ = ChangeWindowMessageFilterEx(h, m, MSGFLT_ALLOW, None); }
        Ok(h.0 as isize)
    }
}

/// Tells the window when the session is locked and opened again.
pub fn hear_sessions(h: isize) { unsafe { let _ = windows::Win32::System::RemoteDesktop::WTSRegisterSessionNotification(HWND(h as _), windows::Win32::System::RemoteDesktop::NOTIFY_FOR_THIS_SESSION); } }

/// Whether a button of the mouse is held, wherever it is.
pub fn pressed() -> bool { [VK_LBUTTON, VK_RBUTTON].iter().any(|b| unsafe { GetAsyncKeyState(b.0 as i32) } < 0) }

/// The message Explorer sends when its taskbar has started (again).
pub fn taskbar_created() -> u32 {
    static ID: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *ID.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) })
}
