// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The pieces panels are made of.
use zei_core::{settings::Accent, motion::Feel, *};
use zei_gfx::{Face, Glass, Shape, TextStyle};

use crate::{cx::Cx, host::KeyPress, ui::{Id, Touch, Ui}};

/// Blue, green, orange and red stand only where they say something.
pub const BLUE: Color = rgb(0x4FB4F5);
thread_local! { static ACCENT: std::cell::Cell<Color> = const { std::cell::Cell::new(AMBER) }; }
/// The colour of what is chosen, of buttons and of the cursor: the user's own choice.
pub fn accent() -> Color { ACCENT.get() }
pub fn set_accent(c: Color) { ACCENT.set(c); }
pub const ACCENTS: [(Accent, u32); 10] = [(Accent::Zeigarn, 0xF2A14A), (Accent::Blue, 0x0A84FF), (Accent::Purple, 0x9D5CF0), (Accent::Pink, 0xF2468A), (Accent::Red, 0xF24A3D), (Accent::Orange, 0xEE7F16), (Accent::Yellow, 0xCF9A00), (Accent::Green, 0x23A94B), (Accent::Teal, 0x149FB2), (Accent::Graphite, 0x7C7C86)];

pub const GREEN: Color = rgb(0x33CC7D);
pub const ORANGE: Color = AMBER;
pub const RED: Color = rgb(0xFF4B3E);
/// What is written on a colour: cream on deep ones, ink on bright ones.
pub fn ink_on(c: Color) -> Color { if c.a > 0.5 && c.luminance() > 0.40 { INK } else { CREAM } }

/// A piece of glass on the desktop that others stand on. `strength` is the user's choice of how much it covers.
pub fn panel_glass(ui: &Ui, cx: &Cx, r: Rect, radius: f32) -> Glass {
    let mut g = Glass::panel(Shape::new(r, radius), ui.dark);
    // Dark letters need more light behind them than white ones need darkness.
    // No wider than the room the windows keep around their panels, or it would end in a line.
    (g.shadow_soft, g.shadow_down) = (35.0, 8.0);
    g.tint = g.tint.alpha(if ui.dark { lerp(0.30, 0.86, cx.settings.glass_strength) } else { lerp(0.52, 0.94, cx.settings.glass_strength) });
    g
}
pub fn tile_glass(ui: &Ui, cx: &Cx, r: Rect, radius: f32) -> Glass {
    let mut g = Glass::panel(Shape::new(r, radius), ui.dark);
    g.tint = g.tint.alpha(if ui.dark { lerp(0.26, 0.80, cx.settings.glass_strength) } else { lerp(0.50, 0.92, cx.settings.glass_strength) });
    Glass { bezel: 14.0, thickness: 20.0, shadow: 0.24, shadow_soft: 22.0, shadow_down: 6.0, ..g }
}

/// A round button with an icon.
pub fn round_button(ui: &mut Ui, key: Id, at: Vec2, radius: f32, glyph: char, face: Face, on: Option<Color>) -> Touch {
    let r = Rect::centered(at, radius * 2.0, radius * 2.0);
    let t = ui.touch(key, r);
    let hot = ui.glow_of(key, t.hot || t.held);
    let press = ui.spring(key ^ 1, t.held as u8 as f32, Feel::QUICK);
    let k = 1.0 - 0.08 * press;
    let back = on.unwrap_or(ui.fill_soft().fade(1.0 + 0.8 * hot));
    ui.circle(at, radius * k, back);
    if on.is_some() && hot > 0.0 { ui.circle(at, radius * k, CREAM.alpha(0.14 * hot)); }
    let ink = on.map_or(ui.ink(), ink_on);
    ui.icon(glyph, at, radius * 1.02 * k, ink, face);
    t
}

/// An icon alone, brighter under the pointer.
pub fn plain_button(ui: &mut Ui, key: Id, at: Vec2, size: f32, glyph: char, face: Face) -> Touch {
    let t = ui.touch(key, Rect::centered(at, size * 1.9, size * 1.9));
    let hot = ui.glow_of(key, t.hot || t.held);
    let press = ui.spring(key ^ 1, t.held as u8 as f32, Feel::QUICK);
    let c = ui.soft().mix(ui.ink(), hot);
    ui.icon(glyph, at, size * (1.0 - 0.12 * press), c, face);
    t
}

pub fn text_button(ui: &mut Ui, key: Id, r: Rect, text: &str, color: Option<Color>) -> Touch {
    let t = ui.touch(key, r);
    let hot = ui.glow_of(key, t.hot || t.held);
    let press = ui.spring(key ^ 1, t.held as u8 as f32, Feel::QUICK);
    let r2 = r.scaled(1.0 - 0.03 * press);
    let back = match color { Some(c) => c.mix(CREAM, 0.14 * hot), None => ui.fill_soft().fade(1.0 + 0.9 * hot) };
    ui.round(r2, r2.h / 2.0, back);
    let ink = color.map_or(ui.ink(), ink_on);
    ui.text(text, r2.inset_xy(8.0, 0.0), &TextStyle::new(13.0, 600).color(ink).center());
    t
}

pub fn switch(ui: &mut Ui, key: Id, at: Vec2, on: bool) -> bool {
    let r = Rect::centered(at, 44.0, 26.0);
    let t = ui.touch(key, r.inset(-5.0));
    ui.is_on(key, on);
    let k = ui.spring(key, on as u8 as f32, Feel::new(0.26, 0.85));
    let press = ui.spring(key ^ 1, t.held as u8 as f32, Feel::QUICK);
    let off = ui.fill_soft().fade(1.9);
    ui.round(r, 13.0, off.mix(accent(), k.clamp(0.0, 1.0)));
    let w = 22.0 + 4.0 * press;
    ui.round(rect(lerp(r.x + 2.0, r.right() - 2.0 - w, k), r.y + 2.0, w, 22.0), 11.0, CREAM);
    t.click
}

/// A thick slider: the filled part is the value, the icon stands in it. Returns the new value while it is moved.
pub fn slider(ui: &mut Ui, cx: &Cx, key: Id, r: Rect, value: f32, glyph: char, own_glass: bool) -> Option<f32> {
    let t = ui.touch(key, r);
    let now = if t.held { ((ui.mouse().x - r.x) / r.w).clamp(0.0, 1.0) } else { value };
    let shown = if t.held { now } else { ui.spring(key, now, Feel::new(0.22, 1.0)).clamp(0.0, 1.0) };
    if t.held { ui.spring(key, now, Feel::new(0.01, 1.0)); }
    let grow = ui.spring(key ^ 1, t.held as u8 as f32, Feel::new(0.3, 0.7));
    let r = r.inset_xy(-2.0 * grow, -1.5 * grow);
    if own_glass { let g = tile_glass(ui, cx, r, r.h / 2.0); ui.glass(&g); } else { let c = ui.fill_soft(); ui.round(r, r.h / 2.0, c); }
    ui.clip_round(r, r.h / 2.0);
    let fill = if ui.dark { CREAM.alpha(0.94) } else { WHITE.alpha(0.95) };
    // It ends round, as the bar does; near nothing it goes out to the left.
    let w = r.w * shown;
    if w > 0.5 { ui.round(rect(r.x + (w - r.h).min(0.0), r.y, w.max(r.h), r.h), r.h / 2.0, fill); }
    ui.unclip_round();
    let at = vec2(r.x + r.h / 2.0 + 2.0, r.cy());
    let ink = if shown * r.w > r.h * 0.62 { INK.mix(VIOLET, 0.35) } else { ui.ink() };
    ui.icon(glyph, at, r.h * 0.46, ink, Face::IconFill);
    let to = ui.slides(key, value);
    if t.held { return Some(now); }
    if to.is_some() { return to; }
    if t.wheel != 0.0 { return Some((value + t.wheel * 0.04).clamp(0.0, 1.0)); }
    None
}

/// A line of a list that lights up under the pointer.
pub fn row(ui: &mut Ui, key: Id, r: Rect, chosen: bool) -> Touch {
    let t = ui.touch(key, r);
    let hot = ui.glow_of(key, t.hot || t.held);
    let on = ui.spring(key ^ 1, chosen as u8 as f32, Feel::new(0.16, 1.0));
    let c = ui.fill_soft();
    if hot > 0.01 || on > 0.01 { ui.round(r, 10.0, c.fade((hot * 0.75).max(on * 1.35))); }
    t
}

/// What can be typed into. The text is kept as characters, so the cursor never stands inside one.
#[derive(Default, Clone)]
pub struct Field { chars: Vec<char>, cursor: usize, mark: Option<usize>, scroll: f32, /** Several lines. */ many: bool, /** Lines the cursor is still to go up or down. */ lines: i32 }

impl Field {
    pub fn many() -> Field { Field { many: true, ..Default::default() } }
    pub fn text(&self) -> String { self.chars.iter().collect() }
    pub fn is_empty(&self) -> bool { self.chars.is_empty() }
    pub fn set(&mut self, s: &str) { self.chars = s.chars().collect(); self.cursor = self.chars.len(); self.mark = None; }
    pub fn select_all(&mut self) { self.mark = Some(0); self.cursor = self.chars.len(); }
    fn range(&self) -> Option<(usize, usize)> { self.mark.filter(|m| *m != self.cursor).map(|m| (m.min(self.cursor), m.max(self.cursor))) }
    fn cut(&mut self) -> bool {
        let Some((a, b)) = self.range() else { self.mark = None; return false };
        self.chars.drain(a..b);
        self.cursor = a;
        self.mark = None;
        true
    }
    pub fn insert(&mut self, s: &str) {
        self.cut();
        // A field is no place for a whole document: measuring it for every frame would stop everything.
        for c in s.chars().take(2000usize.saturating_sub(self.chars.len())).map(|c| if c == '\t' || c == '\n' && !self.many { ' ' } else { c }).filter(|c| !c.is_control() || *c == '\n').collect::<Vec<_>>() { self.chars.insert(self.cursor, c); self.cursor += 1; }
    }
    pub fn typed(&mut self, c: char) -> bool {
        if c.is_control() { return false; }
        self.insert(c.encode_utf8(&mut [0; 4]));
        true
    }
    /// Editing keys. True if the key was one.
    pub fn key(&mut self, k: KeyPress) -> bool {
        let word = |s: &Field, back: bool| {
            let mut i = s.cursor;
            if back { while i > 0 && s.chars[i - 1] == ' ' { i -= 1; } while i > 0 && s.chars[i - 1] != ' ' { i -= 1; } }
            else { while i < s.chars.len() && s.chars[i] != ' ' { i += 1; } while i < s.chars.len() && s.chars[i] == ' ' { i += 1; } }
            i
        };
        if self.many {
            match k.code {
                0x0D => { self.insert("\n"); return true; }
                0x26 | 0x28 => { if k.shift { self.mark.get_or_insert(self.cursor); } else { self.mark = None; } self.lines += if k.code == 0x26 { -1 } else { 1 }; return true; }
                _ => {}
            }
        }
        let (n, old) = (self.chars.len(), self.cursor);
        let to = match (k.code, k.ctrl) {
            (0x25, false) => self.range().filter(|_| !k.shift).map_or(old.saturating_sub(1), |r| r.0),
            (0x27, false) => self.range().filter(|_| !k.shift).map_or((old + 1).min(n), |r| r.1),
            (0x25, true) => word(self, true),
            (0x27, true) => word(self, false),
            (0x24, _) => 0,
            (0x23, _) => n,
            (0x08, ctrl) => { if !self.cut() { let a = if ctrl { word(self, true) } else { old.saturating_sub(1) }; self.chars.drain(a..old); self.cursor = a; } return true; }
            (0x2E, ctrl) => { if !self.cut() { let b = if ctrl { word(self, false) } else { (old + 1).min(n) }; self.chars.drain(old..b); } return true; }
            (0x41, true) if !k.alt => { self.select_all(); return true; }
            (c @ (0x43 | 0x58), true) if !k.alt => {
                if let Some((a, b)) = self.range() { crate::clip_text::set(&self.chars[a..b].iter().collect::<String>()); if c == 0x58 { self.cut(); } }
                return true;
            }
            (0x56, true) if !k.alt => { if let Some(s) = crate::clip_text::get() { self.insert(&s); } return true; }
            _ => return false,
        };
        if k.shift { self.mark.get_or_insert(old); } else { self.mark = None; }
        self.cursor = to;
        true
    }

    /// A sheet to write on: the lines break at its edge, and it scrolls when there are more than fit.
    pub fn draw_many(&mut self, ui: &mut Ui, cx: &mut Cx, key: Id, r: Rect, style: &TextStyle, hint: &str, focused: bool) -> Touch {
        let text = self.text();
        // DirectWrite counts in UTF-16.
        let wide = |chars: &[char]| chars.iter().map(|c| c.len_utf16() as u32).sum::<u32>();
        let narrow = |chars: &[char], n: u32| { let mut at = 0; chars.iter().position(|c| { let here = at; at += c.len_utf16() as u32; here >= n }).unwrap_or(chars.len()) };
        let t = ui.touch(key, r);
        let gpu = cx.gpu.clone();
        let (mut at, mut tall) = gpu.caret(&text, style, r.w, wide(&self.chars[..self.cursor]));
        if self.lines != 0 {
            let to = vec2(at.x, at.y + tall * (0.5 + self.lines as f32));
            self.lines = 0;
            self.cursor = narrow(&self.chars, gpu.letter_at(&text, style, r.w, to));
            (at, tall) = gpu.caret(&text, style, r.w, wide(&self.chars[..self.cursor]));
        }
        let all = gpu.measure(&text, style, r.w).y;
        if t.wheel != 0.0 { self.scroll = (self.scroll - t.wheel * 40.0).clamp(0.0, (all - r.h).max(0.0)); }
        if t.held && focused {
            let p = ui.mouse();
            let i = narrow(&self.chars, gpu.letter_at(&text, style, r.w, vec2(p.x - r.x, p.y - r.y + self.scroll)));
            if t.drag.is_none() { self.mark = Some(i); }
            self.cursor = i;
            (at, tall) = gpu.caret(&text, style, r.w, wide(&self.chars[..self.cursor]));
        }
        if focused && t.wheel == 0.0 { self.scroll = self.scroll.clamp((at.y + tall - r.h).max(0.0), at.y.max(0.0)); }
        ui.clip(r.inset(-2.0));
        if self.chars.is_empty() { let c = ui.faint(); ui.text(hint, r, &TextStyle { color: c, ..*style }); }
        if let Some((a, b)) = self.range() {
            // One bar for each line it runs over.
            let (mut p, h) = gpu.caret(&text, style, r.w, wide(&self.chars[..a]));
            let (end, _) = gpu.caret(&text, style, r.w, wide(&self.chars[..b]));
            for _ in 0..60 {
                let last = p.y + h * 0.5 > end.y;
                let x = if last { end.x } else { r.w };
                ui.round(rect(r.x + p.x, r.y + p.y - self.scroll, (x - p.x).max(3.0), h), 3.0, accent().alpha(0.4));
                if last { break; }
                p = vec2(0.0, p.y + h);
            }
        }
        ui.text(&text, rect(r.x, r.y - self.scroll, r.w, 4000.0), style);
        if focused {
            let ms = std::time::SystemTime::UNIX_EPOCH.elapsed().unwrap_or_default().as_millis() % 1060;
            if ms < 530 { let c = ui.mark(); ui.round(rect(r.x + at.x - 0.9, r.y + at.y - self.scroll + 1.0, 1.8, tall - 2.0), 0.9, c); }
            cx.redraw_in((530 - ms % 530) as u64);
        }
        ui.unclip();
        t
    }

    pub fn draw(&mut self, ui: &mut Ui, cx: &mut Cx, key: Id, r: Rect, style: &TextStyle, hint: &str, focused: bool) -> Touch {
        let t = ui.touch(key, r);
        let width = |ui: &Ui, n: usize, s: &Field| ui.measure(&s.chars[..n].iter().collect::<String>(), style).x;
        let caret = width(ui, self.cursor, self);
        if caret - self.scroll > r.w - 4.0 { self.scroll = caret - r.w + 4.0; }
        if caret < self.scroll { self.scroll = caret; }
        if t.held {
            let x = ui.mouse().x - r.x + self.scroll;
            let i = (0..=self.chars.len()).min_by(|a, b| (width(ui, *a, self) - x).abs().total_cmp(&(width(ui, *b, self) - x).abs())).unwrap_or(0);
            if t.drag.is_none() { self.mark = Some(i); }
            self.cursor = i;
        }
        ui.clip(r);
        if self.chars.is_empty() { let c = ui.faint(); ui.text(hint, r, &TextStyle { color: c, ..*style }); }
        let line = style.size * 1.3;
        if let Some((a, b)) = self.range() {
            let (x0, x1) = (width(ui, a, self), width(ui, b, self));
            ui.round(rect(r.x + x0 - self.scroll, r.cy() - line / 2.0, x1 - x0, line), 3.0, accent().alpha(0.45));
        }
        ui.text(&self.text(), rect(r.x - self.scroll, r.y, 4000.0, r.h), style);
        if focused {
            let x = ui.spring(key ^ 7, caret, Feel::new(0.08, 1.0));
            let ms = std::time::SystemTime::UNIX_EPOCH.elapsed().unwrap_or_default().as_millis() % 1060;
            if ms < 530 || ui.moving { let c = ui.mark(); ui.round(rect(r.x + x - self.scroll, r.cy() - line / 2.0, 1.8, line), 0.9, c); }
            cx.redraw_in((530 - ms % 530) as u64);
        }
        ui.unclip();
        t
    }
}

/// Clips to `r` and moves what is inside by the wheel. Call `scroll_end` after drawing with the height drawn.
pub fn scroll_begin(ui: &mut Ui, key: Id, r: Rect, content: f32) -> f32 { scroll_shaded(ui, key, r, content, 0.0) }
/// The same with so much room at both sides for the shadows of what is in it.
pub fn scroll_shaded(ui: &mut Ui, key: Id, r: Rect, content: f32, room: f32) -> f32 {
    let t = ui.back(key, r);
    let max = (content - r.h).max(0.0);
    ui.list_begin(key, max, r.h);
    let mut to = ui.s.scrolls.get(&key).copied().unwrap_or(0.0);
    // The wheel counts wherever the pointer is inside, on top of rows too.
    let _ = t;
    let inside = ui.inside() && r.contains(ui.mouse());
    if inside && ui.wheel() != 0.0 { to -= ui.wheel() * 84.0; }
    to = to.clamp(0.0, max);
    ui.s.scrolls.insert(key, to);
    let y = ui.spring(key, to, Feel::new(0.2, 1.0));
    ui.clip(r.inset_xy(-room, 0.0));
    ui.clip_hits(r);
    if max > 1.0 {
        let h = (r.h * r.h / content).max(28.0);
        let on = ui.glow_of(key ^ 3, inside);
        let c = ui.faint().fade(0.8 * on);
        ui.round(rect(r.right() - 5.0, r.y + 3.0 + (r.h - h - 6.0) * (y / max), 3.0, h), 1.5, c);
    }
    y
}
pub fn scroll_end(ui: &mut Ui) { ui.unclip(); ui.unclip_hits(); ui.list_end(); }
/// Moves a scrolled list so that a line of it can be seen.
pub fn scroll_to(ui: &mut Ui, key: Id, r_h: f32, y: f32, h: f32) {
    let s = ui.s.scrolls.entry(key).or_default();
    if y < *s { *s = y; } else if y + h > *s + r_h { *s = y + h - r_h; }
}

/// "%60", in English "60%".
pub fn percent(v: impl Into<f64>) -> String { let v: f64 = v.into(); if crate::english() { format!("{v:.0}%") } else { format!("%{v:.0}") } }

pub fn heading(ui: &mut Ui, text: &str, r: Rect) { let c = ui.soft(); ui.text(text, r, &TextStyle::new(12.0, 600).color(c)); }

