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

/// Turns any program's icon into a tile of one shape, as Apple does since 2025: an icon that is a filled square already
/// fills the tile; anything else stands, a little smaller, on a light or dark plate that suits it.
pub fn tile(icon: &Pixels, n: u32) -> Pixels {
    let mut out = Pixels::new(n, n);
    let Some((x0, y0, x1, y1)) = icon.content() else { return out };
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
            light += (p[2] * 0.2126 + p[1] * 0.7152 + p[0] * 0.0722) * k / 255.0 * p[3];
            sum += p[3];
            if depth < 4.0 && p[3] > 200.0 { for c in 0..3 { border.0[c] += p[c] * k; } border.1 += 1.0; }
        }
    } }
    let full = solid as f32 / inside.max(1) as f32 > 0.93 && (w / h - 1.0).abs() < 0.08;
    let light = if sum > 0.0 { light / sum } else { 0.0 };

    // The plate: the icon's own edge colour under a filled square (its corners may be cut), else white or near black.
    let (top, bottom) = if full && border.1 > 0.0 {
        let c = [border.0[0] / border.1, border.0[1] / border.1, border.0[2] / border.1];
        (c, c)
    } else if light > 0.86 { ([64.0, 62.0, 61.0], [34.0, 32.0, 32.0]) } else { ([255.0, 255.0, 255.0], [238.0, 233.0, 232.0]) };
    let scale = if full { 1.0 } else { 0.74 };
    let k = side / (n as f32 * scale);
    let margin = n as f32 * (1.0 - scale) / 2.0;
    for y in 0..n { for x in 0..n {
        let (cover, depth) = squircle(x as f32 + 0.5, y as f32 + 0.5, n as f32);
        if cover <= 0.0 { continue; }
        let t = y as f32 / n as f32;
        let (sx, sy) = (ox + (x as f32 - margin) * k, oy + (y as f32 - margin) * k);
        let p = icon.sample(sx, sy, sx + k, sy + k);
        // A fine light line inside the rim, brighter at the top, as if the tile were a thin piece of glass.
        let rim = (1.0 - (depth / (n as f32 * 0.016) - 0.5).abs()).clamp(0.0, 1.0) * (0.34 - 0.24 * t);
        let mut q = [0u8; 4];
        for c in 0..3 {
            let base = top[c] + (bottom[c] - top[c]) * t;
            let v = p[c] + base * (1.0 - p[3] / 255.0);
            q[c] = ((v + (255.0 - v) * rim) * cover).clamp(0.0, 255.0) as u8;
        }
        q[3] = (cover * 255.0) as u8;
        out.set(x, y, q);
    } }
    out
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
        let t = tile(&filled(64, 64, |_, _| [200, 80, 20, 255]), 128);
        assert_eq!(t.at(0, 0)[3], 0, "corners are cut");
        assert_eq!(t.at(64, 64), [200, 80, 20, 255]);
        assert_eq!(t.at(8, 64), [200, 80, 20, 255]);
    }

    #[test]
    fn a_loose_icon_gets_a_plate_that_shows_it() {
        let dot = |c: [u8; 4]| filled(64, 64, move |x, y| if (x as i32 - 32).pow(2) + (y as i32 - 32).pow(2) < 400 { c } else { [0; 4] });
        assert!(tile(&dot([30, 30, 220, 255]), 128).at(8, 64)[0] > 200, "a coloured one stands on white");
        assert!(tile(&dot([255, 255, 255, 255]), 128).at(8, 64)[0] < 80, "a white one on dark");
    }

    #[test]
    fn nothing_stays_nothing() { assert!(tile(&Pixels::new(16, 16), 32).data.iter().all(|v| *v == 0)); }
}
