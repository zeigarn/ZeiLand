// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! A picture of the screen, standing still: a part of it, a window or all of it is chosen, drawn on, and copied, saved,
//! kept in sight or read. The same picture serves for picking a colour.
use std::{rc::Rc, time::Instant};

use zei_core::{motion::Feel, *};
use zei_gfx::{Backdrop, Face, Gpu, Image, Painter, Surface, TextStyle, Seg, icon};
use zei_shell::Screen;

use crate::{cx::{Action, At, Cx, Panel, Room, View}, host::KeyPress, island, tr, ui::{Ui, id}, widgets::*};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum For { Picture, Text, Colour }

pub struct Taken {
    pub px: Pixels, pub image: Image, pub backdrop: Rc<Backdrop>, pub screen: usize, pub what: For,
    /// Where the windows stood, topmost first, in pixels of this screen.
    pub windows: Vec<Rect>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
enum Tool { Arrow, Box, Pen, Marker, Text, Number, Hide }
const TOOLS: [(Tool, char, &str, &str); 7] = [
    (Tool::Arrow, icon::ARROW_UP_RIGHT, "Ok", "Arrow"), (Tool::Box, icon::SQUARE, "Kutu", "Box"), (Tool::Pen, icon::PENCIL_SIMPLE, "Kalem", "Pen"), (Tool::Marker, icon::HIGHLIGHTER, "Fosforlu kalem", "Marker"),
    (Tool::Text, icon::TEXT_T, "Yazı", "Text"), (Tool::Number, icon::NUMBER_CIRCLE_ONE, "Sıra numarası", "Numbers"), (Tool::Hide, icon::EYE_SLASH, "Gizle", "Hide"),
];
const COLORS: [Color; 6] = [rgb(0xFF3B30), rgb(0xFF9F0A), rgb(0xFFD60A), rgb(0x30D158), rgb(0x0A84FF), rgb(0xFFFFFF)];

#[derive(Clone, Debug)]
enum Mark { Arrow(Vec2, Vec2), Box(Rect), Line(Vec<Vec2>, bool), Text(Vec2, String), Number(Vec2, u32), Hide(Rect, Vec<(Rect, Color)>) }

#[derive(Clone, Copy, PartialEq, Debug)]
enum Done { Copy, Save, Words, Pin }

/// What a press that is being dragged does.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Grab { New, Move(Rect), Size(Rect, i8, i8), Draw, Nothing }

#[derive(Default)]
pub struct Shot {
    chosen: Option<Rect>, grab: Option<Grab>, tool: Option<Tool>, color: usize,
    marks: Vec<(Mark, Color)>, drawing: Option<Mark>, typing: bool,
    clicked: Option<(Instant, Vec2)>,
}

fn between(a: Vec2, b: Vec2) -> Rect { rect(a.x.min(b.x), a.y.min(b.y), (a.x - b.x).abs(), (a.y - b.y).abs()) }

/// Squares of one colour each, so large that nothing under them can be read again.
fn squares(px: &Pixels, r: Rect, k: f32) -> Vec<(Rect, Color)> {
    let side = (r.h / 3.0).clamp(12.0, 26.0);
    let mut out = vec![];
    let (columns, rows) = ((r.w / side).ceil() as i32, (r.h / side).ceil() as i32);
    for y in 0..rows { for x in 0..columns {
        let cell = rect(r.x + x as f32 * side, r.y + y as f32 * side, side, side).intersect(&r);
        let (mut sum, mut n) = ([0f32; 3], 0f32);
        // A few points of the square are enough, and tell even less.
        for (dx, dy) in [(0.2, 0.2), (0.8, 0.2), (0.5, 0.5), (0.2, 0.8), (0.8, 0.8)] {
            let (px_x, px_y) = (((cell.x + cell.w * dx) * k) as u32, ((cell.y + cell.h * dy) * k) as u32);
            if px_x < px.w && px_y < px.h { let p = px.at(px_x, px_y); for c in 0..3 { sum[c] += p[c] as f32; } n += 1.0; }
        }
        if n > 0.0 { out.push((cell, Color { r: sum[2] / n / 255.0, g: sum[1] / n / 255.0, b: sum[0] / n / 255.0, a: 1.0 })); }
    } }
    out
}

fn draw(p: &mut Painter, m: &Mark, c: Color) {
    let line = |p: &mut Painter, points: &[Vec2], w: f32, c: Color| {
        // Through the middles, bent by the points themselves: no corners in a stroke of the hand.
        let mut s = vec![Seg::Move(points[0])];
        for w in points.windows(2) { let mid = (w[0] + w[1]) * 0.5; s.push(Seg::Curve(w[0], w[0], mid)); }
        if let Some(z) = points.last() { s.push(Seg::Line(*z)); }
        let _ = p.path(&s, false, Some(w), c);
    };
    match m {
        Mark::Arrow(a, z) => {
            let d = *z - *a;
            let len = d.length();
            if len < 4.0 { return; }
            let (u, head) = (d * (1.0 / len), (len * 0.4).clamp(10.0, 22.0));
            let n = vec2(-u.y, u.x);
            let neck = *z - u * (head * 0.8);
            p.line(*a, neck, 5.0, c);
            p.circle(*a, 2.5, c);
            let _ = p.path(&[Seg::Move(*z), Seg::Line(*z - u * head + n * (head * 0.52)), Seg::Line(neck), Seg::Line(*z - u * head - n * (head * 0.52))], true, None, c);
        }
        Mark::Box(r) => p.round_line(*r, 6.0, 4.0, c),
        Mark::Line(points, wide) => if points.len() > 1 { if *wide { line(p, points, 18.0, c.alpha(0.38)); } else { line(p, points, 4.0, c); } },
        Mark::Text(at, s) => {
            let style = TextStyle::new(24.0, 680);
            let w = p.measure(s, &style).x;
            // A soft edge in the opposite tone keeps it readable on anything.
            let edge = if c.luminance() > 0.5 { BLACK.alpha(0.55) } else { WHITE.alpha(0.6) };
            for (dx, dy) in [(-1.2, 0.0), (1.2, 0.0), (0.0, -1.2), (0.0, 1.2)] { p.text(s, rect(at.x + dx, at.y + dy, w + 8.0, 34.0), &style.color(edge)); }
            p.text(s, rect(at.x, at.y, w + 8.0, 34.0), &style.color(c));
        }
        Mark::Number(at, n) => {
            p.circle(*at, 16.0, c);
            p.ring(*at, 16.0, 2.0, WHITE.alpha(0.9));
            let ink = if c.luminance() > 0.6 { rgb(0x101013) } else { WHITE };
            p.text(&n.to_string(), Rect::centered(*at, 32.0, 32.0), &TextStyle::new(17.0, 750).color(ink).center());
        }
        Mark::Hide(_, cells) => for (r, c) in cells { p.fill(rect(r.x, r.y, r.w + 0.6, r.h + 0.6), *c); },
    }
}

impl Shot {
    /// The chosen part with everything drawn on it.
    fn picture(t: &Taken, gpu: &Gpu, chosen: Rect, marks: &[(Mark, Color)], scale: f32) -> Option<Pixels> {
        let r = chosen.times(scale);
        let r = rect(r.x.round(), r.y.round(), r.w.round().max(1.0), r.h.round().max(1.0));
        let mut s = Surface::offscreen(gpu, r.w as u32, r.h as u32).ok()?;
        s.frame(1.0, None, (0.0, 0.0), |p| {
            p.image(&t.image, rect(-r.x, -r.y, t.image.w, t.image.h), 1.0, 0.0);
            p.translate(-r.x, -r.y);
            p.enlarge(scale);
            for (m, c) in marks { draw(p, m, *c); }
        }).ok()?;
        let mut px = s.pixels().ok()?;
        for p in px.data.as_chunks_mut::<4>().0 { p[3] = 255; }
        Some(px)
    }

    fn end(&mut self, cx: &mut Cx) { cx.act(Action::Hide(Panel::Shot)); }

    /// Closes and does something with the choice; after the frame, because it needs one of its own.
    fn done(&mut self, cx: &mut Cx, scale: f32, what: Done) {
        self.finish_text();
        self.end(cx);
        let (Some(t), Some(chosen), marks) = (cx.shot.clone(), self.chosen, std::mem::take(&mut self.marks)) else { return };
        cx.act(Action::Do(Box::new(move |cx| {
            let Some(px) = Shot::picture(&t, &cx.gpu, chosen, &marks, scale) else { return };
            match what {
                Done::Copy => cx.services.keep_picture(px, false),
                Done::Save => cx.services.keep_picture(px, true),
                Done::Words => cx.services.read_words(px),
                Done::Pin => if let (Ok(img), Some(s)) = (cx.gpu.image(&px), cx.screens.get(t.screen)) {
                    let r = chosen.times(scale).offset(s.info.area.x, s.info.area.y);
                    cx.act(Action::Pin(img, r));
                },
            }
        })));
    }

    fn finish_text(&mut self) {
        self.typing = false;
        if matches!(self.marks.last(), Some((Mark::Text(_, s), _)) if s.trim().is_empty()) { self.marks.pop(); }
    }

    /// The edge or corner of the choice under a point: which sides move with it.
    fn edge(r: Rect, p: Vec2) -> Option<(i8, i8)> {
        let near = |a: f32, b: f32| (a - b).abs() < 9.0;
        if !r.inset(-9.0).contains(p) { return None; }
        let x = if near(p.x, r.x) { -1 } else if near(p.x, r.right()) { 1 } else { 0 };
        let y = if near(p.y, r.y) { -1 } else if near(p.y, r.bottom()) { 1 } else { 0 };
        (x != 0 || y != 0).then_some((x, y))
    }

    fn loupe(ui: &mut Ui, t: &Taken, at: Vec2, scale: f32, room: Room, words: &str) {
        let (px, py) = ((at.x * scale) as i32, (at.y * scale) as i32);
        const N: i32 = 7;
        let side = 9.0;
        let r = side * (N * 2 + 1) as f32;
        let mut x = at.x + 22.0;
        let mut y = at.y + 22.0;
        if x + r + 10.0 > room.w { x = at.x - r - 22.0; }
        if y + r + 44.0 > room.h { y = at.y - r - 56.0; }
        let all = rect(x, y, r, r);
        ui.round(all.inset(-3.0), 15.0, rgb(0x1C1C20));
        ui.clip_round(all, 12.0);
        for dy in -N..=N { for dx in -N..=N {
            let (sx, sy) = (px + dx, py + dy);
            let c = if sx < 0 || sy < 0 || sx >= t.px.w as i32 || sy >= t.px.h as i32 { BLACK } else { let p = t.px.at(sx as u32, sy as u32); Color { r: p[2] as f32 / 255.0, g: p[1] as f32 / 255.0, b: p[0] as f32 / 255.0, a: 1.0 } };
            ui.fill(rect(x + (dx + N) as f32 * side, y + (dy + N) as f32 * side, side + 0.5, side + 0.5), c);
        } }
        ui.unclip_round();
        ui.round_line(rect(x + N as f32 * side, y + N as f32 * side, side, side), 2.0, 1.5, WHITE);
        ui.round_line(rect(x + N as f32 * side - 1.5, y + N as f32 * side - 1.5, side + 3.0, side + 3.0), 3.0, 1.0, BLACK.alpha(0.6));
        let label = rect(x, y + r + 8.0, r, 26.0);
        ui.round(label, 13.0, rgb(0x1C1C20).alpha(0.94));
        ui.text(words, label, &TextStyle::new(12.5, 640).color(WHITE).center().tabular());
    }

    fn color_at(t: &Taken, at: Vec2, scale: f32) -> (String, Color) {
        let p = t.px.at(((at.x * scale) as u32).min(t.px.w - 1), ((at.y * scale) as u32).min(t.px.h - 1));
        (format!("#{:02X}{:02X}{:02X}", p[2], p[1], p[0]), Color { r: p[2] as f32 / 255.0, g: p[1] as f32 / 255.0, b: p[0] as f32 / 255.0, a: 1.0 })
    }

    /// Tools to draw with on the left, what to do with it on the right.
    fn tools(&mut self, ui: &mut Ui, cx: &mut Cx, r: Rect, room: Room) {
        const B: f32 = 36.0;
        let w = TOOLS.len() as f32 * B + 14.0 + if self.tool.is_some() { COLORS.len() as f32 * 24.0 + 14.0 } else { 0.0 } + B * 5.0 + 96.0 + 26.0;
        let w = ui.spring(id("shot bar w"), w, Feel::new(0.28, 0.9));
        let mut y = r.bottom() + 12.0;
        if y + 48.0 > room.h - 8.0 { y = r.y - 60.0; }
        if y < 8.0 { y = r.bottom() - 60.0; }
        let bar = rect(within(r.cx() - w / 2.0, 8.0, room.w - w - 8.0), y, w, 48.0);
        let mut g = panel_glass(ui, cx, bar, 24.0);
        g.tint = g.tint.alpha((g.tint.a + 0.2).min(0.94));
        ui.glass(&g);
        ui.touch(id("shot bar"), bar);
        let mut x = bar.x + 8.0;
        let tip = |cx: &mut Cx, t: bool, text: &str, x: f32| if t { cx.tip(text, room.desktop(vec2(x, bar.bottom() + 4.0))); };
        for (tool, glyph, turkish, english) in TOOLS {
            let at = vec2(x + B / 2.0, bar.cy());
            let on = self.tool == Some(tool);
            let t = round_button(ui, id(("shot tool", tool)), at, 15.0, glyph, Face::Icon, on.then_some(accent()));
            ui.call(id(("shot tool", tool)), tr(turkish, english));
            if t.click { self.finish_text(); self.tool = if on { None } else { Some(tool) }; }
            tip(cx, t.hot, tr(turkish, english), at.x);
            x += B;
        }
        x += 7.0;
        let line = ui.line_soft();
        ui.fill(rect(x, bar.y + 13.0, 1.0, 22.0), line);
        x += 7.0;
        if self.tool.is_some() {
            for (i, c) in COLORS.iter().enumerate() {
                let at = vec2(x + 12.0, bar.cy());
                let t = ui.touch(id(("shot color", i)), Rect::centered(at, 24.0, 36.0));
                let k = ui.spring(id(("shot color", i)), if self.color == i { 1.0 } else if t.hot { 0.6 } else { 0.0 }, Feel::QUICK);
                ui.circle(at, 7.0 + 2.5 * k, *c);
                if k > 0.05 { let ring = ui.ink().alpha(0.9 * k); ui.ring(at, 7.0 + 2.5 * k + 1.5, 1.5, ring); }
                if t.click { self.color = i; if let Some((Mark::Text(..), c)) = self.marks.last_mut().filter(|_| self.typing) { *c = COLORS[i]; } }
                x += 24.0;
            }
            x += 7.0;
            ui.fill(rect(x, bar.y + 13.0, 1.0, 22.0), line);
            x += 7.0;
        }
        let scale = room.scale;
        for (key, glyph, name) in [("undo", icon::ARROW_COUNTER_CLOCKWISE, tr("Geri al", "Undo")), ("words", icon::TEXT_AA, tr("İçindeki metni kopyala", "Copy the text in it")), ("pin", icon::PUSH_PIN, tr("Ekranda tut", "Keep on the screen")), ("save", icon::FLOPPY_DISK, tr("Kaydet", "Save")), ("shut", icon::X, tr("Vazgeç", "Cancel"))] {
            let at = vec2(x + B / 2.0, bar.cy());
            if key == "undo" && self.marks.is_empty() { ui.save(); ui.fade(0.35); }
            let t = round_button(ui, id(("shot do", key)), at, 15.0, glyph, Face::Icon, None);
            if key == "undo" && self.marks.is_empty() { ui.restore(); }
            tip(cx, t.hot, name, at.x);
            if t.click { match key {
                "undo" => { self.typing = false; self.marks.pop(); }
                "words" => self.done(cx, scale, Done::Words),
                "pin" => self.done(cx, scale, Done::Pin),
                "save" => self.done(cx, scale, Done::Save),
                _ => self.end(cx),
            } }
            x += B;
        }
        if text_button(ui, id("shot copy"), rect(bar.right() - 98.0, bar.y + 8.0, 90.0, 32.0), tr("Kopyala", "Copy"), Some(accent())).click { self.done(cx, scale, Done::Copy); }
    }
}

impl View for Shot {
    fn live(&self, _: &Cx) -> bool { false }
    fn area(&mut self, _: &mut Cx, screen: &Screen, _: At) -> Rect { screen.area }
    fn opened(&mut self, _: &mut Cx) { let color = self.color; *self = Shot { color, ..Default::default() }; }

    fn typed(&mut self, c: char, _: &mut Cx) { if self.typing && !c.is_control() && let Some((Mark::Text(_, s), _)) = self.marks.last_mut() { s.push(c); } }

    fn key(&mut self, k: KeyPress, cx: &mut Cx) -> bool {
        let scale = cx.shot.as_ref().and_then(|t| cx.screens.get(t.screen)).map_or(1.0, |s| s.info.scale);
        if self.typing {
            match k.code {
                0x1B | 0x0D => self.finish_text(),
                0x08 => if let Some((Mark::Text(_, s), _)) = self.marks.last_mut() { s.pop(); },
                _ => return false,
            }
            return true;
        }
        match (k.code, k.ctrl) {
            (0x1B, _) if self.tool.is_some() => self.tool = None,
            (0x1B, _) => self.end(cx),
            (0x5A, true) => { self.marks.pop(); }
            (0x0D | 0x20, _) | (0x43, true) => {
                // Nothing chosen: all of it.
                if self.chosen.is_none() && let Some(t) = &cx.shot { self.chosen = Some(rect(0.0, 0.0, t.px.w as f32 / scale, t.px.h as f32 / scale)); }
                match cx.shot.as_ref().map(|t| t.what) { Some(For::Picture) => self.done(cx, scale, Done::Copy), Some(For::Text) => self.done(cx, scale, Done::Words), _ => self.end(cx) }
            }
            (0x53, true) if self.chosen.is_some() => self.done(cx, scale, Done::Save),
            (0x25..=0x28, _) => if let Some(r) = &mut self.chosen {
                let (dx, dy) = match k.code { 0x25 => (-1.0, 0.0), 0x27 => (1.0, 0.0), 0x26 => (0.0, -1.0), _ => (0.0, 1.0) };
                let d = 1.0 / scale;
                if k.shift { r.w = (r.w + dx * d).max(4.0); r.h = (r.h + dy * d).max(4.0); } else { r.x += dx * d; r.y += dy * d; }
            },
            _ => return false,
        }
        true
    }

    fn draw(&mut self, ui: &mut Ui, cx: &mut Cx, room: Room) -> Option<Rect> {
        let Some(t) = cx.shot.clone() else { cx.act(Action::Hide(Panel::Shot)); return None };
        let whole = room.all();
        let scale = room.scale;
        let open = room.open.clamp(0.0, 1.0);
        ui.unfaded();
        ui.image(&t.image, whole, 1.0, 0.0);

        let mouse = ui.mouse();
        let k = id("shot");
        let touch = ui.touch(k, whole);

        // ---- The colour under the pointer, and nothing else ----
        if t.what == For::Colour {
            if ui.inside() {
                let (name, c) = Self::color_at(&t, mouse, scale);
                Self::loupe(ui, &t, mouse, scale, room, &format!("{name}   {} {} {}", (c.r * 255.0).round(), (c.g * 255.0).round(), (c.b * 255.0).round()));
                if touch.click {
                    crate::clip_text::set(&name);
                    cx.island.tell(island::Notice::long("colour", island::Face::Glyph(icon::EYEDROPPER, c), format!("{name} {}", tr("kopyalandı", "copied"))));
                    self.end(cx);
                }
            }
            self.hint(ui, cx, room, tr("Rengi almak için tıkla · Esc vazgeçer", "Click to take the colour · Esc cancels"));
            return Some(whole);
        }

        // ---- What the pointer does ----
        if touch.held && self.grab.is_none() && touch.drag.is_some() {
            let from = mouse - touch.drag.unwrap_or_default();
            self.grab = Some(match self.chosen {
                Some(r) if self.tool.is_none() && Self::edge(r, from).is_some() => { let (x, y) = Self::edge(r, from).unwrap(); Grab::Size(r, x, y) }
                Some(r) if self.tool.is_some() && r.contains(from) => Grab::Draw,
                Some(r) if self.tool.is_none() && r.contains(from) => Grab::Move(r),
                // What has been drawn is not lost to a slip of the hand.
                Some(_) if !self.marks.is_empty() => Grab::Nothing,
                _ => { self.tool = None; Grab::New }
            });
            self.finish_text();
        }
        if let (Some(g), Some(d)) = (self.grab, touch.drag) {
            let from = mouse - d;
            // Never beyond the screen, and on whole points of it.
            let snap = |r: Rect| { let r = r.times(scale); let (x, y) = (r.x.round(), r.y.round()); rect(x, y, r.right().round() - x, r.bottom().round() - y).times(1.0 / scale).intersect(&whole) };
            match g {
                Grab::New => self.chosen = Some(snap(between(from, mouse))),
                Grab::Move(r) => self.chosen = Some(snap(rect(within(r.x + d.x, 0.0, whole.w - r.w), within(r.y + d.y, 0.0, whole.h - r.h), r.w, r.h))),
                Grab::Size(r, x, y) => {
                    let (mut a, mut z) = (vec2(r.x, r.y), vec2(r.right(), r.bottom()));
                    if x < 0 { a.x += d.x; } else if x > 0 { z.x += d.x; }
                    if y < 0 { a.y += d.y; } else if y > 0 { z.y += d.y; }
                    self.chosen = Some(snap(between(a, z)));
                }
                Grab::Nothing => {}
                Grab::Draw => match (self.tool, &mut self.drawing) {
                    (Some(Tool::Pen | Tool::Marker), Some(Mark::Line(points, _))) => if points.last().is_none_or(|l| (*l - mouse).length() > 2.0) { points.push(mouse); },
                    (Some(tool), slot) => *slot = Some(match tool {
                        Tool::Arrow => Mark::Arrow(from, mouse), Tool::Box => Mark::Box(between(from, mouse)),
                        Tool::Pen => Mark::Line(vec![from], false), Tool::Marker => Mark::Line(vec![from], true),
                        Tool::Hide => { let r = between(from, mouse); Mark::Hide(r, squares(&t.px, r, scale)) }
                        Tool::Text => Mark::Text(mouse, String::new()), Tool::Number => Mark::Number(mouse, self.marks.iter().filter(|m| matches!(m.0, Mark::Number(..))).count() as u32 + 1),
                    }),
                    _ => {}
                },
            }
        }
        if !touch.held && let Some(g) = self.grab.take() {
            if let Some(m) = self.drawing.take() { if let Mark::Text(..) = m { self.typing = true; } self.marks.push((m, COLORS[self.color])); }
            if g == Grab::New && self.chosen.is_some_and(|r| r.w * scale < 4.0 || r.h * scale < 4.0) { self.chosen = None; }
            if t.what == For::Text && self.chosen.is_some() { self.done(cx, scale, Done::Words); }
        }
        // Pressed, dragged and let go between two frames.
        else if touch.dropped && self.tool.is_none() { let r = between(ui.pressed_at(), mouse).intersect(&whole); if r.w > 4.0 && r.h > 4.0 { self.chosen = Some(r); self.marks.clear(); } }
        // The window under the pointer, or the whole screen where there is none.
        let under = t.windows.iter().map(|w| w.times(1.0 / scale).intersect(&whole)).find(|w| w.contains(mouse)).unwrap_or(whole);
        if touch.click {
            let twice = self.clicked.take().is_some_and(|(at, p)| at.elapsed().as_millis() < 420 && (p - mouse).length() < 6.0);
            match (self.chosen, self.tool) {
                (Some(r), None) if twice && r.contains(mouse) => self.done(cx, scale, Done::Copy),
                (Some(r), Some(Tool::Text)) if r.contains(mouse) => { self.finish_text(); self.marks.push((Mark::Text(mouse - vec2(0.0, 17.0), String::new()), COLORS[self.color])); self.typing = true; }
                (Some(r), Some(Tool::Number)) if r.contains(mouse) => { let n = self.marks.iter().filter(|m| matches!(m.0, Mark::Number(..))).count() as u32 + 1; self.marks.push((Mark::Number(mouse, n), COLORS[self.color])); }
                (Some(r), _) if !r.contains(mouse) => { self.finish_text(); if self.marks.is_empty() { self.chosen = None; self.tool = None; } }
                (None, _) => {
                    self.chosen = Some(under);
                    if t.what == For::Text { self.done(cx, scale, Done::Words); }
                }
                _ => {}
            }
            self.clicked = Some((Instant::now(), mouse));
        }
        if touch.right { if self.chosen.is_some() { self.chosen = None; self.marks.clear(); self.tool = None; } else { self.end(cx); } }

        // ---- What is seen ----
        let light = self.chosen.or_else(|| (ui.inside() && self.grab.is_none()).then_some(under));
        let shade = BLACK.alpha(0.46 * open);
        match light {
            Some(r) => {
                let r = if self.chosen.is_some() { r } else { let f = Feel::new(0.16, 1.0); rect(ui.spring(id("ux"), r.x, f), ui.spring(id("uy"), r.y, f), ui.spring(id("uw"), r.w, f), ui.spring(id("uh"), r.h, f)) };
                ui.fill(rect(0.0, 0.0, whole.w, r.y), shade);
                ui.fill(rect(0.0, r.bottom(), whole.w, whole.h - r.bottom()), shade);
                ui.fill(rect(0.0, r.y, r.x, r.h), shade);
                ui.fill(rect(r.right(), r.y, whole.w - r.right(), r.h), shade);
                ui.clip(r);
                for (m, c) in &self.marks { draw(ui, m, *c); }
                if let Some(m) = &self.drawing { draw(ui, m, COLORS[self.color]); }
                ui.unclip();
                let line = 1.5 / scale.max(1.0);
                ui.round_line(r.inset(-line / 2.0), 1.0, line, WHITE.alpha(0.95));
            }
            None => ui.fill(whole, shade),
        }
        if self.typing && let Some((Mark::Text(at, s), _)) = self.marks.last() {
            let x = at.x + ui.measure(s, &TextStyle::new(24.0, 680)).x + 2.0;
            let ms = std::time::SystemTime::UNIX_EPOCH.elapsed().unwrap_or_default().as_millis() % 1060;
            if ms < 530 { ui.round(rect(x, at.y + 3.0, 2.0, 28.0), 1.0, COLORS[self.color]); }
            cx.redraw_in((530 - ms % 530) as u64);
        }
        if let Some(r) = self.chosen {
            if self.tool.is_none() && self.grab.is_none() {
                for (x, y) in [(r.x, r.y), (r.cx(), r.y), (r.right(), r.y), (r.x, r.cy()), (r.right(), r.cy()), (r.x, r.bottom()), (r.cx(), r.bottom()), (r.right(), r.bottom())] { ui.circle(vec2(x, y), 5.0, BLACK.alpha(0.35)); ui.circle(vec2(x, y), 4.0, WHITE); }
            }
            let size = format!("{} × {}", (r.w * scale).round(), (r.h * scale).round());
            let label = rect(r.x, if r.y > 36.0 { r.y - 32.0 } else { r.y + 8.0 }, ui.measure(&size, &TextStyle::new(12.5, 620)).x + 22.0, 24.0);
            ui.round(label, 12.0, rgb(0x1C1C20).alpha(0.9));
            ui.text(&size, label, &TextStyle::new(12.5, 620).color(WHITE).center().tabular());
            if self.grab.is_none() || self.grab == Some(Grab::Draw) { if t.what == For::Picture { self.tools(ui, cx, r, room); } }
        }
        if (self.chosen.is_none() || matches!(self.grab, Some(Grab::New | Grab::Size(..)))) && ui.inside() {
            let words = match self.chosen { Some(r) => format!("{} × {}", (r.w * scale).round(), (r.h * scale).round()), None => format!("{}, {}", (mouse.x * scale) as i32, (mouse.y * scale) as i32) };
            Self::loupe(ui, &t, mouse, scale, room, &words);
        }
        if self.chosen.is_none() {
            self.hint(ui, cx, room, if t.what == For::Text { tr("Metni olan yeri seç · Esc vazgeçer", "Choose where the text is · Esc cancels") } else { tr("Sürükle: alan · Tıkla: pencere · Enter: bütün ekran · Esc: vazgeç", "Drag: area · Click: window · Enter: whole screen · Esc: cancel") });
        }
        Some(whole)
    }
}

impl Shot {
    fn hint(&self, ui: &mut Ui, cx: &Cx, room: Room, text: &str) {
        let st = TextStyle::new(13.5, 560).color(WHITE).center();
        let w = ui.measure(text, &st).x + 40.0;
        let r = rect((room.w - w) / 2.0, 46.0, w, 38.0);
        // Out of the pointer's way.
        let away = ui.spring(id("shot hint"), r.inset(-40.0).contains(ui.mouse()) as u8 as f32, Feel::SMOOTH).clamp(0.0, 1.0);
        ui.save();
        ui.fade(room.open * (1.0 - away));
        let mut g = tile_glass(ui, cx, r, 19.0);
        g.tint = rgb(0x17171B).alpha(0.72);
        ui.glass(&g);
        ui.text(text, r, &st);
        ui.restore();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_is_hidden() {
        let mut px = Pixels::new(200, 100);
        for y in 0..100 { for x in 0..200 { px.set(x, y, if (x / 3) % 2 == 0 { [0, 0, 0, 255] } else { [255, 255, 255, 255] }); } }
        let r = rect(10.0, 10.0, 120.0, 40.0);
        let cells = squares(&px, r, 1.0);
        let covered: f32 = cells.iter().map(|c| c.0.w * c.0.h).sum();
        assert!((covered - r.w * r.h).abs() < 1.0 && cells.len() < 40);
    }

    /// What Windows' reader makes of our own letters. Needs a language it can read.
    #[test]
    #[ignore]
    fn reads_what_is_written() {
        let gpu = zei_gfx::Gpu::new(false).unwrap();
        let mut s = Surface::offscreen(&gpu, 640, 120).unwrap();
        s.frame(1.0, None, (0.0, 0.0), |p| {
            p.fill(rect(0.0, 0.0, 640.0, 120.0), rgb(0x202028));
            p.text("Toplantı salı günü 14:30", rect(20.0, 10.0, 600.0, 40.0), &TextStyle::new(17.0, 500));
            p.text("ZeiLand 1.1.0 – 250 TL", rect(20.0, 60.0, 600.0, 40.0), &TextStyle::new(17.0, 500));
        }).unwrap();
        let (tell, told) = std::sync::mpsc::channel();
        zei_content::read_text(s.pixels().unwrap(), move |t| tell.send(t).unwrap());
        let text = told.recv_timeout(std::time::Duration::from_secs(20)).unwrap().unwrap();
        println!("{text}");
        assert!(text.contains("14:30") && text.contains("ZeiLand") && text.contains("250"));
    }

    #[test]
    fn edges() {
        let r = rect(100.0, 100.0, 200.0, 100.0);
        assert_eq!((Shot::edge(r, vec2(101.0, 150.0)), Shot::edge(r, vec2(300.0, 200.0)), Shot::edge(r, vec2(200.0, 150.0)), Shot::edge(r, vec2(50.0, 100.0))), (Some((-1, 0)), Some((1, 1)), None, None));
    }
}
