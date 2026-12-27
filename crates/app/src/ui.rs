// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! A small immediate interface: a view draws itself from its state on every frame and asks, as it goes, whether the
//! pointer is on this or that. What has to live between frames (springs, what is pressed) is kept here by id.
use std::{collections::HashMap, hash::{DefaultHasher, Hash, Hasher}, ops::{Deref, DerefMut}};

use zei_core::{motion::{Feel, Spring}, *};
use zei_gfx::Painter;

use crate::host::KeyPress;

pub type Id = u64;
pub fn id(of: impl Hash) -> Id { let mut h = DefaultHasher::new(); of.hash(&mut h); h.finish() }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Button { Left, Right, Middle }

#[derive(Clone, Copy, Debug)]
pub enum Pointer { Move(Vec2), Leave, /** Taken away while a button was held. */ Cancel, Down(Button, Vec2), Up(Button, Vec2), Wheel(Vec2, f32) }

/// What the pointer does to one place this frame.
#[derive(Clone, Copy, Default, Debug)]
pub struct Touch {
    pub hot: bool,
    pub held: bool,
    pub click: bool,
    pub right: bool,
    pub middle: bool,
    pub wheel: f32,
    /// How far it was dragged since the press, in design units, once it really moved.
    pub drag: Option<Vec2>,
    pub dropped: bool,
}

#[derive(Default)]
pub struct UiState {
    /// Pixels in the window.
    pub mouse: Vec2,
    pub inside: bool,
    hits: Vec<(Id, Rect)>,
    pub hot: Option<Id>,
    held: Option<(Id, Button)>,
    down_at: Vec2,
    dragging: bool,
    dropped: Option<Id>,
    clicks: Vec<(Id, Button)>,
    wheel: f32,
    springs: HashMap<Id, (Spring, u32)>,
    frame: u32,
    pub scrolls: HashMap<Id, f32>,
    taken: HashMap<Id, i32>,
    /// Where the keyboard can go, in the order drawn, each with the scrolled list it lies in (0: none).
    stops: Vec<(Id, Rect, Id)>,
    /// The scrolled lists: how far each goes, and how much of it is seen.
    lists: Vec<(Id, f32, f32)>,
    /// Those of the stops that arrow keys move.
    slides: Vec<Id>,
    /// Where the keyboard is, and whether it was the last to say something.
    focus: Option<Id>, keys: bool,
    nudge: f32,
    /// A value a screen reader wants.
    want: Option<(Id, f32)>,
    /// A screen reader listens: what is drawn is kept in words, and handed over in `spoken`.
    pub listen: bool, pub spoken: Vec<crate::speak::Place>,
    /// A list is on its way so that the stop after (1) or before (-1) this one comes into view; for so many frames yet.
    seek: Option<(i32, u32)>,
}

impl UiState {
    fn find(&self, p: Vec2) -> Option<Id> { self.hits.iter().rev().find(|h| h.1.contains(p)).map(|h| h.0) }

    /// Takes in what the pointer did. True if a frame should be drawn for it.
    pub fn pointer(&mut self, e: Pointer) -> bool {
        match e {
            Pointer::Move(p) => {
                if (p - self.mouse).length() > 3.0 { self.keys = false; }
                self.mouse = p;
                self.inside = true;
                if self.held.is_some() && !self.dragging && (p - self.down_at).length() > 5.0 { self.dragging = true; }
                self.hot = self.find(p);
                true
            }
            Pointer::Leave => { self.inside = false; self.hot = None; true }
            Pointer::Cancel => { let held = self.held.is_some(); self.cancel(); held }
            Pointer::Down(b, p) => {
                self.keys = false;
                self.mouse = p;
                self.inside = true;
                self.hot = self.find(p);
                self.down_at = p;
                self.dragging = false;
                self.held = self.hot.map(|h| (h, b));
                true
            }
            Pointer::Up(b, p) => {
                self.mouse = p;
                self.hot = self.find(p);
                if let Some((h, held)) = self.held.take() && held == b {
                    // Not moved: it is meant, even if the place itself has grown or slid away under the pointer since.
                    if self.dragging { self.dropped = Some(h); } else { self.clicks.push((h, b)); }
                }
                self.dragging = false;
                true
            }
            Pointer::Wheel(p, d) => { self.mouse = p; self.hot = self.find(p); self.wheel += d; true }
        }
    }
    // ---- The keyboard goes from place to place ----

    /// The keyboard is on one of the places.
    pub fn walks(&self) -> bool { self.keys && self.here().is_some() }
    fn here(&self) -> Option<usize> { let f = self.focus?; self.stops.iter().position(|s| s.0 == f) }

    /// Tab goes on, arrows go to the next one that way, Enter and space press. True if the key meant that.
    pub fn walk(&mut self, k: KeyPress) -> bool {
        let on = self.walks();
        match (k.code, self.focus) {
            (0x09, _) if !k.ctrl && !k.alt && !self.stops.is_empty() => self.step(if k.shift { -1 } else { 1 }),
            (0x0D | 0x20, Some(f)) if on && !k.ctrl => self.clicks.push((f, Button::Left)),
            (0x5D, Some(f)) if on => self.clicks.push((f, Button::Right)),
            (0x79, Some(f)) if on && k.shift => self.clicks.push((f, Button::Right)),
            (0x25 | 0x27, Some(f)) if on && self.slides.contains(&f) => self.nudge = if k.code == 0x27 { 1.0 } else { -1.0 },
            (0x25..=0x28, Some(_)) if on && !k.ctrl => self.towards([vec2(-1.0, 0.0), vec2(0.0, -1.0), vec2(1.0, 0.0), vec2(0.0, 1.0)][k.code as usize - 0x25]),
            _ => { if on { self.keys = false; } return false; }
        }
        true
    }

    fn step(&mut self, by: i32) {
        let n = self.stops.len() as i32;
        let Some(i) = self.here().filter(|_| self.keys || self.focus.is_some()).map(|i| i as i32) else { (self.focus, self.keys) = (Some(self.stops[if by > 0 { 0 } else { n as usize - 1 }].0), true); return };
        self.keys = true;
        let list = self.stops[i as usize].2;
        let next = i + by;
        if (next < 0 || next >= n || self.stops[next as usize].2 != list) && self.roll(list, by as f32) { self.seek = Some((by, 40)); return; }
        self.focus = Some(self.stops[next.rem_euclid(n) as usize].0);
    }
    /// Moves a list on by a part of what is seen of it. False at its end.
    fn roll(&mut self, list: Id, by: f32) -> bool {
        let Some((_, most, seen)) = self.lists.iter().find(|l| l.0 == list).copied() else { return false };
        let at = self.scrolls.entry(list).or_default();
        let to = (*at + by * seen * 0.6).clamp(0.0, most);
        let moved = (to - *at).abs() > 1.0;
        *at = to;
        moved
    }
    /// The nearest place in that direction; what lies straight ahead counts more than what lies aside.
    fn towards(&mut self, d: Vec2) {
        let Some(i) = self.here() else { return };
        let (from, list) = (self.stops[i].1, self.stops[i].2);
        let next = self.stops.iter().enumerate().filter(|(j, _)| *j != i).filter_map(|(_, s)| {
            let v = s.1.center() - from.center();
            let ahead = v.x * d.x + v.y * d.y;
            // Not what overlaps with it in this direction.
            let apart = if d.x != 0.0 { if d.x > 0.0 { s.1.x - from.right() } else { from.x - s.1.right() } } else if d.y > 0.0 { s.1.y - from.bottom() } else { from.y - s.1.bottom() };
            // How far one would have to go aside; nothing if they share a line.
            let aside = if d.x != 0.0 { (s.1.y - from.bottom()).max(from.y - s.1.bottom()) } else { (s.1.x - from.right()).max(from.x - s.1.right()) }.max(0.0);
            (ahead > 1.0 && apart > -6.0).then_some((ahead + aside * 4.0, s))
        }).min_by(|a, b| a.0.total_cmp(&b.0)).map(|s| (s.1.0, s.1.2));
        // A list goes on before the keyboard leaves it.
        if d.y != 0.0 && next.is_none_or(|n| n.1 != list) && self.roll(list, d.y) { self.seek = Some((d.y as i32, 40)); return; }
        if let Some(n) = next { self.focus = Some(n.0); }
    }
    /// The list moved: takes the next stop as soon as there is one. True while it is waited for.
    fn sought(&mut self) -> bool {
        let Some((by, left)) = self.seek else { return false };
        let next = self.here().and_then(|i| { let list = self.stops[i].2; self.stops.get((i as i32 + by) as usize).filter(|s| s.2 == list) }).map(|s| s.0);
        if left < 38 && let Some(n) = next { (self.focus, self.seek) = (Some(n), None); return true; }
        self.seek = (left > 0).then(|| (by, left - 1));
        true
    }

    pub fn press(&mut self, id: Id, value: Option<f32>) { match value { Some(v) => self.want = Some((id, v)), None => self.clicks.push((id, Button::Left)) } }
    pub fn focused(&self) -> Option<Id> { self.focus.filter(|_| self.keys) }

    pub fn is_held(&self) -> bool { self.held.is_some() }
    /// Forgets a press (the thing under it went away).
    pub fn cancel(&mut self) { self.held = None; self.dragging = false; }
    /// Everything rests where it is headed; for windows that are shown anew.
    pub fn reset_motion(&mut self) { self.springs.clear(); (self.focus, self.keys, self.seek) = (None, false, None); }
}

pub struct Ui<'a, 'b> {
    pub p: &'a mut Painter<'b>,
    pub s: &'a mut UiState,
    pub dt: f32,
    pub dark: bool,
    /// Something is still moving: another frame is needed.
    pub moving: bool,
    /// The user wants no animations.
    pub still: bool,
    hits: Vec<(Id, Rect)>,
    clips: Vec<Rect>,
    stops: Vec<(Id, Rect, Id)>, lists: Vec<(Id, f32, f32)>, slides: Vec<Id>,
    /// The scrolled list being drawn.
    list: Id,
    words: Vec<(Vec2, String)>, signs: Vec<(Vec2, char)>, names: Vec<(Id, String)>, values: Vec<(Id, f32)>, states: Vec<(Id, bool)>,
}

impl<'b> Deref for Ui<'_, 'b> { type Target = Painter<'b>; fn deref(&self) -> &Painter<'b> { self.p } }
impl DerefMut for Ui<'_, '_> { fn deref_mut(&mut self) -> &mut Self::Target { self.p } }

impl<'a, 'b> Ui<'a, 'b> {
    pub fn new(p: &'a mut Painter<'b>, s: &'a mut UiState, dt: f32, dark: bool, still: bool) -> Ui<'a, 'b> {
        s.frame = s.frame.wrapping_add(1);
        Ui { p, s, dt, dark, moving: false, still, hits: vec![], clips: vec![], stops: vec![], lists: vec![], slides: vec![], list: 0, words: vec![], signs: vec![], names: vec![], values: vec![], states: vec![] }
    }

    /// Hands the places back for the next pointer event. True if another frame is needed.
    pub fn finish(mut self) -> bool {
        self.show_focus();
        if self.s.listen { self.s.spoken = self.told(); }
        let Ui { s, hits, mut moving, stops, lists, slides, .. } = self;
        s.hits = hits;
        (s.stops, s.lists, s.slides, s.nudge, s.want) = (stops, lists, slides, 0.0, None);
        // What a press has changed is seen in the next frame.
        moving |= s.sought() | !s.clicks.is_empty();
        s.clicks.clear();
        s.wheel = 0.0;
        s.dropped = None;
        // Springs of things no longer drawn would start from old places when they come back.
        let frame = s.frame;
        s.springs.retain(|_, v| frame.wrapping_sub(v.1) < 2);
        if s.inside {
            // What is under the pointer may have moved away from it, or something new come.
            let hot = s.hits.iter().rev().find(|h| h.1.contains(s.mouse)).map(|h| h.0);
            if hot != s.hot { s.hot = hot; return true; }
        }
        moving
    }

    fn told(&self) -> Vec<crate::speak::Place> {
        let all = self.stops.iter().map(|(id, r, _)| crate::speak::Place { id: *id, r: *r, name: self.names.iter().find(|n| n.0 == *id).map_or_else(|| crate::speak::name(*r, &self.words, &self.signs), |n| n.1.clone()), value: self.values.iter().find(|v| v.0 == *id).map(|v| v.1), on: self.states.iter().find(|v| v.0 == *id).map(|v| v.1) });
        // A ground without a word on it says nothing to anybody.
        all.filter(|p| !p.name.is_empty()).collect()
    }
    /// The painter's own, with an ear for whoever cannot see it.
    pub fn text(&mut self, text: &str, r: Rect, style: &zei_gfx::TextStyle) {
        if self.s.listen && !text.trim().is_empty() { let at = self.p.to_px(r).center(); self.words.push((at, text.to_owned())); }
        self.p.text(text, r, style);
    }
    pub fn icon(&mut self, icon: char, at: Vec2, size: f32, c: Color, face: zei_gfx::Face) {
        if self.s.listen { let px = self.p.to_px(rect(at.x, at.y, 0.0, 0.0)); self.signs.push((vec2(px.x, px.y), icon)); }
        self.p.icon(icon, at, size, c, face);
    }
    pub fn is_heard(&self) -> bool { self.s.listen }
    /// What to call a place that has no words of its own.
    pub fn call(&mut self, id: Id, name: impl Into<String>) { if self.s.listen { self.names.push((id, name.into())); } }
    /// Whether this one is on, for the same.
    pub fn is_on(&mut self, id: Id, on: bool) { if self.s.listen { self.states.push((id, on)); } }

    /// A ring around the place the keyboard is on. It glides from one to the next.
    fn show_focus(&mut self) {
        if !self.s.keys { return; }
        let Some(r) = self.s.focus.and_then(|f| self.stops.iter().find(|s| s.0 == f)).map(|s| s.1) else { return };
        let (a, z) = (self.p.from_px(vec2(r.x, r.y)), self.p.from_px(vec2(r.right(), r.bottom())));
        let to = [a.x - 2.0, a.y - 2.0, z.x + 2.0, z.y + 2.0];
        let [x, y, right, bottom] = std::array::from_fn(|i| self.spring(id(("focus", i)), to[i], Feel::new(0.2, 0.9)));
        let r = rect(x, y, (right - x).max(4.0), (bottom - y).max(4.0));
        let radius = if r.h <= 60.0 { r.h.min(r.w) / 2.0 } else { 24.0f32.min(r.w / 2.0) };
        self.p.round_line(r, radius, 2.5, crate::widgets::accent().mix(CREAM, 0.25));
    }

    /// Main text, softer text, lines and quiet fills in this theme.
    pub fn ink(&self) -> Color { if self.dark { CREAM } else { INK } }
    /// The accent colour for letters and signs that stand on the ground itself. On cream amber cannot be read: there it is
    /// ZEIGARN's violet.
    pub fn mark(&self) -> Color { let c = crate::widgets::accent(); if !self.dark && c.luminance() > 0.45 { VIOLET } else { c } }
    pub fn soft(&self) -> Color { if self.dark { MIST.alpha(0.72) } else { INK.alpha(0.64) } }
    pub fn faint(&self) -> Color { if self.dark { MIST.alpha(0.44) } else { INK.alpha(0.42) } }
    pub fn fill_soft(&self) -> Color { if self.dark { MIST.alpha(0.105) } else { INK.alpha(0.07) } }
    pub fn line_soft(&self) -> Color { if self.dark { MIST.alpha(0.12) } else { INK.alpha(0.10) } }

    pub fn mouse(&self) -> Vec2 { self.p.from_px(self.s.mouse) }
    /// Where the button went down last.
    pub fn pressed_at(&self) -> Vec2 { self.p.from_px(self.s.down_at) }
    pub fn inside(&self) -> bool { self.s.inside }
    pub fn wheel(&self) -> f32 { self.s.wheel }

    /// A place that answers the pointer. Later ones lie on top of earlier ones.
    pub fn touch(&mut self, id: Id, r: Rect) -> Touch {
        let whole = self.p.to_px(r);
        let px = self.clips.last().map_or(whole, |c| whole.intersect(c));
        // Of what is cut off the keyboard goes only where most can be seen.
        if !px.is_empty() && px.w * px.h > whole.w * whole.h * 0.45 { self.stops.push((id, px, self.list)); }
        self.back(id, r)
    }
    /// The same for a ground that others lie on: the keyboard passes it by.
    pub fn back(&mut self, id: Id, r: Rect) -> Touch {
        let mut px = self.p.to_px(r);
        if let Some(c) = self.clips.last() { px = px.intersect(c); }
        if !px.is_empty() { self.hits.push((id, px)); }
        let hot = self.s.inside && self.s.hot == Some(id);
        let held = self.s.held.is_some_and(|h| h == (id, Button::Left));
        let mut t = Touch { hot: hot && self.s.held.is_none_or(|h| h.0 == id), held, ..Default::default() };
        for (c, b) in &self.s.clicks {
            if *c == id { match b { Button::Left => t.click = true, Button::Right => t.right = true, Button::Middle => t.middle = true } }
        }
        if hot { t.wheel = self.s.wheel; }
        t.hot |= self.s.keys && self.s.focus == Some(id);
        if held && self.s.dragging { t.drag = Some((self.s.mouse - self.s.down_at) * (1.0 / self.p.scale())); }
        t.dropped = self.s.dropped == Some(id);
        t
    }

    /// The arrow keys move this one: where to, if they do now.
    pub fn slides(&mut self, id: Id, value: f32) -> Option<f32> {
        self.slides.push(id);
        if self.s.listen { self.values.push((id, value)); }
        if let Some(w) = self.s.want.filter(|w| w.0 == id) { return Some(w.1); }
        (self.s.nudge != 0.0 && self.s.keys && self.s.focus == Some(id)).then(|| (value + self.s.nudge * 0.05).clamp(0.0, 1.0))
    }
    /// Between these two everything lies in a list that goes on by `most` where `seen` of it is seen.
    pub fn list_begin(&mut self, id: Id, most: f32, seen: f32) { self.list = id; self.lists.push((id, most, seen)); }
    pub fn list_end(&mut self) { self.list = 0; }

    pub fn clip_hits(&mut self, r: Rect) {
        let px = self.p.to_px(r);
        let px = self.clips.last().map_or(px, |c| px.intersect(c));
        self.clips.push(px);
    }
    pub fn unclip_hits(&mut self) { self.clips.pop(); }

    /// A value that follows `target` with a spring; starts on it the first time.
    pub fn spring(&mut self, id: Id, target: f32, feel: Feel) -> f32 { self.spring_from(id, target, target, feel) }

    /// The same, starting from `from` the first time (for things that appear).
    /// A value changed by dragging over it: how many steps of `unit` it moved to the right or up since the last frame.
    pub fn steps(&mut self, id: Id, drag: Option<Vec2>, unit: f32) -> i32 {
        let Some(d) = drag else { self.s.taken.remove(&id); return 0 };
        let n = ((d.x - d.y) / unit) as i32;
        n - self.s.taken.insert(id, n).unwrap_or(0)
    }

    pub fn spring_from(&mut self, id: Id, from: f32, target: f32, feel: Feel) -> f32 {
        let frame = self.s.frame;
        let e = self.s.springs.entry(id).or_insert_with(|| (Spring::at(from), frame));
        e.1 = frame;
        e.0.target = target;
        e.0.feel = feel;
        if self.still { e.0.snap(); }
        if e.0.step(self.dt) { self.moving = true; }
        e.0.value
    }
    /// Puts such a value where it is told, without a way there.
    pub fn place(&mut self, id: Id, at: f32) { let frame = self.s.frame; self.s.springs.insert(id, (Spring::at(at), frame)); }
    pub fn value(&self, id: Id) -> f32 { self.s.springs.get(&id).map_or(0.0, |e| e.0.value) }
    pub fn kick(&mut self, id: Id, velocity: f32) { if let Some(e) = self.s.springs.get_mut(&id) { e.0.velocity += velocity; self.moving = true; } }

    /// As a panel opens its parts come one after the other: the `n`th a little later, from below and a little smaller. As
    /// it closes they go in the other order. Ends with `restore`.
    pub fn arrive(&mut self, n: usize, r: Rect, open: f32) {
        self.p.save();
        if self.still || open >= 0.998 { return; }
        let late = 0.07 * n.min(8) as f32;
        let k = ((open - late) / (1.0 - late)).clamp(0.0, 1.0);
        self.p.fade(k);
        self.p.translate(0.0, (1.0 - k) * 16.0);
        self.p.zoom(r.center(), 0.93 + 0.07 * k);
    }

    /// A time or a count whose figures roll on to the next one, each in its own place counted from the end.
    pub fn rolling(&mut self, key: Id, text: &str, r: Rect, style: &zei_gfx::TextStyle) {
        let n = text.chars().count();
        let mut rolls = false;
        let at: Vec<Option<f32>> = text.chars().enumerate().map(|(i, c)| {
            let d = c.to_digit(10)? as f32;
            let k = id((key, n - i));
            // The short way round: from nine to nought it is one step.
            let to = self.s.springs.get(&k).map_or(d, |s| { let now = s.0.value; now + (d - now + 5.0).rem_euclid(10.0) - 5.0 });
            let v = self.spring_from(k, d, to, Feel::new(0.42, 1.0));
            rolls |= (v - v.round()).abs() > 0.01;
            Some(v)
        }).collect();
        if !rolls { return self.text(text, r, style); }
        if self.s.listen { let at = self.p.to_px(r).center(); self.words.push((at, text.to_owned())); }
        let gpu = self.p.gpu().clone();
        let wide = gpu.caret(text, style, 4000.0, n as u32).0.x;
        let left = match style.align { zei_gfx::Align::Left => r.x, zei_gfx::Align::Center => r.cx() - wide / 2.0, zei_gfx::Align::Right => r.right() - wide };
        let one = zei_gfx::TextStyle { align: zei_gfx::Align::Left, ..*style };
        let step = style.size * 0.86;
        for (i, (c, v)) in text.chars().zip(at).enumerate() {
            let cell = rect(left + gpu.caret(text, style, 4000.0, i as u32).0.x, r.y, style.size * 2.0, r.h);
            let mut b = [0; 4];
            let Some(v) = v else { self.p.text(c.encode_utf8(&mut b), cell, &one); continue };
            let (low, part) = (v.floor(), v - v.floor());
            for (d, up, seen) in [(low, -part, 1.0 - part), (low + 1.0, 1.0 - part, part)] {
                let c = char::from(b'0' + d.rem_euclid(10.0) as u8 % 10);
                self.p.text(c.encode_utf8(&mut b), cell.offset(0.0, up * step), &zei_gfx::TextStyle { color: style.color.fade(seen * seen * (3.0 - 2.0 * seen)), ..one });
            }
        }
    }

    /// 0..1 for hover and press looks.
    pub fn glow_of(&mut self, id: Id, on: bool) -> f32 { self.spring(id ^ 0x5bd1e995, on as u8 as f32, Feel::QUICK) }
}
