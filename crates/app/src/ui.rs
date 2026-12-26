//! A small immediate interface: a view draws itself from its state on every frame and asks, as it goes, whether the
//! pointer is on this or that. What has to live between frames (springs, what is pressed) is kept here by id.
use std::{collections::HashMap, hash::{DefaultHasher, Hash, Hasher}, ops::{Deref, DerefMut}};

use zei_core::{motion::{Feel, Spring}, *};
use zei_gfx::Painter;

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
}

impl UiState {
    fn find(&self, p: Vec2) -> Option<Id> { self.hits.iter().rev().find(|h| h.1.contains(p)).map(|h| h.0) }

    /// Takes in what the pointer did. True if a frame should be drawn for it.
    pub fn pointer(&mut self, e: Pointer) -> bool {
        match e {
            Pointer::Move(p) => {
                self.mouse = p;
                self.inside = true;
                if self.held.is_some() && !self.dragging && (p - self.down_at).length() > 5.0 { self.dragging = true; }
                self.hot = self.find(p);
                true
            }
            Pointer::Leave => { self.inside = false; self.hot = None; true }
            Pointer::Cancel => { let held = self.held.is_some(); self.cancel(); held }
            Pointer::Down(b, p) => {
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
                    if self.dragging { self.dropped = Some(h); } else if self.hot == Some(h) { self.clicks.push((h, b)); }
                }
                self.dragging = false;
                true
            }
            Pointer::Wheel(p, d) => { self.mouse = p; self.hot = self.find(p); self.wheel += d; true }
        }
    }
    pub fn is_held(&self) -> bool { self.held.is_some() }
    /// Forgets a press (the thing under it went away).
    pub fn cancel(&mut self) { self.held = None; self.dragging = false; }
    /// Everything rests where it is headed; for windows that are shown anew.
    pub fn reset_motion(&mut self) { self.springs.clear(); }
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
}

impl<'b> Deref for Ui<'_, 'b> { type Target = Painter<'b>; fn deref(&self) -> &Painter<'b> { self.p } }
impl DerefMut for Ui<'_, '_> { fn deref_mut(&mut self) -> &mut Self::Target { self.p } }

impl<'a, 'b> Ui<'a, 'b> {
    pub fn new(p: &'a mut Painter<'b>, s: &'a mut UiState, dt: f32, dark: bool, still: bool) -> Ui<'a, 'b> {
        s.frame = s.frame.wrapping_add(1);
        Ui { p, s, dt, dark, moving: false, still, hits: vec![], clips: vec![] }
    }

    /// Hands the places back for the next pointer event. True if another frame is needed.
    pub fn finish(self) -> bool {
        let Ui { s, hits, moving, .. } = self;
        s.hits = hits;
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

    /// Main text, softer text, lines and quiet fills in this theme.
    pub fn ink(&self) -> Color { if self.dark { WHITE } else { rgb(0x101013) } }
    pub fn soft(&self) -> Color { if self.dark { WHITE.alpha(0.62) } else { rgb(0x101013).alpha(0.62) } }
    pub fn faint(&self) -> Color { if self.dark { WHITE.alpha(0.38) } else { rgb(0x101013).alpha(0.40) } }
    pub fn fill_soft(&self) -> Color { if self.dark { WHITE.alpha(0.11) } else { BLACK.alpha(0.07) } }
    pub fn line_soft(&self) -> Color { if self.dark { WHITE.alpha(0.13) } else { BLACK.alpha(0.10) } }

    pub fn mouse(&self) -> Vec2 { self.p.from_px(self.s.mouse) }
    /// Where the button went down last.
    pub fn pressed_at(&self) -> Vec2 { self.p.from_px(self.s.down_at) }
    pub fn inside(&self) -> bool { self.s.inside }
    pub fn wheel(&self) -> f32 { self.s.wheel }

    /// A place that answers the pointer. Later ones lie on top of earlier ones.
    pub fn touch(&mut self, id: Id, r: Rect) -> Touch {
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
        if held && self.s.dragging { t.drag = Some((self.s.mouse - self.s.down_at) * (1.0 / self.p.scale())); }
        t.dropped = self.s.dropped == Some(id);
        t
    }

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

    /// 0..1 for hover and press looks.
    pub fn glow_of(&mut self, id: Id, on: bool) -> f32 { self.spring(id ^ 0x5bd1e995, on as u8 as f32, Feel::QUICK) }
}
