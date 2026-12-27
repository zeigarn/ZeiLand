// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The brain of the level bars: from peaks to heights.

/// How often the sound is listened to, in seconds; the shares below are per this long.
const FRAME: f32 = 0.033;
const FLOOR: f32 = 0.18; // bar height in silence
const CEILING_DECAY: f32 = 0.992; // the auto-gain forgets a loud peak in about 4 s
const MIN_CEILING: f32 = 0.02; // anything quieter is silence, not quiet music
const ATTACK: f32 = 0.65; // share of the way to a higher target covered per frame
const RELEASE: f32 = 0.25; // ... and to a lower one: bars jump up, fall back slowly

/// Four bars that move with what is playing. Automatic gain makes quiet and loud tracks equally lively.
/// New heights are chosen about 30 times a second, the bars glide to them at any frame rate.
#[derive(Clone, Debug)]
pub struct LevelMeter {
    pub bars: [f32; 4],
    rest: [f32; 4],
    targets: [f32; 4],
    ceiling: f32,
    previous_mid: f32,
    clock: f32,
    held: [f32; 2],
    seed: u32,
}

impl LevelMeter {
    /// `rest` is the shape the bars stand in while nothing plays.
    pub fn new(rest: [f32; 4]) -> LevelMeter {
        LevelMeter { bars: rest, rest, targets: rest, ceiling: MIN_CEILING, previous_mid: 0.0, clock: FRAME, held: [0.0; 2], seed: 0x9E37_79B9 }
    }

    /// Before the bars come on screen: a loud passage from last time must not flatten them.
    pub fn start(&mut self) {
        (self.ceiling, self.previous_mid, self.clock, self.held) = (MIN_CEILING, 0.0, FRAME, [0.0; 2]);
    }

    /// Back to the resting shape.
    pub fn stop(&mut self) { (self.bars, self.targets) = (self.rest, self.rest); }

    /// Moves on by `dt` seconds with the latest peaks (left, right; 0..1). False when no bar moved: nothing to redraw.
    pub fn step(&mut self, dt: f32, peaks: [f32; 2]) -> bool {
        for (h, p) in self.held.iter_mut().zip(peaks) { *h = h.max(p); }
        self.clock += dt;
        if self.clock >= FRAME {
            let frames = (self.clock / FRAME).floor();
            self.clock -= frames * FRAME;
            self.listen(frames);
        }
        let mut moved = false;
        for (bar, target) in self.bars.iter_mut().zip(self.targets) {
            let share = if target > *bar { ATTACK } else { RELEASE };
            if ((target - *bar) * share).abs() < 0.002 { continue; } // settled, e.g. in silence
            *bar += (target - *bar) * (1.0 - (1.0 - share).powf(dt / FRAME));
            moved = true;
        }
        moved
    }

    fn listen(&mut self, frames: f32) {
        let [left, right] = std::mem::take(&mut self.held);
        let mid = (left + right) / 2.0;
        self.ceiling = left.max(right).max(self.ceiling * CEILING_DECAY.powf(frames)).max(MIN_CEILING);
        // Four bars from two channels: left, centre, right, and the centre a moment ago (a slight ripple).
        for (i, peak) in [left, mid, right, self.previous_mid].into_iter().enumerate() {
            let loudness = (peak / self.ceiling).clamp(0.0, 1.0);
            // Squaring stretches the loud end so beats stand out from the sustained level; the random factor
            // keeps bars fed by near-identical signals (most music is close to mono) from moving in lockstep.
            self.targets[i] = FLOOR + (1.0 - FLOOR) * loudness * loudness * (0.7 + 0.3 * self.random());
        }
        self.previous_mid = mid;
    }

    fn random(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed >> 8) as f32 / (1 << 24) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REST: [f32; 4] = [0.4, 0.8, 0.6, 0.3];

    /// The average height over some seconds of a beat this loud.
    fn liveliness(loud: f32, dt: f32) -> f32 {
        let mut m = LevelMeter::new(REST);
        m.start();
        let (mut sum, mut n, mut t) = (0.0, 0, 0.0f32);
        while t < 13.0 {
            let p = if t % 2.0 < 0.5 { loud } else { loud * 0.3 };
            m.step(dt, [p, p]);
            if t > 1.0 { sum += m.bars.iter().sum::<f32>() / 4.0; n += 1; }
            t += dt;
        }
        sum / n as f32
    }

    #[test]
    fn quiet_and_loud_are_equally_lively() {
        let (quiet, loud) = (liveliness(0.05, FRAME), liveliness(0.9, FRAME));
        assert!((quiet - loud).abs() < 0.01, "{quiet} {loud}");
        assert!(loud > FLOOR + 0.1);
    }

    #[test]
    fn same_at_any_frame_rate() {
        let (slow, fast) = (liveliness(0.5, 1.0 / 30.0), liveliness(0.5, 1.0 / 144.0));
        assert!((slow - fast).abs() < 0.05, "{slow} {fast}");
    }

    #[test]
    fn silence_comes_to_rest() {
        let mut m = LevelMeter::new(REST);
        m.start();
        for _ in 0..30 { m.step(FRAME, [0.8, 0.7]); }
        assert!(m.bars.iter().all(|b| *b > 0.6), "{:?}", m.bars);
        let mut steps = 0;
        while m.step(FRAME, [0.001, 0.0]) { steps += 1; assert!(steps < 60); }
        assert!(m.bars.iter().all(|b| (b - FLOOR).abs() < 0.02), "{:?}", m.bars);
        m.stop();
        assert_eq!(m.bars, REST);
    }
}
