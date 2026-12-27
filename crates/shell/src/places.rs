// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Windows and their places: one put somewhere, all beside each other, and one that slides in from the top.
//! Everything is done on a thread of its own: a program that hangs must not hold us up.
use std::sync::{Mutex, OnceLock, mpsc::{Sender, channel}};

use ::windows::Win32::{
    Foundation::*,
    Graphics::{Dwm::DwmFlush, Gdi::*},
    UI::WindowsAndMessaging::*,
};
use zei_core::{Rect, rect};

use crate::windows::{could_be_program, seen_rect};

/// Where a window stands: the part of its screen's free area (left, top, width, height, each 0…1), and how.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Stand { pub part: [f32; 4], pub whole: bool, pub small: bool }

fn h(w: isize) -> HWND { HWND(w as _) }
fn style(w: isize) -> u32 { unsafe { GetWindowLongPtrW(h(w), GWL_STYLE) as u32 } }

pub fn exists(w: isize) -> bool { unsafe { IsWindow(Some(h(w))) }.as_bool() }
/// It can be given any size; a splash screen or a small question can not.
pub fn sizable(w: isize) -> bool { style(w) & WS_THICKFRAME.0 != 0 && could_be_program(h(w)) }
pub fn is_on_top(w: isize) -> bool { unsafe { GetWindowLongPtrW(h(w), GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 } }

/// The free part of the screen a window is on.
pub fn free_area(w: isize) -> Rect { free_part(unsafe { MonitorFromWindow(h(w), MONITOR_DEFAULTTONEAREST) }) }
pub fn free_area_of(screen: isize) -> Rect { free_part(HMONITOR(screen as _)) }
fn free_part(m: HMONITOR) -> Rect {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    if unsafe { GetMonitorInfoW(m, &mut info) }.as_bool() { crate::util::to_rect(info.rcWork) } else { Rect::ZERO }
}

/// How a window stands now; a minimised one as it will be when it comes back.
pub fn stand(w: isize) -> Option<Stand> {
    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    unsafe { GetWindowPlacement(h(w), &mut p).ok()?; }
    let small = p.showCmd == SW_SHOWMINIMIZED.0 as u32;
    let whole = p.showCmd == SW_SHOWMAXIMIZED.0 as u32 || small && p.flags.0 & WPF_RESTORETOMAXIMIZED.0 != 0;
    let a = free_area(w);
    if a.is_empty() { return None; }
    let r = if small || whole { crate::util::to_rect(p.rcNormalPosition) } else { seen_rect(w) };
    Some(Stand { part: [(r.x - a.x) / a.w, (r.y - a.y) / a.h, r.w / a.w, r.h / a.h], whole, small })
}

/// The place this means on a screen: never so far out that it could not be reached.
pub fn area_of(s: &Stand, free: Rect) -> Rect {
    let [x, y, w, h] = s.part;
    let (w, h) = ((w * free.w).clamp(160.0, free.w), (h * free.h).clamp(80.0, free.h));
    rect((free.x + x * free.w).clamp(free.x, free.right() - w), (free.y + y * free.h).clamp(free.y, free.bottom() - h), w, h)
}

/// Places for `n` windows beside each other: the first has the most room.
pub fn tiles(free: Rect, n: usize, gap: f32) -> Vec<Rect> {
    if n == 0 { return vec![]; }
    let part = |x: f32, y: f32, w: f32, h: f32| rect(free.x + free.w * x, free.y + free.h * y, free.w * w, free.h * h);
    let wide = free.w >= free.h;
    let all: Vec<Rect> = match n {
        1 => vec![free],
        2 | 3 => {
            let rest = (n - 1) as f32;
            let first = if wide { part(0.0, 0.0, 0.5, 1.0) } else { part(0.0, 0.0, 1.0, 0.5) };
            std::iter::once(first).chain((0..n - 1).map(|i| if wide { part(0.5, i as f32 / rest, 0.5, 1.0 / rest) } else { part(i as f32 / rest, 0.5, 1.0 / rest, 0.5) })).collect()
        }
        _ => {
            // Rows as even as they go; the shorter ones come first and so have the wider windows.
            let columns = (n as f32 * if wide { 1.3 } else { 0.6 }).sqrt().ceil().max(1.0) as usize;
            let rows = n.div_ceil(columns);
            let (each, more) = (n / rows, n % rows);
            (0..rows).flat_map(|r| { let c = each + (r >= rows - more) as usize; (0..c).map(move |i| (r, i, c)) })
                .map(|(r, i, c)| part(i as f32 / c as f32, r as f32 / rows as f32, 1.0 / c as f32, 1.0 / rows as f32)).collect()
        }
    };
    // The gap lies between them and around them alike.
    let g = if n == 1 { 0.0 } else { gap / 2.0 };
    all.into_iter().map(|r| {
        let (l, t) = (r.x + if r.x <= free.x + 1.0 { 2.0 * g } else { g }, r.y + if r.y <= free.y + 1.0 { 2.0 * g } else { g });
        let (rr, b) = (r.right() - if r.right() >= free.right() - 1.0 { 2.0 * g } else { g }, r.bottom() - if r.bottom() >= free.bottom() - 1.0 { 2.0 * g } else { g });
        rect(l.round(), t.round(), (rr - l).round(), (b - t).round())
    }).collect()
}

// ---- Doing it ----

enum Job {
    /// To stand exactly there, as it is seen.
    Put(isize, Rect),
    Whole(isize), Small(isize), Top(isize, bool),
    /// As they were.
    Back(Vec<(isize, WINDOWPLACEMENT)>),
    In(isize, Rect), Out(isize),
}
unsafe impl Send for Job {}

fn hand(job: Job) {
    static HAND: OnceLock<Mutex<Sender<Job>>> = OnceLock::new();
    let to = HAND.get_or_init(|| {
        let (to, from) = channel::<Job>();
        crate::util::worker("places", move || { while let Ok(j) = from.recv() { unsafe { run(j); } } });
        Mutex::new(to)
    });
    if let Ok(to) = to.lock() { let _ = to.send(job); }
}

pub fn put(w: isize, area: Rect) { hand(Job::Put(w, area)); }
pub fn whole(w: isize) { hand(Job::Whole(w)); }
pub fn small(w: isize) { hand(Job::Small(w)); }
pub fn on_top(w: isize, on: bool) { hand(Job::Top(w, on)); }
/// Slides in from the top edge, over everything, and gets the keyboard.
pub fn slide_in(w: isize, area: Rect) { hand(Job::In(w, area)); }
/// Slides out again and lies minimised until it is called.
pub fn slide_out(w: isize) { hand(Job::Out(w)); }
pub fn stand_as(w: isize, s: &Stand, free: Rect) {
    put(w, area_of(s, free));
    if s.whole { whole(w); }
    if s.small { small(w); }
}

/// How windows stood, for `back`.
pub struct Before(Vec<(isize, WINDOWPLACEMENT)>);
pub fn remember(windows: &[isize]) -> Before {
    Before(windows.iter().filter_map(|w| { let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() }; unsafe { GetWindowPlacement(h(*w), &mut p) }.ok().map(|_| (*w, p)) }).collect())
}
impl Before { pub fn windows(&self) -> impl Iterator<Item = isize> { self.0.iter().map(|w| w.0) } pub fn back(self) { hand(Job::Back(self.0)); } }

const QUIET: SET_WINDOW_POS_FLAGS = SET_WINDOW_POS_FLAGS(SWP_NOZORDER.0 | SWP_NOOWNERZORDER.0 | SWP_NOACTIVATE.0 | SWP_ASYNCWINDOWPOS.0);

/// The place with the borders nobody sees.
fn outer(w: isize, area: Rect) -> RECT {
    let mut now = RECT::default();
    if unsafe { GetWindowRect(h(w), &mut now) }.is_err() || unsafe { IsIconic(h(w)) }.as_bool() { return RECT { left: area.x as i32, top: area.y as i32, right: area.right() as i32, bottom: area.bottom() as i32 }; }
    let s = seen_rect(w);
    let side = |v: f32| (v as i32).clamp(0, 24);
    RECT { left: area.x as i32 - side(s.x - now.left as f32), top: area.y as i32 - side(s.y - now.top as f32), right: area.right() as i32 + side(now.right as f32 - s.right()), bottom: area.bottom() as i32 + side(now.bottom as f32 - s.bottom()) }
}

unsafe fn run(job: Job) {
    unsafe {
        match job {
            Job::Put(w, area) => {
                if !exists(w) { return; }
                if IsIconic(h(w)).as_bool() || IsZoomed(h(w)).as_bool() { let _ = ShowWindow(h(w), SW_SHOWNOACTIVATE); }
                // Twice: on a screen of another scale the borders are only right once it is there.
                for _ in 0..2 { let r = outer(w, area); let _ = SetWindowPos(h(w), None, r.left, r.top, r.right - r.left, r.bottom - r.top, QUIET); let _ = DwmFlush(); }
            }
            Job::Whole(w) => { let _ = ShowWindowAsync(h(w), SW_MAXIMIZE); }
            Job::Small(w) => { let _ = ShowWindowAsync(h(w), SW_SHOWMINNOACTIVE); }
            Job::Top(w, on) => { let _ = SetWindowPos(h(w), Some(if on { HWND_TOPMOST } else { HWND_NOTOPMOST }), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS); }
            Job::Back(all) => for (w, mut p) in all { if exists(w) { p.flags = WPF_ASYNCWINDOWPLACEMENT; if p.showCmd == SW_SHOWNORMAL.0 as u32 { p.showCmd = SW_SHOWNOACTIVATE.0 as u32; } let _ = SetWindowPlacement(h(w), &p); } },
            Job::In(w, area) => {
                if !exists(w) { return; }
                let above = rect(area.x, area.y - area.h - 60.0, area.w, area.h);
                if IsIconic(h(w)).as_bool() || IsZoomed(h(w)).as_bool() {
                    // It comes back where nobody sees it.
                    let p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, showCmd: SW_SHOWNOACTIVATE.0 as u32, rcNormalPosition: RECT { left: above.x as i32, top: above.y as i32, right: above.right() as i32, bottom: above.bottom() as i32 }, ..Default::default() };
                    let _ = SetWindowPlacement(h(w), &p);
                }
                let r = outer(w, above);
                let _ = SetWindowPos(h(w), Some(HWND_TOPMOST), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                crate::windows::activate(w);
                glide(w, r.left, r.top, outer(w, area).top);
            }
            Job::Out(w) => {
                if !exists(w) { return; }
                let mut r = RECT::default();
                if GetWindowRect(h(w), &mut r).is_ok() && !IsIconic(h(w)).as_bool() {
                    let up = free_area(w).y as i32 - (r.bottom - r.top) - 40;
                    glide(w, r.left, r.top, up);
                }
                let _ = SetWindowPos(h(w), Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
                let _ = ShowWindowAsync(h(w), SW_MINIMIZE);
            }
        }
    }
}

/// Moves a window up or down, once for each picture, slower towards the end.
unsafe fn glide(w: isize, x: i32, from: i32, to: i32) {
    const LONG: f32 = 0.18;
    let start = std::time::Instant::now();
    loop {
        let t = (start.elapsed().as_secs_f32() / LONG).min(1.0);
        let y = from + ((to - from) as f32 * (1.0 - (1.0 - t).powi(3))).round() as i32;
        unsafe {
            let _ = SetWindowPos(h(w), None, x, y, 0, 0, QUIET | SWP_NOSIZE);
            if t >= 1.0 { return; }
            let _ = DwmFlush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beside_each_other_without_lying_over_each_other() {
        for free in [rect(0.0, 32.0, 2560.0, 1408.0), rect(-1080.0, 0.0, 1080.0, 1920.0)] {
            for n in 1..=12 {
                let t = tiles(free, n, 10.0);
                assert_eq!(t.len(), n);
                for (i, a) in t.iter().enumerate() {
                    assert!(a.x >= free.x && a.y >= free.y && a.right() <= free.right() + 0.5 && a.bottom() <= free.bottom() + 0.5, "{n}: {a:?}");
                    assert!(a.w > 150.0 && a.h > 150.0, "{n}: {a:?}");
                    for b in &t[i + 1..] { let c = a.intersect(b); assert!(c.w <= 0.0 || c.h <= 0.0, "{n}: {a:?} {b:?}"); }
                }
            }
        }
        assert_eq!(tiles(rect(0.0, 0.0, 1000.0, 600.0), 2, 0.0), vec![rect(0.0, 0.0, 500.0, 600.0), rect(500.0, 0.0, 500.0, 600.0)]);
    }

    /// With windows of our own on a desktop nobody sees: put, whole, back, and sliding in and out.
    #[test]
    fn on_a_desktop_of_its_own() {
        use ::windows::{Win32::System::StationsAndDesktops::*, core::w};
        unsafe extern "system" fn plain(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT { unsafe { DefWindowProcW(h, m, w, l) } }
        std::thread::spawn(|| unsafe {
            let desk = CreateDesktopW(w!("zei places"), None, None, Default::default(), 0x1000_0000, None).unwrap();
            SetThreadDesktop(desk).unwrap();
            let class = WNDCLASSW { lpfnWndProc: Some(plain), lpszClassName: w!("zei places"), ..Default::default() };
            RegisterClassW(&class);
            let make = |x: i32| CreateWindowExW(Default::default(), class.lpszClassName, w!("one"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, x, 100, 500, 400, None, None, None, None).unwrap().0 as isize;
            let pump = |ms: u64| { let t = std::time::Instant::now(); while t.elapsed().as_millis() < ms as u128 { let mut m = MSG::default(); while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { DispatchMessageW(&m); } std::thread::sleep(std::time::Duration::from_millis(4)); } };
            // A busy computer needs longer than a quiet one: up to four seconds, and no longer than it takes.
            let until = |what: &dyn Fn() -> bool| { for _ in 0..80 { pump(50); if what() { return true; } } false };
            let (a, b) = (make(50), make(300));
            assert!(sizable(a) && exists(b));
            let free = free_area(a);
            let is = |w: isize, r: Rect| { let s = seen_rect(w); (s.x - r.x).abs() < 3.0 && (s.y - r.y).abs() < 3.0 && (s.w - r.w).abs() < 3.0 && (s.h - r.h).abs() < 3.0 };
            let before = remember(&[a, b]);
            let was = seen_rect(a);
            let t = tiles(free, 2, 10.0);
            put(a, t[0]); put(b, t[1]);
            assert!(until(&|| is(a, t[0]) && is(b, t[1])), "{:?} {:?}", seen_rect(a), t[0]);
            let s = stand(a).unwrap();
            assert!(!s.whole && (area_of(&s, free).w - t[0].w).abs() < 3.0);
            whole(a);
            assert!(until(&|| stand(a).unwrap().whole));
            before.back();
            assert!(until(&|| !stand(a).unwrap().whole && is(a, was)), "{:?} {was:?}", seen_rect(a));
            let r = rect(free.x + 200.0, free.y + 6.0, 900.0, 500.0);
            slide_in(b, r);
            assert!(until(&|| is(b, r) && is_on_top(b)), "{:?}", seen_rect(b));
            pump(300); // the glide is over before the next one begins
            slide_out(b);
            assert!(until(&|| IsIconic(h(b)).as_bool() && !is_on_top(b)));
            slide_in(b, r);
            assert!(until(&|| is(b, r) && !IsIconic(h(b)).as_bool()), "{:?}", seen_rect(b));
            let _ = (DestroyWindow(h(a)), DestroyWindow(h(b)));
            assert!(!exists(a));
        }).join().unwrap();
    }

    #[test]
    fn a_kept_place_fits_any_screen() {
        let s = Stand { part: [0.5, 0.0, 0.5, 1.0], whole: false, small: false };
        assert_eq!(area_of(&s, rect(0.0, 30.0, 1000.0, 700.0)), rect(500.0, 30.0, 500.0, 700.0));
        // Kept half outside: brought back in.
        let s = Stand { part: [0.9, -0.2, 0.5, 0.5], whole: false, small: false };
        assert_eq!(area_of(&s, rect(0.0, 30.0, 1000.0, 700.0)), rect(500.0, 30.0, 500.0, 350.0));
    }
}
