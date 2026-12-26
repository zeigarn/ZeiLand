//! Tries the program out by itself: `--do="m 1280 1400; w 400; s 0 1200 2560 240 out.png"` moves a pretended pointer
//! (the real one stays where it is) and takes pictures of parts of the screen.
use std::{path::Path, time::{Duration, Instant}};

use windows::Win32::{Foundation::*, Graphics::Gdi::*, UI::{Controls::WM_MOUSELEAVE, WindowsAndMessaging::*}};
use zei_core::{Pixels, Rect, vec2};

pub struct Script { steps: std::vec::IntoIter<String>, pub next: Instant, at: (i32, i32), over: isize }

impl Script {
    pub fn new(text: &str) -> Script {
        crate::host::PRETEND.store(true, std::sync::atomic::Ordering::Relaxed);
        let steps: Vec<String> = text.split(';').map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect();
        Script { steps: steps.into_iter(), next: Instant::now() + Duration::from_millis(300), at: (0, 0), over: 0 }
    }

    /// Does what is due. True at the end.
    pub fn step(&mut self, windows: &[(isize, Rect)]) -> bool {
        while Instant::now() >= self.next {
            let Some(step) = self.steps.next() else { return true };
            let (what, rest) = step.split_once(' ').unwrap_or((&step, ""));
            let n: Vec<i32> = rest.split(' ').filter_map(|v| v.parse().ok()).collect();
            let send = |h: isize, m: u32, w: usize, l: isize| unsafe { let _ = PostMessageW(Some(HWND(h as _)), m, WPARAM(if (WM_MOUSEFIRST..=WM_MOUSELAST).contains(&m) || m == WM_MOUSELEAVE { w | crate::host::PRETENDED } else { w }), LPARAM(l)); };
            if let ("m", [x, y, ..]) = (what, n.as_slice()) {
                self.at = (*x, *y);
                let over = windows.iter().rev().find(|w| w.1.contains(vec2(*x as f32, *y as f32))).map_or(0, |w| w.0);
                if over != self.over && self.over != 0 { send(self.over, WM_MOUSELEAVE, 0, 0); }
                self.over = over;
            }
            let area = windows.iter().find(|w| w.0 == self.over).map_or(Rect::ZERO, |w| w.1);
            let at = ((self.at.1 - area.y as i32) as isize) << 16 | (self.at.0 - area.x as i32) as isize & 0xFFFF;
            match what {
                "m" => send(self.over, WM_MOUSEMOVE, 0, at),
                "d" => send(self.over, WM_LBUTTONDOWN, 0, at),
                "u" => send(self.over, WM_LBUTTONUP, 0, at),
                "c" => { send(self.over, WM_LBUTTONDOWN, 0, at); send(self.over, WM_LBUTTONUP, 0, at); }
                "r" => { send(self.over, WM_RBUTTONDOWN, 0, at); send(self.over, WM_RBUTTONUP, 0, at); }
                "k" => if let (Some(k), Some(w)) = (n.first(), windows.last()) { send(w.0, WM_KEYDOWN, *k as usize, 0); send(w.0, WM_KEYUP, *k as usize, 0); },
                "t" => if let Some(w) = windows.last() { for c in rest.encode_utf16() { send(w.0, WM_CHAR, c as usize, 0); } },
                "w" => { self.next = Instant::now() + Duration::from_millis(*n.first().unwrap_or(&100) as u64); return false; }
                "s" => if let ([x, y, w, h], Some(file)) = (n.as_slice(), rest.rsplit(' ').next()) {
                    if let Some(px) = screen(*x, *y, *w, *h) { let _ = zei_gfx::save_png(&px, Path::new(file)); }
                },
                _ => eprintln!("unknown step: {step}"),
            }
        }
        false
    }
}

/// A part of the screen as it is seen.
pub fn screen(x: i32, y: i32, w: i32, h: i32) -> Option<Pixels> {
    unsafe {
        let from = GetDC(None);
        let to = CreateCompatibleDC(Some(from));
        let bitmap = CreateCompatibleBitmap(from, w, h);
        let old = SelectObject(to, bitmap.into());
        let ok = BitBlt(to, 0, 0, w, h, Some(from), x, y, SRCCOPY | CAPTUREBLT).is_ok();
        SelectObject(to, old);
        let mut px = if ok { zei_shell::util::bitmap_pixels(bitmap) } else { None };
        if let Some(p) = &mut px { for q in p.data.as_chunks_mut::<4>().0 { q[3] = 255; } }
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(to);
        ReleaseDC(None, from);
        px
    }
}
