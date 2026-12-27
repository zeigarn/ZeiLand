// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The sign of ZeiLand and the icons that go with it. What is not finished stays in the mind: a ring that has not
//! closed, and its last piece, the island of the screen, on its way in. The others are made of the same few things: a dark tile, thick cream strokes, one light.
use std::f32::consts::TAU;

use zei_core::*;

use crate::{Painter, Seg};

/// The cream of the sign, a little paler than that of the letters.
pub const CREAM: Color = rgb(0xF3F0E8);
pub const LIGHT: Color = rgb(0xFF9424);
/// What the light gives to the cream beside it.
const LIT: Color = rgb(0xFFC27A);

/// The measures of the sign in parts of half a tile. Small pictures get thicker strokes.
#[derive(Clone, Copy)]
pub struct Ring { /** Its middle lies so far to the left and below. */ pub off: f32, pub radius: f32, pub width: f32, /** Half of the opening, in turns. */ pub gap: f32, /** The middle of the piece, to the right and above. */ pub piece: f32, pub long: f32 }
pub const LARGE: Ring = Ring { off: 0.10, radius: 0.46, width: 0.27, gap: 0.150, piece: 0.42, long: 0.14 };
pub const SMALL: Ring = Ring { off: 0.13, radius: 0.48, width: 0.33, gap: 0.150, piece: 0.47, long: 0.13 };

impl Painter<'_> {
    /// The sign alone, around `at`; `half` is half of the tile it would stand on. `open` 0..1: how far it has been drawn,
    /// with its piece coming in from outside.
    pub fn ring_sign(&mut self, at: Vec2, half: f32, m: Ring, cream: Color, light: Color, open: f32) {
        let (open, r, w) = (open.clamp(0.0, 1.0), m.radius * half, m.width * half);
        let c = vec2(at.x - m.off * half, at.y + m.off * half);
        let (from, to) = (0.125 + m.gap, 1.125 - m.gap);
        let to_now = from + (to - from) * open;
        // Warmer towards the light.
        if cream == CREAM { self.arc_lit(c, r, w, from, to_now, CREAM, LIT, vec2(at.x + m.piece * half, at.y - m.piece * half), 1.15 * half); } else if open > 0.0 { self.arc(c, r, w, from, to_now, cream); }
        let (d, l) = ((m.piece + 0.55 * (1.0 - open)) * half, m.long * half * std::f32::consts::FRAC_1_SQRT_2);
        self.line(vec2(at.x + d - l, at.y - d - l), vec2(at.x + d + l, at.y - d + l), w, light.fade((open * 3.0).min(1.0)));
    }

    /// The whole icon.
    pub fn sign(&mut self, r: Rect, small: bool) {
        let (at, half, m) = (r.center(), r.w / 2.0, if small { SMALL } else { LARGE });
        self.dark_tile(r);
        if !small { self.lamp(vec2(at.x + 0.44 * half, at.y - 0.44 * half), half * 0.95, 0.42, r); }
        self.ring_sign(at, half, m, CREAM, LIGHT, 1.0);
    }

    /// The ground all of them stand on.
    pub fn dark_tile(&mut self, r: Rect) {
        let radius = r.w * 0.225;
        // The edge catches a little light from above, so that the tile does not sink into a dark dock.
        self.squircle_gradient(r, radius, rgb(0x4A4C57), rgb(0x24252B));
        let line = (r.w / 90.0).clamp(0.5, 3.0);
        self.squircle_gradient(r.inset(line), radius - line, rgb(0x212228), rgb(0x0C0D10));
    }
    /// The same in the violet of the night, lit from the upper left: under the signs in dock and lists.
    pub fn night_tile(&mut self, r: Rect) {
        let radius = r.w * 0.225;
        self.squircle_gradient(r, radius, rgb(0x5B4B83), rgb(0x261B42));
        let line = (r.w / 90.0).clamp(0.5, 3.0);
        let inner = r.inset(line);
        self.squircle_gradient(inner, radius - line, rgb(0x33244F), rgb(0x150D27));
        self.glow(vec2(r.x + r.w * 0.16, r.y + r.h * 0.06), r.w * 0.85, rgb(0x8A6FC8).alpha(0.22), inner, radius - line);
    }

    fn lamp(&mut self, at: Vec2, reach: f32, strength: f32, tile: Rect) { let line = (tile.w / 90.0).clamp(0.5, 3.0); self.glow(at, reach, LIGHT.alpha(strength), tile.inset(line), tile.w * 0.225 - line); }

    /// A page or a kind of thing: its sign in its own colour on the same ground.
    pub fn tile_of(&mut self, r: Rect, glyph: char, c: Color) {
        self.night_tile(r);
        // What is dark itself would not be seen on it, and a deep blue only just.
        let seen = 0.30 * c.r + 0.59 * c.g + 0.11 * c.b;
        let c = if c.r.max(c.g).max(c.b) < 0.4 { CREAM } else { c.mix(rgb(0xFFFFFF), ((0.55 - seen) * 1.1).clamp(0.0, 0.35)) };
        self.icon(glyph, r.center(), r.w * 0.64, c, crate::Face::IconFill);
    }

    /// The program's own things in the dock: apps, settings, downloads, the bin empty and full. False: not one of them.
    pub fn own_sign(&mut self, which: &str, r: Rect) -> bool {
        if !matches!(which, "apps" | "settings" | "downloads" | "bin" | "bin-full") { return false; }
        self.night_tile(r);
        let (c, half) = (r.center(), r.w / 2.0);
        let at = |x: f32, y: f32| vec2(c.x + x * half, c.y + y * half);
        let w = 0.165 * half;
        match which {
            "apps" => {
                const APART: f32 = 0.40;
                self.lamp(at(APART, -APART), half * 0.57, 0.36, r);
                for i in 0..9 { let (x, y) = (i % 3, i / 3); self.circle(at((x as f32 - 1.0) * APART, (y as f32 - 1.0) * APART), 0.132 * half, if (x, y) == (2, 0) { LIGHT } else { CREAM }); }
            }
            "settings" => {
                self.lamp(c, half * 0.61, 0.36, r);
                for i in 0..8 { let (s, k) = (i as f32 / 8.0 * TAU).sin_cos(); self.line(at(s * 0.42, k * 0.42), at(s * 0.53, k * 0.53), 0.175 * half, CREAM); }
                self.ring(c, 0.365 * half, 0.17 * half, CREAM);
                self.circle(c, 0.125 * half, LIGHT);
            }
            "downloads" => {
                self.lamp(at(0.0, 0.47), half * 0.68, 0.36, r);
                self.line(at(0.0, -0.52), at(0.0, 0.08), w, CREAM);
                let _ = self.path(&[Seg::Move(at(-0.27, -0.16)), Seg::Line(at(0.0, 0.11)), Seg::Line(at(0.27, -0.16))], false, Some(w), CREAM);
                self.line(at(-0.34, 0.47), at(0.34, 0.47), w, LIGHT);
            }
            _ => {
                let full = which == "bin-full";
                // What was thrown away looks out over the edge; the lid stands open for it.
                if full { self.lamp(at(0.02, -0.20), half * 0.68, 0.36, r); self.circle(at(0.03, -0.20), 0.20 * half, LIGHT); }
                let low = if full { -0.06 } else { -0.20 };
                let _ = self.path(&[Seg::Move(at(-0.33, low)), Seg::Line(at(-0.255, 0.50)), Seg::Line(at(0.255, 0.50)), Seg::Line(at(0.33, low))], true, None, CREAM);
                let _ = self.path(&[Seg::Move(at(-0.33, low)), Seg::Line(at(-0.255, 0.50)), Seg::Line(at(0.255, 0.50)), Seg::Line(at(0.33, low))], true, Some(0.10 * half), CREAM);
                for x in [-0.12f32, 0.12] { self.line(at(x * 1.04, low + 0.17), at(x * 0.90, 0.37), 0.062 * half, rgb(0x20163A)); }
                if full { self.line(at(-0.40, -0.44), at(0.30, -0.62), 0.135 * half, CREAM); }
                else { self.line(at(-0.42, -0.42), at(0.42, -0.42), 0.135 * half, CREAM); self.line(at(-0.10, -0.555), at(0.10, -0.555), 0.10 * half, CREAM); }
            }
        }
        true
    }
}
