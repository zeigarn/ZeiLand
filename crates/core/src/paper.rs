// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! ZEIGARN's own wallpapers, drawn for the screen they go on: sheets of torn paper one behind the other, a door that
//! stands ajar, and its light on the ground. One light in the picture, and every shadow falls away from it.
use crate::{Color, Pixels, geom::*, lerp};

/// Everything here is in parts of the height of the picture.
#[derive(Clone, Copy)]
enum Cut {
    /// A cloud around the door: half widths to the side and up.
    Round(f32, f32),
    /// Ground from this height down, with a wave of this height and length.
    Ground(f32, f32, f32),
    /// The light on the ground.
    Path,
}

struct Sheet { cut: Cut, colour: Color, edge: Color, seed: u32 }

struct Scene { sheets: Vec<Sheet>, back: Color, shade: Color, stars: bool, grain: f32, /** How dark the shadows are. */ deep: f32, frame: Color, leaf: Color, wide: f32, door: Vec2 }

/// The door: half its width, its height.
const HALF: f32 = 0.034;
const TALL: f32 = 0.142;

fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ seed.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    h as f32 / u32::MAX as f32
}
/// Smooth noise, -1 to 1.
fn noise(x: f32, y: f32, seed: u32) -> f32 {
    let (i, j) = (x.floor(), y.floor());
    let (f, g) = (x - i, y - j);
    let (f, g) = (f * f * (3.0 - 2.0 * f), g * g * (3.0 - 2.0 * g));
    let (i, j) = (i as i32, j as i32);
    lerp(lerp(hash(i, j, seed), hash(i + 1, j, seed), f), lerp(hash(i, j + 1, seed), hash(i + 1, j + 1, seed), f), g) * 2.0 - 1.0
}
fn step(a: f32, b: f32, v: f32) -> f32 { let t = ((v - a) / (b - a)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }

impl Scene {
    fn new(wide: f32, day: bool) -> Scene {
        let door = vec2(wide * if wide < 1.0 { 0.62 } else { 0.70 }, 0.615);
        // From the door outwards, then the ground from far to near.
        let (sky, land): ([u32; 5], [u32; 6]) = if day {
            ([0xFFDFA0, 0xFBE8C6, 0xF5E6DC, 0xECE0EC, 0xE2D7F2], [0xCDBBEA, 0xBCA4E5, 0xA586DC, 0x8E6AD0, 0x7650C0, 0x5E38AC])
        } else {
            ([0xB04C74, 0x8A3E9E, 0x5F2A9E, 0x4B1E9B, 0x351672], [0x3C1A84, 0x311568, 0x271054, 0x1D0B40, 0x15082F, 0x0E0622])
        };
        let edge = |c: u32, k: f32| if day { rgb(c).mix(rgb(0xFFFBF0), 0.55 + 0.25 * k) } else { rgb(c).mix(rgb(0xA98BE0), 0.62 - 0.30 * k) };
        let k = (wide / 1.78).clamp(0.62, 1.5);
        let clouds = [(0.98 * k, 0.60), (0.70 * k, 0.455), (0.47 * k, 0.325), (0.290 * k, 0.232), (0.165 * k, 0.176)];
        let mut sheets: Vec<Sheet> = clouds.iter().enumerate().map(|(i, c)| Sheet { cut: Cut::Round(c.0, c.1), colour: rgb(sky[4 - i]), edge: edge(sky[4 - i], i as f32 / 5.0), seed: 11 + i as u32 }).collect();
        let grounds = [(0.572, 0.034, 0.95), (0.611, 0.007, 1.5), (0.752, 0.046, 1.9), (0.832, 0.044, 1.6), (0.902, 0.036, 2.1), (0.962, 0.030, 1.7)];
        for (i, g) in grounds.iter().enumerate() {
            sheets.push(Sheet { cut: Cut::Ground(g.0, g.1, g.2), colour: rgb(land[i]), edge: edge(land[i], i as f32 / 4.0), seed: 41 + i as u32 });
            if i == 1 { sheets.push(Sheet { cut: Cut::Path, colour: rgb(0xF2A14A), edge: rgb(if day { 0xE27C5C } else { 0xC95A5A }), seed: 61 }); }
        }
        Scene {
            sheets, back: rgb(if day { 0xD6C9EE } else { 0x1B0B38 }), shade: if day { rgb(0x4B1E9B) } else { rgb(0x0C0624) }, stars: !day, grain: if day { 1.0 } else { 2.2 }, deep: if day { 0.22 } else { 0.38 },
            frame: rgb(if day { 0x4B1E9B } else { 0x1B0B38 }), leaf: rgb(if day { 0x8A5BC8 } else { 0x7A3A98 }), wide, door,
        }
    }

    /// How deep a point lies inside a sheet; below nought outside.
    fn depth(&self, s: &Sheet, p: Vec2) -> f32 {
        match s.cut {
            Cut::Round(rx, ry) => {
                let v = vec2((p.x - self.door.x) / rx, (p.y - self.door.y) / ry);
                let far = v.length().max(1e-4);
                // Cut by hand: long, unhurried bends.
                let (s1, c1) = (v.y / far, v.x / far);
                let bend = 1.0 + 0.085 * noise(c1 * 1.5 + 7.0, s1 * 1.5, s.seed) + 0.035 * noise(c1 * 4.0, s1 * 4.0 + 3.0, s.seed);
                (bend - far) * (rx * c1 * c1 + ry * s1 * s1)
            }
            Cut::Ground(y, high, long) => p.y - y - high * noise(p.x / long * 2.2 + 0.7, 0.5, s.seed) - high * 0.22 * noise(p.x / long * 9.0, 1.5, s.seed),
            Cut::Path => {
                // From the sill it widens towards us and to the left.
                let down = p.y - self.door.y;
                if down < -0.004 { return -1.0; }
                let (go, back) = (2.6 + 5.0 * down, 0.62);
                let left = self.door.x - HALF - down * go;
                let right = self.door.x + HALF - down * back;
                ((p.x - left) / (1.0 + go * go).sqrt()).min((right - p.x) / (1.0f32 + back * back).sqrt()).min(down + 0.004)
            }
        }
    }

    fn at(&self, p: Vec2, px: f32) -> [f32; 3] {
        let of = |c: Color| [c.r, c.g, c.b];
        let mix = |a: [f32; 3], b: [f32; 3], t: f32| -> [f32; 3] { std::array::from_fn(|i| lerp(a[i], b[i], t)) };
        let mut c = of(self.back);
        let to = vec2(self.door.x - p.x, self.door.y - TALL * 0.5 - p.y);
        let far = to.length().max(1e-4);
        let toward = vec2(to.x / far, to.y / far);
        // Torn paper: a coarse bite and a fine one.
        let bite = |seed: u32| 0.0020 * noise(p.x * 95.0, p.y * 95.0, seed) + 0.0011 * noise(p.x * 330.0, p.y * 330.0, seed ^ 77);
        let mut stars = self.stars;
        for s in &self.sheets {
            let ground = !matches!(s.cut, Cut::Round(..));
            if ground && stars { stars = false; c = self.star(p, px, c); }
            let d = self.depth(s, p);
            if d < -0.05 { continue; }
            // The shadow lies on the side away from the light, longer the nearer the sheet is to us.
            if !matches!(s.cut, Cut::Path) {
                let off = if ground { 0.010 } else { 0.0075 };
                let v = self.depth(s, vec2(p.x + toward.x * off, p.y + toward.y * off));
                c = mix(c, of(self.shade), self.deep * step(-0.018, 0.006, v));
            }
            let b = bite(s.seed);
            let body = step(-px * 0.6, px * 0.6, d + b);
            if body <= 0.0 { continue; }
            // Where it was torn its pale inside shows, now wider, now not at all.
            let rim = 0.0008 + 0.0026 * (0.5 + 0.5 * noise(p.x * 24.0, p.y * 24.0, s.seed + 5));
            let pale = 1.0 - step(rim - px, rim + px, d + b * 0.25);
            let mut own = of(s.colour);
            if matches!(s.cut, Cut::Path) {
                // Redder with distance.
                let down = (p.y - self.door.y) / 0.15;
                own = mix(of(rgb(0xF9B765)), of(rgb(0xDF7F45)), down.clamp(0.0, 1.0));
                let edge = 1.0 - step(0.002, 0.0062, d + b);
                own = mix(own, of(s.edge), edge);
            } else { own = mix(own, of(s.edge), pale * if ground { 0.55 } else { 0.8 }); }
            // What the light reaches is brighter.
            let lit = 1.0 + 0.16 * (-far * 3.2).exp() - 0.05 * (far * 0.7).min(1.0);
            c = mix(c, own.map(|v| v * lit), body);
        }
        if stars { c = self.star(p, px, c); }
        c = self.stand(p, px, c, of(self.shade));
        // Felt more than seen.
        let grain = 0.012 * noise(p.x * 520.0, p.y * 520.0, 3) + 0.010 * noise(p.x * 210.0, p.y * 130.0, 4) + 0.012 * noise(p.x * 60.0, p.y * 60.0, 5);
        c.map(|v| (v * (1.0 + grain * self.grain)).clamp(0.0, 1.0))
    }

    fn star(&self, p: Vec2, px: f32, c: [f32; 3]) -> [f32; 3] {
        const CELL: f32 = 0.115;
        let (i, j) = ((p.x / CELL).floor(), (p.y / CELL).floor());
        let (a, b, k) = (hash(i as i32, j as i32, 91), hash(i as i32, j as i32, 92), hash(i as i32, j as i32, 93));
        let near = vec2((p.x - self.door.x) / 0.62, (p.y - self.door.y) / 0.42).length();
        if k < 0.52 || near < 1.0 || p.y < 0.035 { return c; }
        let at = vec2((i + 0.15 + 0.7 * a) * CELL, (j + 0.15 + 0.7 * b) * CELL);
        let r = 0.0009 + 0.0011 * hash(i as i32, j as i32, 94);
        let on = 0.85 * step(r + px, r - px * 0.4, (p - at).length());
        std::array::from_fn(|n| lerp(c[n], [0.93, 0.88, 0.86][n], on))
    }

    /// The door itself: its light, its frame, and the leaf that opens towards us.
    fn stand(&self, p: Vec2, px: f32, mut c: [f32; 3], shade: [f32; 3]) -> [f32; 3] {
        let q = vec2(p.x - self.door.x, p.y - self.door.y);
        if q.x < -0.2 || q.x > 0.24 || q.y > 0.09 || q.y < -0.36 { return c; }
        let of = |c: Color| [c.r, c.g, c.b];
        let mix = |a: [f32; 3], b: [f32; 3], t: f32| -> [f32; 3] { std::array::from_fn(|i| lerp(a[i], b[i], t)) };
        let soft = |d: f32| step(-px * 0.7, px * 0.7, d);
        // The paper around it takes a little of its warmth.
        let near = vec2(q.x, q.y + TALL * 0.5);
        let warm = (-(near.x * near.x * 1.3 + near.y * near.y) * 170.0).exp();
        c = mix(c, of(rgb(0xF2A14A)), 0.30 * warm);
        let inside = |x0: f32, x1: f32, top: f32, bottom: f32| (q.x - x0).min(x1 - q.x).min(q.y - top).min(bottom - q.y);
        let frame = inside(-HALF - 0.008, HALF + 0.008, -TALL - 0.009, 0.004);
        c = mix(c, of(self.frame), soft(frame));
        let open = inside(-HALF, HALF, -TALL, 0.004);
        let light = mix(of(rgb(0xFFF1CC)), of(rgb(0xFFDD9C)), ((q.y + TALL) / TALL).clamp(0.0, 1.0));
        c = mix(c, light, soft(open));
        // Its free edge is the nearer and so the longer one.
        const LEAF: f32 = 0.047;
        let t = (q.x - HALF - 0.002) / LEAF;
        if (-0.1..1.1).contains(&t) {
            let (top, bottom) = (-TALL - 0.014 * t, 0.004 + 0.019 * t);
            let d = (q.x - HALF - 0.002).min(HALF + 0.002 + LEAF - q.x).min(q.y - top).min(bottom - q.y);
            let own = mix(of(self.leaf), shade, 0.10 + 0.32 * t);
            c = mix(c, own, soft(d));
            // Two panels, a knob.
            for (a, b) in [(0.10, 0.44), (0.53, 0.90)] {
                let (y0, y1) = (lerp(top, bottom, a), lerp(top, bottom, b));
                let e = (q.x - HALF - 0.002 - LEAF * 0.18).min(HALF + 0.002 + LEAF * 0.80 - q.x).min(q.y - y0).min(y1 - q.y);
                c = mix(c, mix(own, shade, 0.26), soft(e));
            }
            let knob = vec2(q.x - HALF - LEAF * 0.90, q.y - lerp(top, bottom, 0.51)).length();
            c = mix(c, of(rgb(0xF2A14A)), soft(0.0032 - knob));
        }
        c
    }
}

/// A wallpaper of this size: the night, or the day.
pub fn wall(w: u32, h: u32, day: bool) -> Pixels {
    let mut out = Pixels::new(w, h);
    if w == 0 || h == 0 { return out; }
    let scene = Scene::new(w as f32 / h as f32, day);
    let px = 1.0 / h as f32;
    let threads = std::thread::available_parallelism().map_or(4, |n| (n.get() / 2).max(1));
    let rows = (h as usize).div_ceil(threads * 4);
    let scene = &scene;
    let parts: Vec<(usize, &mut [u8])> = out.data.chunks_mut(rows * w as usize * 4).enumerate().collect();
    let parts = std::sync::Mutex::new(parts);
    std::thread::scope(|s| for _ in 0..threads {
        s.spawn(|| while let Some((n, part)) = { let p = parts.lock().unwrap().pop(); p } {
            for (i, q) in part.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let (x, y) = (i % w as usize, n * rows + i / w as usize);
                let c = scene.at(vec2((x as f32 + 0.5) * px, (y as f32 + 0.5) * px), px);
                *q = [(c[2] * 255.0 + 0.5) as u8, (c[1] * 255.0 + 0.5) as u8, (c[0] * 255.0 + 0.5) as u8, 255];
            }
        });
    });
    debug_assert!(scene.wide > 0.0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_door_with_light_in_any_shape() {
        for (w, h) in [(320, 180), (430, 180), (120, 200)] {
            for day in [false, true] {
                let p = wall(w, h, day);
                let door = Scene::new(w as f32 / h as f32, day).door;
                let c = p.at((door.x * h as f32) as u32, ((door.y - TALL / 2.0) * h as f32) as u32);
                assert!(c[2] > 230 && c[1] > 200, "{w}×{h} {day}: {c:?}");
                // The day is bright, the night is dark, where windows and signs will lie.
                let mean = p.data.iter().step_by(97).map(|v| *v as u32).sum::<u32>() / p.data.iter().step_by(97).count() as u32;
                assert!(if day { mean > 140 } else { mean < 125 }, "{mean}");
            }
        }
    }
}
