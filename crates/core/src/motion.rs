// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Springs instead of fixed curves: a target can change in mid-flight and the speed carries over.

/// How a spring moves: `response` is roughly the time to arrive, in seconds; `damping` 1 comes to rest without
/// swinging past, less than 1 bounces a little.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Feel { pub response: f32, pub damping: f32 }

impl Feel {
    pub const fn new(response: f32, damping: f32) -> Feel { Feel { response, damping } }
    /// Presses, hovers, small things.
    pub const QUICK: Feel = Feel::new(0.22, 1.0);
    /// Panels and sizes.
    pub const SMOOTH: Feel = Feel::new(0.38, 0.86);
    /// Things that arrive with a little swing.
    pub const BOUNCY: Feel = Feel::new(0.45, 0.68);
    /// The dock following the pointer.
    pub const FOLLOW: Feel = Feel::new(0.16, 1.0);
    pub fn faster(self, k: f32) -> Feel { Feel { response: self.response / k, ..self } }
}

#[derive(Clone, Copy, Debug)]
pub struct Spring { pub value: f32, pub velocity: f32, pub target: f32, pub feel: Feel }

impl Spring {
    pub fn at(value: f32) -> Spring { Spring { value, velocity: 0.0, target: value, feel: Feel::SMOOTH } }

    pub fn settled(&self) -> bool {
        // Values are pixels or 0..1; a thousandth of either cannot be seen.
        (self.value - self.target).abs() < 0.001 && self.velocity.abs() < 0.01
    }

    pub fn snap(&mut self) { self.value = self.target; self.velocity = 0.0; }
    pub fn jump(&mut self, value: f32) { self.target = value; self.snap(); }

    /// Moves on by `dt` seconds with the exact solution, so any frame rate (or a dropped frame) gives the same path.
    /// True while it is still moving.
    pub fn step(&mut self, dt: f32) -> bool {
        if self.settled() { self.snap(); return false; }
        let w = std::f32::consts::TAU / self.feel.response.max(0.01);
        let z = self.feel.damping.clamp(0.05, 1.0);
        let (x, v) = (self.value - self.target, self.velocity);
        let decay = (-z * w * dt).exp();
        let (nx, nv) = if z > 0.999 {
            let b = v + w * x;
            ((x + b * dt) * decay, (b - w * (x + b * dt)) * decay)
        } else {
            let wd = w * (1.0 - z * z).sqrt();
            let b = (v + z * w * x) / wd;
            let (s, c) = (wd * dt).sin_cos();
            let nx = (x * c + b * s) * decay;
            (nx, (b * wd * c - x * wd * s) * decay - z * w * nx)
        };
        self.value = self.target + nx;
        self.velocity = nv;
        if self.settled() { self.snap(); return false; }
        true
    }
}

pub fn ease_out(t: f32) -> f32 { let u = 1.0 - t.clamp(0.0, 1.0); 1.0 - u * u * u }
pub fn ease_in_out(t: f32) -> f32 { let t = t.clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }
/// 0 before `a`, 1 after `b`, straight between.
pub fn ramp(x: f32, a: f32, b: f32) -> f32 { ((x - a) / (b - a)).clamp(0.0, 1.0) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_path_at_any_frame_rate() {
        for feel in [Feel::QUICK, Feel::SMOOTH, Feel::BOUNCY] {
            let run = |steps: u32| {
                let mut s = Spring { target: 100.0, feel, ..Spring::at(0.0) };
                for _ in 0..steps { s.step(0.2 / steps as f32); }
                s.value
            };
            assert!((run(1) - run(50)).abs() < 0.05, "{feel:?} {} {}", run(1), run(50));
        }
    }

    #[test]
    fn arrives_and_rests() {
        let mut s = Spring { target: 1.0, feel: Feel::BOUNCY, ..Spring::at(0.0) };
        let mut frames = 0;
        while s.step(1.0 / 60.0) { frames += 1; assert!(frames < 200); }
        assert_eq!(s.value, 1.0);
    }
}
