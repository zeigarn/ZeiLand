// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! With the Windows key held a window can be taken anywhere: the left button moves it, the right one sizes it from the
//! nearest corner or edge. At the edges of the screen, or anywhere with Shift, it is offered a place to fill.
//! Windows' own snapping by the title bar and the arrow keys is left as it is.
//! The hook for the pointer is there only while the key is held: at all other times no movement passes through us.
use std::{cell::RefCell, collections::HashMap, sync::{Condvar, Mutex, OnceLock}};

use ::windows::Win32::{
    Foundation::*,
    Graphics::{Dwm::DwmFlush, Gdi::*},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
use zei_core::{Rect, Vec2, rect, vec2};

use crate::windows::{could_be_program, seen_rect};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zone { pub area: Rect, /** The whole of it: maximised, not only as large. */ pub whole: bool }

/// The place offered at a point of a screen whose free part is `a`. `columns`: thirds of it, and two of them where
/// they meet; otherwise halves and quarters at the edges.
pub fn zone(a: Rect, p: Vec2, columns: bool) -> Option<Zone> {
    let (u, v) = (((p.x - a.x) / a.w).clamp(0.0, 1.0), ((p.y - a.y) / a.h).clamp(0.0, 1.0));
    let part = |x: f32, y: f32, w: f32, h: f32| {
        let (l, t, r, b) = ((a.x + a.w * x).round(), (a.y + a.h * y).round(), (a.x + a.w * (x + w)).round(), (a.y + a.h * (y + h)).round());
        Some(Zone { area: rect(l, t, r - l, b - t), whole: false })
    };
    if columns {
        let wide = a.w >= a.h;
        let t = if wide { u } else { v } * 3.0;
        let line = t.round();
        let (from, n) = if (t - line).abs() < 0.2 && line > 0.0 && line < 3.0 { (line - 1.0, 2.0) } else { (t.floor().min(2.0), 1.0) };
        return if wide { part(from / 3.0, 0.0, n / 3.0, 1.0) } else { part(0.0, from / 3.0, 1.0, n / 3.0) };
    }
    const NEAR: f32 = 14.0;
    let (left, right) = (p.x <= a.x + NEAR, p.x >= a.right() - NEAR);
    if left || right {
        let x = if left { 0.0 } else { 0.5 };
        return if v < 0.22 { part(x, 0.0, 0.5, 0.5) } else if v > 0.78 { part(x, 0.5, 0.5, 0.5) } else { part(x, 0.0, 0.5, 1.0) };
    }
    (p.y <= a.y + NEAR).then_some(Zone { area: a, whole: true })
}

/// Which sides a press at `p` takes hold of: -1 left or top, 1 right or bottom, 0 neither. Never neither for both.
fn sides(r: Rect, p: Vec2) -> (i32, i32) {
    let third = |u: f32| if u < 1.0 / 3.0 { -1 } else if u > 2.0 / 3.0 { 1 } else { 0 };
    let (u, v) = ((p.x - r.x) / r.w.max(1.0), (p.y - r.y) / r.h.max(1.0));
    match (third(u), third(v)) { (0, 0) => (if u < 0.5 { -1 } else { 1 }, if v < 0.5 { -1 } else { 1 }), s => s }
}

#[derive(Clone, Copy, PartialEq)]
enum How { Move, Size(i32, i32) }

struct Hold { window: isize, how: How, from: POINT, /** As it stood, borders included. */ start: RECT, /** Its size once it is let out of its place. */ free: Option<(i32, i32)>, moved: bool, zone: Option<Zone> }

thread_local! { static HOLD: RefCell<Option<Hold>> = const { RefCell::new(None) }; }

/// What the hook wants to be known.
pub enum News { /** This window was taken. */ Taken(isize), /** The place it is offered now. */ Zone(Option<Zone>), /** Let go of. */ Done }

fn h(w: isize) -> HWND { HWND(w as _) }
fn size(r: &RECT) -> (i32, i32) { (r.right - r.left, r.bottom - r.top) }

pub fn going() -> bool { HOLD.with_borrow(|h| h.is_some()) }

/// One message of the pointer, on the thread of the hook. True: it is ours, nobody else gets it.
pub fn pointer(message: u32, at: POINT, held: bool, tell: &dyn Fn(News)) -> bool {
    match message {
        WM_MOUSEMOVE => { HOLD.with_borrow_mut(|h| if let Some(h) = h { h.go(at, tell); }); false }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN if going() => true,
        WM_LBUTTONDOWN | WM_RBUTTONDOWN if held => {
            let Some(new) = take(at, message == WM_RBUTTONDOWN) else { return false };
            tell(News::Taken(new.window));
            HOLD.set(Some(new));
            true
        }
        WM_LBUTTONUP | WM_RBUTTONUP if going() => {
            let mine = HOLD.with_borrow(|h| h.as_ref().is_some_and(|h| (h.how == How::Move) == (message == WM_LBUTTONUP)));
            if mine && let Some(h) = HOLD.take() { h.end(); tell(News::Done); }
            true
        }
        _ => false,
    }
}

/// The release was never seen (the lock screen came in between).
pub fn give_up(tell: &dyn Fn(News)) { if HOLD.take().is_some() { tell(News::Done); } }

fn take(at: POINT, sizes: bool) -> Option<Hold> {
    unsafe {
        let w = GetAncestor(WindowFromPoint(at), GA_ROOT);
        // A question a program asks belongs to its window and can be moved all the same.
        if w.is_invalid() || !(could_be_program(w) || GetWindow(w, GW_OWNER).is_ok_and(|o| could_be_program(o)) && GetWindowLongPtrW(w, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0) { return None; }
        let style = GetWindowLongPtrW(w, GWL_STYLE) as u32;
        let zoomed = IsZoomed(w).as_bool();
        if sizes && (style & WS_THICKFRAME.0 == 0 || zoomed) { return None; }
        let mut start = RECT::default();
        GetWindowRect(w, &mut start).ok()?;
        let how = if sizes { let s = sides(seen_rect(w.0 as isize), vec2(at.x as f32, at.y as f32)); How::Size(s.0, s.1) } else { How::Move };
        let free = if sizes { None } else if zoomed {
            let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            GetWindowPlacement(w, &mut p).ok()?;
            Some(size(&p.rcNormalPosition))
        } else { before().lock().ok().and_then(|b| b.get(&(w.0 as isize)).filter(|b| near(&b.0, &start)).map(|b| b.1)) };
        Some(Hold { window: w.0 as isize, how, from: at, start, free, moved: false, zone: None })
    }
}

impl Hold {
    fn go(&mut self, at: POINT, tell: &dyn Fn(News)) {
        let (dx, dy) = (at.x - self.from.x, at.y - self.from.y);
        // A click with an unsteady hand is not a move.
        if !self.moved && dx.abs().max(dy.abs()) < 5 { return; }
        let first = !std::mem::replace(&mut self.moved, true);
        let mut r = self.start;
        match self.how {
            How::Move => {
                if first && let Some((w, tall)) = self.free {
                    // Out of its place it gets its own size back, under the same part of the pointer.
                    let (sw, sh) = size(&self.start);
                    let x = self.from.x - ((self.from.x - self.start.left) as f32 / sw.max(1) as f32 * w as f32) as i32;
                    let y = self.from.y - ((self.from.y - self.start.top) as f32 / sh.max(1) as f32 * tall as f32) as i32;
                    self.start = RECT { left: x, top: y, right: x + w, bottom: y + tall };
                    r = self.start;
                }
                (r.left, r.right, r.top, r.bottom) = (r.left + dx, r.right + dx, r.top + dy, r.bottom + dy);
                let zone = offered(at);
                if zone != self.zone { self.zone = zone; tell(News::Zone(zone)); }
                place(Job { window: self.window, to: r, sizes: self.free.is_some(), restore: first && self.free.is_some(), whole: false, grip: (0, 0) });
            }
            How::Size(x, y) => {
                if x < 0 { r.left += dx; } else if x > 0 { r.right += dx; }
                if y < 0 { r.top += dy; } else if y > 0 { r.bottom += dy; }
                place(Job { window: self.window, to: r, sizes: true, restore: false, whole: false, grip: (x, y) });
            }
        }
    }

    fn end(self) {
        let Some(z) = self.zone.filter(|_| self.moved) else { return };
        let mut now = RECT::default();
        if unsafe { GetWindowRect(h(self.window), &mut now) }.is_err() { return; }
        if z.whole {
            // It keeps its own size for later, and only has to stand on this screen to be maximised there.
            let ((w, tall), a) = (size(&now), z.area);
            let left = now.left.clamp(a.x as i32 - w / 2 + 1, (a.right() as i32 - w / 2 - 1).max(a.x as i32 - w / 2 + 1));
            let top = now.top.clamp(a.y as i32, (a.bottom() as i32 - 40).max(a.y as i32));
            return place(Job { window: self.window, to: RECT { left, top, right: left + w, bottom: top + tall }, sizes: false, restore: false, whole: true, grip: (0, 0) });
        }
        // The borders nobody sees reach beyond the place.
        let s = seen_rect(self.window);
        let (l, t, r, b) = (s.x as i32 - now.left, s.y as i32 - now.top, now.right - s.right() as i32, now.bottom - s.bottom() as i32);
        let a = z.area;
        let to = RECT { left: a.x as i32 - l, top: a.y as i32 - t, right: a.right() as i32 + r, bottom: a.bottom() as i32 + b };
        if let Ok(mut all) = before().lock() {
            all.retain(|w, _| unsafe { IsWindow(Some(h(*w))) }.as_bool());
            all.insert(self.window, (to, self.free.unwrap_or(size(&self.start))));
        }
        place(Job { window: self.window, to, sizes: true, restore: false, whole: false, grip: (0, 0) });
    }
}

/// A window whose picture was dragged out of the dock: it comes to the pointer and goes with it. On the main thread,
/// which looks at the pointer itself, since the button was pressed in a window of ours.
pub struct Carried { hold: Hold, before: WINDOWPLACEMENT }

impl Carried {
    pub fn take(window: isize, at: (i32, i32)) -> Option<Carried> {
        let mut before = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        unsafe { GetWindowPlacement(h(window), &mut before).ok()?; }
        let mut now = RECT::default();
        let out = unsafe { GetWindowRect(h(window), &mut now).is_err() || IsIconic(h(window)).as_bool() || IsZoomed(h(window)).as_bool() };
        let (w, tall) = size(if out { &before.rcNormalPosition } else { &now });
        // Held by the middle of its title.
        let start = RECT { left: at.0 - w / 2, top: at.1 - 16, right: at.0 - w / 2 + w, bottom: at.1 - 16 + tall };
        let hold = Hold { window, how: How::Move, from: POINT { x: at.0, y: at.1 }, start, free: Some((w, tall)), moved: true, zone: None };
        place(Job { window, to: start, sizes: true, restore: out, whole: false, grip: (0, 0) });
        Some(Carried { hold, before })
    }
    pub fn window(&self) -> isize { self.hold.window }
    /// Some: the place it is offered has changed.
    pub fn go(&mut self, at: (i32, i32)) -> Option<Option<Zone>> {
        let old = self.hold.zone;
        self.hold.go(POINT { x: at.0, y: at.1 }, &|_| ());
        (old != self.hold.zone).then_some(self.hold.zone)
    }
    pub fn end(self) { self.hold.end(); }
    /// As if nothing had been: where and how it stood before.
    pub fn back(self) { unsafe { let _ = SetWindowPlacement(h(self.hold.window), &self.before); } }
}

/// The pointer as it is this moment: its place, whether its main button is down, whether Esc is.
pub fn pointer_now() -> ((i32, i32), bool, bool) {
    unsafe {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let down = |k: VIRTUAL_KEY| GetAsyncKeyState(k.0 as i32) < 0;
        ((p.x, p.y), down(if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON }), down(VK_ESCAPE))
    }
}

fn offered(at: POINT) -> Option<Zone> {
    unsafe {
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST), &mut info).as_bool() { return None; }
        let w = info.rcWork;
        zone(rect(w.left as f32, w.top as f32, (w.right - w.left) as f32, (w.bottom - w.top) as f32), vec2(at.x as f32, at.y as f32), GetAsyncKeyState(VK_SHIFT.0 as i32) < 0)
    }
}

/// Windows we gave a place: that place, and the size they had before.
type Before = HashMap<isize, (RECT, (i32, i32))>;
fn before() -> &'static Mutex<Before> { static B: OnceLock<Mutex<Before>> = OnceLock::new(); B.get_or_init(Mutex::default) }
fn near(a: &RECT, b: &RECT) -> bool { [a.left - b.left, a.top - b.top, a.right - b.right, a.bottom - b.bottom].iter().all(|d| d.abs() <= 3) }

// ---- Moving, on a thread of its own ----

/// Where a window is to stand. A new one takes the place of one not done yet: a fast mouse tells more than can be shown.
#[derive(Clone, Copy)]
struct Job { window: isize, to: RECT, sizes: bool, restore: bool, whole: bool, grip: (i32, i32) }

static NEXT: Mutex<Option<Job>> = Mutex::new(None);
static CALL: Condvar = Condvar::new();

fn place(mut job: Job) {
    static HAND: OnceLock<()> = OnceLock::new();
    HAND.get_or_init(|| { crate::util::worker("drag", work); });
    let Ok(mut n) = NEXT.lock() else { return };
    if let Some(old) = n.filter(|o| o.window == job.window) { job.restore |= old.restore; }
    *n = Some(job);
    CALL.notify_one();
}

fn work() {
    let mut least: (isize, i32, i32) = (0, 0, 0);
    loop {
        let job = {
            let Ok(mut n) = NEXT.lock() else { return };
            loop { if let Some(j) = n.take() { break j; } n = match CALL.wait(n) { Ok(n) => n, Err(_) => return }; }
        };
        let w = h(job.window);
        unsafe {
            if job.restore { let _ = ShowWindow(w, SW_SHOWNOACTIVATE); }
            let mut r = job.to;
            if job.grip != (0, 0) {
                if least.0 != job.window { least = smallest(w); }
                // Against its smallest size the held side stops; the other one does not start to move.
                if job.grip.0 < 0 { r.left = r.left.min(r.right - least.1); } else { r.right = r.right.max(r.left + least.1); }
                if job.grip.1 < 0 { r.top = r.top.min(r.bottom - least.2); } else { r.bottom = r.bottom.max(r.top + least.2); }
            } else { least.0 = 0; }
            let size = size(&r);
            let _ = SetWindowPos(w, None, r.left, r.top, size.0, size.1, SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS | if job.sizes { SET_WINDOW_POS_FLAGS(0) } else { SWP_NOSIZE });
            if job.whole { let _ = ShowWindowAsync(w, SW_MAXIMIZE); }
            // Once for each picture is all that can be seen.
            let _ = DwmFlush();
        }
    }
}

/// The smallest size a window lets itself be given; it is asked, and a hung one is passed over.
fn smallest(w: HWND) -> (isize, i32, i32) {
    let mut m = MINMAXINFO { ptMinTrackSize: POINT { x: 160, y: 60 }, ..Default::default() };
    unsafe { SendMessageTimeoutW(w, WM_GETMINMAXINFO, WPARAM(0), LPARAM((&raw mut m) as isize), SMTO_ABORTIFHUNG, 60, None); }
    (w.0 as isize, m.ptMinTrackSize.x.max(120), m.ptMinTrackSize.y.max(40))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_at_the_edges_and_in_columns() {
        let a = rect(100.0, 30.0, 1200.0, 900.0);
        let at = |x: f32, y: f32, c: bool| zone(a, vec2(x, y), c);
        assert_eq!(at(700.0, 500.0, false), None);
        assert_eq!(at(102.0, 500.0, false).unwrap().area, rect(100.0, 30.0, 600.0, 900.0));
        assert_eq!(at(1299.0, 60.0, false).unwrap().area, rect(700.0, 30.0, 600.0, 450.0));
        assert_eq!(at(100.0, 920.0, false).unwrap().area, rect(100.0, 480.0, 600.0, 450.0));
        // Over the menu bar, above the free part.
        assert_eq!(at(700.0, 5.0, false), Some(Zone { area: a, whole: true }));
        assert_eq!(at(200.0, 500.0, true).unwrap().area, rect(100.0, 30.0, 400.0, 900.0));
        assert_eq!(at(700.0, 500.0, true).unwrap().area, rect(500.0, 30.0, 400.0, 900.0));
        assert_eq!(at(510.0, 500.0, true).unwrap().area, rect(100.0, 30.0, 800.0, 900.0));
        assert_eq!(at(1300.0, 500.0, true).unwrap().area, rect(900.0, 30.0, 400.0, 900.0));
        // A screen on its side is divided downwards.
        assert_eq!(zone(rect(0.0, 0.0, 900.0, 1200.0), vec2(450.0, 100.0), true).unwrap().area, rect(0.0, 0.0, 900.0, 400.0));
    }

    #[test]
    fn the_nearest_corner_or_edge() {
        let r = rect(0.0, 0.0, 300.0, 300.0);
        assert_eq!((sides(r, vec2(10.0, 10.0)), sides(r, vec2(150.0, 290.0)), sides(r, vec2(290.0, 150.0))), ((-1, -1), (0, 1), (1, 0)));
        assert_eq!((sides(r, vec2(149.0, 151.0)), sides(r, vec2(151.0, 149.0))), ((-1, 1), (1, -1)));
    }

    /// A window of our own on a desktop nobody sees, carried by points that are only told.
    #[test]
    fn a_window_is_carried_and_put_down() {
        use ::windows::{Win32::System::StationsAndDesktops::*, core::w};
        unsafe extern "system" fn plain(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT { unsafe { DefWindowProcW(h, m, w, l) } }
        std::thread::spawn(|| unsafe {
            let desk = CreateDesktopW(w!("zei carry"), None, None, Default::default(), 0x1000_0000, None).unwrap();
            SetThreadDesktop(desk).unwrap();
            let class = WNDCLASSW { lpfnWndProc: Some(plain), lpszClassName: w!("zei carry"), ..Default::default() };
            RegisterClassW(&class);
            let w = CreateWindowExW(Default::default(), class.lpszClassName, w!("one"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 60, 100, 500, 400, None, None, None, None).unwrap();
            let pump = |ms: u64| { let t = std::time::Instant::now(); while t.elapsed().as_millis() < ms as u128 { let mut m = MSG::default(); while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { DispatchMessageW(&m); } std::thread::sleep(std::time::Duration::from_millis(3)); } };
            let stands = || { let mut r = RECT::default(); GetWindowRect(w, &mut r).unwrap(); (r.left, r.top, r.right - r.left, r.bottom - r.top) };
            let was = stands();
            let _ = ShowWindow(w, SW_MINIMIZE);
            pump(60);
            let mut c = Carried::take(w.0 as isize, (900, 700)).unwrap();
            pump(120);
            assert!(!IsIconic(w).as_bool(), "it comes out of the dock");
            c.go((1000, 640));
            pump(120);
            assert_eq!(stands(), (1000 - was.2 / 2, 640 - 16, was.2, was.3), "held by its title, as large as before");
            assert!(c.go((0, 600)).is_some_and(|z| z.is_some()), "the edge offers its half");
            c.end();
            pump(150);
            assert!(seen_rect(w.0 as isize).x < 5.0 && stands().2 > was.2);
            let mut c = Carried::take(w.0 as isize, (900, 300)).unwrap();
            c.go((700, 500));
            pump(100);
            let here = stands();
            c.back();
            pump(100);
            assert!(stands() != here, "Esc puts it back");
            let _ = DestroyWindow(w);
        }).join().unwrap();
    }
}
