// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
use std::ops::{Add, Mul, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec2 { pub x: f32, pub y: f32 }

pub const fn vec2(x: f32, y: f32) -> Vec2 { Vec2 { x, y } }

impl Vec2 {
    pub const ZERO: Vec2 = vec2(0.0, 0.0);
    pub fn length(self) -> f32 { self.x.hypot(self.y) }
}
impl Add for Vec2 { type Output = Vec2; fn add(self, o: Vec2) -> Vec2 { vec2(self.x + o.x, self.y + o.y) } }
impl Sub for Vec2 { type Output = Vec2; fn sub(self, o: Vec2) -> Vec2 { vec2(self.x - o.x, self.y - o.y) } }
impl Mul<f32> for Vec2 { type Output = Vec2; fn mul(self, k: f32) -> Vec2 { vec2(self.x * k, self.y * k) } }

/// A rectangle by its upper left corner and size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }

pub const fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect { Rect { x, y, w, h } }

impl Rect {
    pub const ZERO: Rect = rect(0.0, 0.0, 0.0, 0.0);
    pub fn centered(c: Vec2, w: f32, h: f32) -> Rect { rect(c.x - w / 2.0, c.y - h / 2.0, w, h) }
    pub fn right(&self) -> f32 { self.x + self.w }
    pub fn bottom(&self) -> f32 { self.y + self.h }
    pub fn cx(&self) -> f32 { self.x + self.w / 2.0 }
    pub fn cy(&self) -> f32 { self.y + self.h / 2.0 }
    pub fn center(&self) -> Vec2 { vec2(self.cx(), self.cy()) }
    pub fn contains(&self, p: Vec2) -> bool { p.x >= self.x && p.x < self.right() && p.y >= self.y && p.y < self.bottom() }
    pub fn is_empty(&self) -> bool { self.w <= 0.0 || self.h <= 0.0 }
    /// Smaller by `d` on every side (larger when negative).
    pub fn inset(&self, d: f32) -> Rect { rect(self.x + d, self.y + d, self.w - 2.0 * d, self.h - 2.0 * d) }
    pub fn inset_xy(&self, dx: f32, dy: f32) -> Rect { rect(self.x + dx, self.y + dy, self.w - 2.0 * dx, self.h - 2.0 * dy) }
    pub fn offset(&self, dx: f32, dy: f32) -> Rect { rect(self.x + dx, self.y + dy, self.w, self.h) }
    /// Scaled about its own centre.
    pub fn scaled(&self, k: f32) -> Rect { Rect::centered(self.center(), self.w * k, self.h * k) }
    pub fn times(&self, k: f32) -> Rect { rect(self.x * k, self.y * k, self.w * k, self.h * k) }
    pub fn union(&self, o: &Rect) -> Rect {
        if self.is_empty() { return *o; }
        if o.is_empty() { return *self; }
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        rect(x, y, self.right().max(o.right()) - x, self.bottom().max(o.bottom()) - y)
    }
    pub fn intersect(&self, o: &Rect) -> Rect {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        rect(x, y, (self.right().min(o.right()) - x).max(0.0), (self.bottom().min(o.bottom()) - y).max(0.0))
    }
    pub fn intersects(&self, o: &Rect) -> bool { !self.intersect(o).is_empty() }
    pub fn lerp(&self, o: &Rect, t: f32) -> Rect {
        rect(lerp(self.x, o.x, t), lerp(self.y, o.y, t), lerp(self.w, o.w, t), lerp(self.h, o.h, t))
    }
    /// Takes a strip off one side and returns it; the rest stays.
    pub fn cut_left(&mut self, w: f32) -> Rect { let r = rect(self.x, self.y, w, self.h); self.x += w; self.w -= w; r }
    pub fn cut_right(&mut self, w: f32) -> Rect { self.w -= w; rect(self.right(), self.y, w, self.h) }
    pub fn cut_top(&mut self, h: f32) -> Rect { let r = rect(self.x, self.y, self.w, h); self.y += h; self.h -= h; r }
    pub fn cut_bottom(&mut self, h: f32) -> Rect { self.h -= h; rect(self.x, self.bottom(), self.w, h) }
}

/// Between two ends that may have changed places; then the lower one counts. (`clamp` would end the program.)
pub fn within(v: f32, low: f32, high: f32) -> f32 { v.min(high).max(low) }
pub fn lerp(a: f32, b: f32, t: f32) -> f32 { a + (b - a) * t }

/// Straight (not premultiplied) colour, 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color { pub r: f32, pub g: f32, pub b: f32, pub a: f32 }

pub const fn rgb(hex: u32) -> Color {
    Color { r: ((hex >> 16) & 255) as f32 / 255.0, g: ((hex >> 8) & 255) as f32 / 255.0, b: (hex & 255) as f32 / 255.0, a: 1.0 }
}
pub const WHITE: Color = rgb(0xFFFFFF);
pub const BLACK: Color = rgb(0x000000);
/// ZEIGARN's colours: cream for letters on dark, mist for the quiet ones, amber for the one thing that matters, night
/// and ink for the grounds.
pub const CREAM: Color = rgb(0xF5EBD2);
pub const MIST: Color = rgb(0xDCD0F5);
pub const AMBER: Color = rgb(0xF2A14A);
pub const VIOLET: Color = rgb(0x4B1E9B);
pub const NIGHT: Color = rgb(0x1B0B38);
pub const INK: Color = rgb(0x0C0624);
/// Between night and ink: what dark glass is tinted with.
pub const DUSK: Color = rgb(0x150A2C);
pub const CLEAR: Color = Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 };

impl Color {
    pub const fn alpha(self, a: f32) -> Color { Color { a, ..self } }
    pub fn fade(self, k: f32) -> Color { Color { a: self.a * k, ..self } }
    pub fn mix(self, o: Color, t: f32) -> Color {
        Color { r: lerp(self.r, o.r, t), g: lerp(self.g, o.g, t), b: lerp(self.b, o.b, t), a: lerp(self.a, o.a, t) }
    }
    pub fn luminance(self) -> f32 { self.r * 0.2126 + self.g * 0.7152 + self.b * 0.0722 }
    pub fn hsv(self) -> (f32, f32, f32) {
        let (max, min) = (self.r.max(self.g).max(self.b), self.r.min(self.g).min(self.b));
        let d = max - min;
        let h = if d < 1e-5 { 0.0 } else if max == self.r { ((self.g - self.b) / d).rem_euclid(6.0) }
            else if max == self.g { (self.b - self.r) / d + 2.0 } else { (self.r - self.g) / d + 4.0 };
        (h / 6.0, if max > 0.0 { d / max } else { 0.0 }, max)
    }
    pub fn from_hsv(h: f32, s: f32, v: f32) -> Color {
        let f = |n: f32| { let k = (n + h * 6.0).rem_euclid(6.0); v - v * s * k.min(4.0 - k).clamp(0.0, 1.0) };
        Color { r: f(5.0), g: f(3.0), b: f(1.0), a: 1.0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_goes_round() {
        for c in [rgb(0x3366CC), rgb(0xFF0000), rgb(0x10E0A0), rgb(0x808080)] {
            let (h, s, v) = c.hsv();
            let d = Color::from_hsv(h, s, v);
            assert!((c.r - d.r).abs() + (c.g - d.g).abs() + (c.b - d.b).abs() < 1e-3, "{c:?} {d:?}");
        }
    }

    #[test]
    fn cutting() {
        let mut r = rect(0.0, 0.0, 100.0, 50.0);
        assert_eq!(r.cut_left(20.0), rect(0.0, 0.0, 20.0, 50.0));
        assert_eq!(r.cut_right(10.0), rect(90.0, 0.0, 10.0, 50.0));
        assert_eq!(r.cut_bottom(5.0), rect(20.0, 45.0, 70.0, 5.0));
        assert_eq!(r, rect(20.0, 0.0, 70.0, 45.0));
    }
}
