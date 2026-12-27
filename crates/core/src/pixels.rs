// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
use crate::{Color, rgb};

/// A picture in memory: premultiplied BGRA, rows top to bottom. Made on any thread and handed over.
#[derive(Clone, Default, PartialEq)]
pub struct Pixels { pub w: u32, pub h: u32, pub data: Vec<u8> }

impl Pixels {
    pub fn new(w: u32, h: u32) -> Pixels { Pixels { w, h, data: vec![0; (w * h * 4) as usize] } }
    pub fn at(&self, x: u32, y: u32) -> [u8; 4] { let i = ((y * self.w + x) * 4) as usize; self.data[i..i + 4].try_into().unwrap() }
    pub fn set(&mut self, x: u32, y: u32, p: [u8; 4]) { let i = ((y * self.w + x) * 4) as usize; self.data[i..i + 4].copy_from_slice(&p); }

    /// The average of the coloured parts, for tints taken from a cover or an icon.
    pub fn accent(&self) -> Color {
        let (mut sum, mut weight) = ([0f32; 3], 0f32);
        let step = (self.w * self.h / 4096).max(1) as usize;
        for p in self.data.as_chunks::<4>().0.iter().step_by(step) {
            let a = p[3] as f32 / 255.0;
            if a < 0.5 { continue; }
            let c = [p[2] as f32 / 255.0, p[1] as f32 / 255.0, p[0] as f32 / 255.0];
            let (max, min) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
            let w = (max - min) * (max - min) * 4.0 + 0.002;
            for i in 0..3 { sum[i] += c[i] * w; }
            weight += w;
        }
        if weight <= 0.0 { return rgb(0x8E8E93); }
        Color { r: sum[0] / weight, g: sum[1] / weight, b: sum[2] / weight, a: 1.0 }
    }

    /// The colour the picture lives on, bright enough to stand out and dark enough for white letters. None in a
    /// picture without colours.
    pub fn lead(&self) -> Option<Color> {
        const N: usize = 36;
        let mut bins = [(0f32, 0f32, 0f32); N];
        let step = (self.w * self.h / 16384).max(1) as usize;
        let (mut all, mut n) = (0f32, 0f32);
        for p in self.data.as_chunks::<4>().0.iter().step_by(step) {
            let (h, s, v) = Color { r: p[2] as f32 / 255.0, g: p[1] as f32 / 255.0, b: p[0] as f32 / 255.0, a: 1.0 }.hsv();
            // Dark and pale points say little about it.
            let w = (s * v).powi(2);
            let b = &mut bins[((h * N as f32) as usize).min(N - 1)];
            *b = (b.0 + w, b.1 + w * s, b.2 + w * ((h * N as f32).fract() - 0.5));
            (all, n) = (all + w, n + 1.0);
        }
        if n == 0.0 || all / n < 0.004 { return None; }
        let near = |i: usize| bins[(i + N - 1) % N].0 * 0.6 + bins[i].0 + bins[(i + 1) % N].0 * 0.6;
        let best = (0..N).max_by(|a, b| near(*a).total_cmp(&near(*b)))?;
        let (w, s, off) = bins[best];
        if w <= 0.0 { return None; }
        let h = ((best as f32 + 0.5 + off / w) / N as f32).rem_euclid(1.0);
        let s = (s / w).clamp(0.55, 0.86);
        let mut v = 0.95;
        while v > 0.5 && Color::from_hsv(h, s, v).luminance() > 0.5 { v -= 0.02; }
        Some(Color::from_hsv(h, s, v))
    }

    /// Average with soft edges: a box filter when it gets smaller, bilinear when larger. `src` in source pixels.
    fn sample(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> [f32; 4] {
        let (w, h) = (self.w as f32, self.h as f32);
        let mut out = [0f32; 4];
        if x1 <= 0.0 || y1 <= 0.0 || x0 >= w || y0 >= h { return out; }
        if x1 - x0 < 1.0 || y1 - y0 < 1.0 {
            let (cx, cy) = ((x0 + x1) / 2.0 - 0.5, (y0 + y1) / 2.0 - 0.5);
            let (fx, fy) = (cx - cx.floor(), cy - cy.floor());
            for (dx, dy, k) in [(0, 0, (1.0 - fx) * (1.0 - fy)), (1, 0, fx * (1.0 - fy)), (0, 1, (1.0 - fx) * fy), (1, 1, fx * fy)] {
                let (x, y) = (cx.floor() as i64 + dx, cy.floor() as i64 + dy);
                if x < 0 || y < 0 || x >= self.w as i64 || y >= self.h as i64 { continue; }
                let p = self.at(x as u32, y as u32);
                for i in 0..4 { out[i] += p[i] as f32 * k; }
            }
            return out;
        }
        let area = (x1 - x0) * (y1 - y0);
        for y in y0.max(0.0) as u32..(y1.ceil() as u32).min(self.h) {
            let ky = (y1.min(y as f32 + 1.0) - y0.max(y as f32)).max(0.0);
            for x in x0.max(0.0) as u32..(x1.ceil() as u32).min(self.w) {
                let k = ky * (x1.min(x as f32 + 1.0) - x0.max(x as f32)).max(0.0) / area;
                let p = self.at(x, y);
                for i in 0..4 { out[i] += p[i] as f32 * k; }
            }
        }
        out
    }

    /// Where the picture actually is: icons are often a small drawing on a large empty canvas.
    fn content(&self) -> Option<(u32, u32, u32, u32)> {
        let (mut x0, mut y0, mut x1, mut y1) = (self.w, self.h, 0, 0);
        for y in 0..self.h { for x in 0..self.w {
            if self.at(x, y)[3] > 24 { x0 = x0.min(x); y0 = y0.min(y); x1 = x1.max(x + 1); y1 = y1.max(y + 1); }
        } }
        (x1 > x0 && y1 > y0).then_some((x0, y0, x1, y1))
    }
}

/// How much of a pixel lies in the continuous-corner square of side `n` (0..1), and how near its rim it is.
fn squircle(x: f32, y: f32, n: f32) -> (f32, f32) {
    let h = n / 2.0;
    let r = n * 0.290;
    let (qx, qy) = ((x - h).abs() - h + r, (y - h).abs() - h + r);
    let (mx, my) = (qx.max(0.0), qy.max(0.0));
    const E: f32 = 2.7;
    let d = qx.max(qy).min(0.0) + (mx.powf(E) + my.powf(E)).powf(1.0 / E) - r;
    ((0.5 - d).clamp(0.0, 1.0), -d)
}

/// How the icons of programs are dressed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dress {
    /// Each on a ground of its own colour, soft and dark: one family, whatever a program brought along.
    Own,
    /// On a white plate, or a dark one under a white drawing.
    Light,
    /// All in this one colour.
    One(Color),
}

/// What an icon is made of.
struct Kind {
    /// The square its drawing takes, in its own pixels.
    x: f32, y: f32, side: f32,
    /// A filled square, and the colour of its edge.
    full: Option<[f32; 3]>,
    light: f32,
}

fn study(icon: &Pixels) -> Option<Kind> {
    let (x0, y0, x1, y1) = icon.content()?;
    let (w, h) = ((x1 - x0) as f32, (y1 - y0) as f32);
    // How full the drawing's own square is, corners left out, and what its edges look like.
    let side = w.max(h);
    let (ox, oy) = (x0 as f32 - (side - w) / 2.0, y0 as f32 - (side - h) / 2.0);
    let (mut inside, mut solid, mut light, mut sum) = (0u32, 0u32, 0f32, 0f32);
    let mut border = ([0f32; 3], 0f32);
    const G: u32 = 48;
    for j in 0..G { for i in 0..G {
        let (u, v) = ((i as f32 + 0.5) / G as f32, (j as f32 + 0.5) / G as f32);
        let (cover, depth) = squircle(u * G as f32, v * G as f32, G as f32);
        if cover < 0.5 { continue; }
        inside += 1;
        let p = icon.sample(ox + u * side - 0.5, oy + v * side - 0.5, ox + u * side + 0.5, oy + v * side + 0.5);
        if p[3] > 200.0 { solid += 1; }
        if p[3] > 60.0 {
            let k = 255.0 / p[3];
            light += luma([p[0] * k, p[1] * k, p[2] * k]) / 255.0 * p[3];
            sum += p[3];
            if depth < 4.0 && p[3] > 200.0 { for c in 0..3 { border.0[c] += p[c] * k; } border.1 += 1.0; }
        }
    } }
    let full = solid as f32 / inside.max(1) as f32 > 0.93 && (w / h - 1.0).abs() < 0.08 && border.1 > 0.0;
    Some(Kind { x: ox, y: oy, side, full: full.then(|| border.0.map(|c| c / border.1)), light: if sum > 0.0 { light / sum } else { 0.0 } })
}

/// Of blue, green, red.
fn luma(c: [f32; 3]) -> f32 { c[2] * 0.2126 + c[1] * 0.7152 + c[0] * 0.0722 }
fn bgr(c: Color) -> [f32; 3] { [c.b * 255.0, c.g * 255.0, c.r * 255.0] }
fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] { std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t) }

/// Turns any program's icon into a tile of one shape. Nothing here knows a program by name: what is done follows from
/// the picture alone, so it comes out the same on every computer.
pub fn tile(icon: &Pixels, n: u32, dress: Dress) -> Pixels {
    let mut out = Pixels::new(n, n);
    let Some(kind) = study(icon) else { return out };
    let lead = icon.lead();
    // A square of white, grey or black is only a ground; the drawing on it can stand on ours. A coloured one is the
    // program's own face and stays.
    let plain = kind.full.filter(|c| { let (max, min) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2])); max - min < 26.0 && (min > 205.0 || max < 74.0) });
    let loose = kind.full.is_none();
    let base = bgr(NIGHT_TILE);
    // Dark yellow is olive and looks dirty: a ground like that goes over to amber.
    let own = bgr(lead.map_or(rgb(0x6A55A8), |c| { let (h, s, v) = c.hsv(); if (0.085..0.21).contains(&h) { Color::from_hsv(0.085 + (h - 0.085) * 0.12, s, v) } else { c } }));
    // The ground, above and below.
    let (top, bottom) = match (dress, kind.full) {
        (Dress::Light, Some(c)) => (c, c),
        (Dress::Light, None) if kind.light > 0.86 => ([64.0, 62.0, 61.0], [34.0, 32.0, 32.0]),
        (Dress::Light, None) => ([255.0; 3], [238.0, 233.0, 232.0]),
        (Dress::Own, Some(c)) if plain.is_none() => (mix3(c, [255.0; 3], 0.05), mix3(c, [0.0; 3], 0.22)),
        (Dress::Own, _) => (mix3(base, own, 0.42), mix3(base, own, 0.15)),
        (Dress::One(c), _) => (mix3(base, bgr(c), 0.26), mix3(base, bgr(c), 0.08)),
    };
    // Black on dark cannot be seen: a drawing without colours is turned round, a dark coloured one is lit. One with a
    // bright edge is seen as it is.
    let dark = !matches!(dress, Dress::Light) && (loose || plain.is_some_and(|c| c[0] > 128.0)) && { let (inside, edge) = brightness(icon, &kind, plain); inside < 0.36 && edge < 0.42 };
    let scale = if kind.full.is_some() { 1.0 } else if matches!(dress, Dress::Light) { 0.74 } else { 0.72 };
    let k = kind.side / (n as f32 * scale);
    let margin = n as f32 * (1.0 - scale) / 2.0;
    let half = n as f32 / 2.0;
    for y in 0..n { for x in 0..n {
        let (cover, depth) = squircle(x as f32 + 0.5, y as f32 + 0.5, n as f32);
        if cover <= 0.0 { continue; }
        let t = y as f32 / n as f32;
        let (sx, sy) = (kind.x + (x as f32 - margin) * k, kind.y + (y as f32 - margin) * k);
        let mut p = icon.sample(sx, sy, sx + k, sy + k);
        if !matches!(dress, Dress::Light) {
            if let Some(ground) = plain {
                // Such squares often have a line around them; it goes with the ground.
                let k = (depth / (n as f32 * 0.03) - 0.6).clamp(0.0, 1.0);
                p = lift(p, ground).map(|v| v * k);
            }
            else if let (Dress::One(_), Some(ground)) = (dress, kind.full) { p = apart(p, ground); }
            if let Dress::One(c) = dress {
                // How bright it is becomes how much of the colour it takes.
                let l = if p[3] > 1.0 { luma([p[0], p[1], p[2]]) / p[3] } else { 0.0 };
                let l = if dark { 1.0 - l * 0.55 } else { 0.42 + 0.58 * l };
                let ink = mix3(bgr(c), [255.0; 3], 0.10 + 0.25 * l);
                p = [ink[0] * l * p[3] / 255.0, ink[1] * l * p[3] / 255.0, ink[2] * l * p[3] / 255.0, p[3] * (0.25 + 0.75 * l)];
            } else if dark {
                if lead.is_none() { for c in 0..3 { p[c] = (p[3] - p[c]) * [0.86, 0.94, 0.97][c]; } } else { for c in 0..3 { p[c] += (p[3] - p[c]) * 0.26; } }
            }
        }
        // One light, from the upper left: on the ground, and as a fine line on the rim that looks at it.
        let (dx, dy) = ((x as f32 + 0.5 - half) / half, (y as f32 + 0.5 - half) / half);
        let long = (dx * dx + dy * dy).sqrt().max(1e-3);
        let facing = ((-0.55 * dx - 0.835 * dy) / long).max(0.0);
        let rim = (1.0 - (depth / (n as f32 * 0.014) - 0.5).abs()).clamp(0.0, 1.0) * if matches!(dress, Dress::Light) { 0.34 - 0.24 * t } else { 0.05 + 0.30 * facing * facing };
        let glow = if matches!(dress, Dress::Light) { 0.0 } else { let (a, b) = (dx + 0.62, dy + 0.86); 0.16 * (-(a * a + b * b) * 1.1).exp() };
        let mut q = [0u8; 4];
        for c in 0..3 {
            let g = top[c] + (bottom[c] - top[c]) * t;
            let g = g + ((if loose || plain.is_some() { own[c] } else { 255.0 }) - g).max(0.0) * glow;
            let mut v = p[c] + g * (1.0 - p[3] / 255.0);
            // The program's own coloured square: calmer, and in the same light as the others.
            if dress == Dress::Own && kind.full.is_some() && plain.is_none() { v *= 0.93 - 0.11 * (0.55 * dx + 0.835 * dy); }
            q[c] = ((v + (255.0 - v) * rim) * cover).clamp(0.0, 255.0) as u8;
        }
        q[3] = (cover * 255.0) as u8;
        out.set(x, y, q);
    } }
    out
}

/// The darkest of the grounds in the dock.
const NIGHT_TILE: Color = rgb(0x120C20);

/// Takes a white, grey or black ground out from under a drawing: what differs from it stays, with its edges soft.
fn lift(p: [f32; 4], ground: [f32; 3]) -> [f32; 4] {
    if p[3] < 1.0 { return [0.0; 4]; }
    let c: [f32; 3] = std::array::from_fn(|i| p[i] * 255.0 / p[3]);
    let a = (0..3).map(|i| if c[i] > ground[i] { (c[i] - ground[i]) / (255.0 - ground[i]).max(1.0) } else { (ground[i] - c[i]) / ground[i].max(1.0) }).fold(0f32, f32::max);
    // The ground itself is never quite one colour.
    let a = ((a - 0.05) / 0.95).clamp(0.0, 1.0) * p[3] / 255.0;
    if a <= 0.0 { return [0.0; 4]; }
    let k = p[3] / 255.0;
    let v: [f32; 3] = std::array::from_fn(|i| ((c[i] * k - ground[i] * (k - a)) / a).clamp(0.0, 255.0) * a);
    [v[0], v[1], v[2], a * 255.0]
}
/// The same for a coloured ground, for icons of one colour: only how far a point is from the ground counts.
fn apart(p: [f32; 4], ground: [f32; 3]) -> [f32; 4] {
    if p[3] < 1.0 { return [0.0; 4]; }
    let c: [f32; 3] = std::array::from_fn(|i| p[i] * 255.0 / p[3]);
    let far = (0..3).map(|i| (c[i] - ground[i]).abs()).fold(0f32, f32::max) / 255.0;
    let a = ((far - 0.10) / 0.45).clamp(0.0, 1.0) * p[3];
    [c[0] * a / 255.0, c[1] * a / 255.0, c[2] * a / 255.0, a]
}
/// How bright the drawing itself is, without a plain ground: all of it, and where it ends. A strong red is bright, whatever
/// the eye makes of its weight.
fn brightness(icon: &Pixels, kind: &Kind, plain: Option<[f32; 3]>) -> (f32, f32) {
    const G: usize = 48;
    let all: Vec<[f32; 4]> = (0..G * G).map(|i| {
        let (x, y) = (kind.x + ((i % G) as f32 + 0.5) / G as f32 * kind.side, kind.y + ((i / G) as f32 + 0.5) / G as f32 * kind.side);
        let p = icon.sample(x - 0.5, y - 0.5, x + 0.5, y + 0.5);
        plain.map_or(p, |g| lift(p, g))
    }).collect();
    let there = |x: i32, y: i32| (0..G as i32).contains(&x) && (0..G as i32).contains(&y) && all[y as usize * G + x as usize][3] > 128.0;
    let (mut inside, mut edge) = ((0f32, 0f32), (0f32, 0f32));
    for (i, p) in all.iter().enumerate() {
        if p[3] < 128.0 { continue; }
        let (x, y) = ((i % G) as i32, (i / G) as i32);
        let v = p[0].max(p[1]).max(p[2]);
        inside = (inside.0 + v, inside.1 + p[3]);
        if !(there(x - 1, y) && there(x + 1, y) && there(x, y - 1) && there(x, y + 1)) { edge = (edge.0 + v, edge.1 + p[3]); }
    }
    let of = |s: (f32, f32)| if s.1 > 0.0 { s.0 / s.1 } else { 1.0 };
    (of(inside), of(edge))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_colour_a_picture_lives_on() {
        let of = |f: &dyn Fn(u32, u32) -> [u8; 4]| { let mut p = Pixels::new(64, 64); for y in 0..64 { for x in 0..64 { p.set(x, y, f(x, y)); } } p.lead() };
        // A night in blue with a few orange windows: blue, but bright enough to be seen.
        let c = of(&|x, y| if x % 16 == 0 && y % 16 == 0 { [20, 140, 255, 255] } else { [110, 40, 15, 255] }).unwrap();
        assert!(c.b > c.r && c.b > c.g && c.b > 0.8, "{c:?}");
        // Yellow becomes dark enough for white letters.
        assert!(of(&|_, _| [0, 230, 255, 255]).unwrap().luminance() < 0.56);
        assert!(of(&|x, _| [x as u8 * 3; 4]).is_none());
    }

    fn filled(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Pixels {
        let mut p = Pixels::new(w, h);
        for y in 0..h { for x in 0..w { p.set(x, y, f(x, y)); } }
        p
    }

    #[test]
    fn a_square_icon_fills_the_tile() {
        let t = tile(&filled(64, 64, |_, _| [200, 80, 20, 255]), 128, Dress::Light);
        assert_eq!(t.at(0, 0)[3], 0, "corners are cut");
        assert_eq!(t.at(64, 64), [200, 80, 20, 255]);
        assert_eq!(t.at(8, 64), [200, 80, 20, 255]);
    }

    #[test]
    fn a_loose_icon_gets_a_plate_that_shows_it() {
        let dot = |c: [u8; 4]| filled(64, 64, move |x, y| if (x as i32 - 32).pow(2) + (y as i32 - 32).pow(2) < 400 { c } else { [0; 4] });
        assert!(tile(&dot([30, 30, 220, 255]), 128, Dress::Light).at(8, 64)[0] > 200, "a coloured one stands on white");
        assert!(tile(&dot([255, 255, 255, 255]), 128, Dress::Light).at(8, 64)[0] < 80, "a white one on dark");
    }

    #[test]
    fn nothing_stays_nothing() { assert!(tile(&Pixels::new(16, 16), 32, Dress::Own).data.iter().all(|v| *v == 0)); }
}
