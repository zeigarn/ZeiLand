//! Plays the program on a stage: `--do="m 1280 1400; w 400; s 0 1200 2560 240 out.png"` moves a pretended pointer and
//! takes pictures of our windows over the wallpaper. Nothing shows on the real screen and nothing real is touched.
use std::{path::Path, time::{Duration, Instant}};

use zei_core::{Pixels, Rect, vec2};
use zei_shell::Win;

use crate::{cx::Cx, host::{self, KeyPress, Raw}, ui::{Button, Pointer}};

pub struct Script { steps: std::vec::IntoIter<String>, pub next: Instant, at: (f32, f32), over: isize, pub shots: Vec<(Rect, String)> }

impl Script {
    pub fn new(text: &str) -> Script {
        let steps: Vec<String> = text.split(';').map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect();
        Script { steps: steps.into_iter(), next: Instant::now() + Duration::from_millis(100), at: (0.0, 0.0), over: 0, shots: vec![] }
    }

    /// Does what is due. True at the end.
    pub fn step(&mut self, windows: &[(isize, Rect)]) -> bool {
        while Instant::now() >= self.next {
            let Some(step) = self.steps.next() else { return true };
            let (what, rest) = step.split_once(' ').unwrap_or((&step, ""));
            let n: Vec<f32> = rest.split(' ').filter_map(|v| v.parse().ok()).collect();
            if let ("m", [x, y, ..]) = (what, n.as_slice()) {
                self.at = (*x, *y);
                let over = windows.iter().rev().find(|w| w.1.contains(vec2(*x, *y))).map_or(0, |w| w.0);
                if over != self.over && self.over != 0 { host::push(Raw::Pointer(self.over, Pointer::Leave)); }
                self.over = over;
            }
            let area = windows.iter().find(|w| w.0 == self.over).map_or(Rect::ZERO, |w| w.1);
            let at = vec2(self.at.0 - area.x, self.at.1 - area.y);
            let point = |p: Pointer| host::push(Raw::Pointer(self.over, p));
            let last = windows.last().map_or(0, |w| w.0);
            match what {
                "m" => point(Pointer::Move(at)),
                "d" => point(Pointer::Down(Button::Left, at)),
                "u" => point(Pointer::Up(Button::Left, at)),
                "c" => { point(Pointer::Down(Button::Left, at)); point(Pointer::Up(Button::Left, at)); }
                "r" => { point(Pointer::Down(Button::Right, at)); point(Pointer::Up(Button::Right, at)); }
                "z" => point(Pointer::Wheel(at, n.first().copied().unwrap_or(-1.0))),
                "k" => host::push(Raw::Key(last, KeyPress { code: n.first().copied().unwrap_or(0.0) as u16, ctrl: false, shift: false, alt: false })),
                "t" => for c in rest.chars() { host::push(Raw::Char(last, c)); },
                "w" => { self.next = Instant::now() + Duration::from_millis(n.first().copied().unwrap_or(100.0) as u64); return false; }
                "s" => if let ([x, y, w, h], Some(file)) = (n.as_slice(), rest.rsplit(' ').next()) {
                    self.shots.push((zei_core::rect(*x, *y, *w, *h), file.to_owned()));
                    self.next = Instant::now() + Duration::from_millis(30);
                    return false;
                },
                _ => eprintln!("unknown step: {step}"),
            }
        }
        false
    }
}

/// Lays a window's picture over the stage.
pub fn lay(on: &mut Pixels, p: &Pixels, r: Rect) {
    let (ox, oy) = (r.x as i32, r.y as i32);
    for y in 0..p.h as i32 { for x in 0..p.w as i32 {
        let (tx, ty) = (x + ox, y + oy);
        if tx < 0 || ty < 0 || tx >= on.w as i32 || ty >= on.h as i32 { continue; }
        let a = p.at(x as u32, y as u32);
        if a == [0; 4] { continue; }
        let mut b = on.at(tx as u32, ty as u32);
        for c in 0..3 { b[c] = (a[c] as u32 + b[c] as u32 * (255 - a[3] as u32) / 255).min(255) as u8; }
        b[3] = 255;
        on.set(tx as u32, ty as u32, b);
    } }
}

pub fn save(stage: &Pixels, area: Rect, file: &str) {
    let area = area.intersect(&zei_core::rect(0.0, 0.0, stage.w as f32, stage.h as f32));
    let mut out = Pixels::new(area.w as u32, area.h as u32);
    for y in 0..out.h { for x in 0..out.w { let mut p = stage.at(x + area.x as u32, y + area.y as u32); p[3] = 255; out.set(x, y, p); } }
    if let Err(e) = zei_gfx::save_png(&out, Path::new(file)) { eprintln!("{file}: {e:?}"); }
}

/// A few open windows that are not there, so that pictures never show what the user has open.
pub fn pretend_windows(cx: &mut Cx) {
    let screen = cx.screens.first().map_or(0, |s| s.info.handle);
    let titles = [("Microsoft.Windows.Explorer", "Belgeler"), ("Brave", "Yeni Sekme - Brave"), ("Brave", "ZeiLand - GitHub"), ("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", "PowerShell"), ("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "notlar.txt")];
    cx.windows.list = titles.iter().enumerate().filter(|(_, t)| cx.apps.by_id(t.0).is_some()).map(|(i, t)| Win {
        hwnd: -(i as isize) - 10, title: t.1.into(), app: t.0.into(), program: None, pid: 0, minimized: false, screen,
    }).collect();
    cx.windows.recent = cx.windows.list.iter().map(|w| w.hwnd).collect();
    cx.windows.active = cx.windows.recent.get(1).copied().unwrap_or(0);
}
