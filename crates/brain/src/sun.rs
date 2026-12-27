// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! When the sun rises and sets, reckoned here (NOAA's short formula, good to a minute or two): nobody is asked.
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sun {
    /// Minutes after midnight, universal time; may lie before 0 or beyond 1440.
    Rises { rise: f64, set: f64 },
    /// It does not set today.
    Always,
    /// It does not rise today.
    Never,
}

/// `day` counts from 1 on New Year's Day.
pub fn sun(latitude: f64, longitude: f64, day: u32) -> Sun {
    let g = 2.0 * PI / 365.0 * (day as f64 - 1.0);
    let ahead = 229.18 * (0.000075 + 0.001868 * g.cos() - 0.032077 * g.sin() - 0.014615 * (2.0 * g).cos() - 0.040849 * (2.0 * g).sin());
    let tilt = 0.006918 - 0.399912 * g.cos() + 0.070257 * g.sin() - 0.006758 * (2.0 * g).cos() + 0.000907 * (2.0 * g).sin() - 0.002697 * (3.0 * g).cos() + 0.00148 * (3.0 * g).sin();
    let at = latitude.clamp(-89.9, 89.9).to_radians();
    // Its upper edge touches the horizon, and the air bends the light.
    let half = 90.833f64.to_radians().cos() / (at.cos() * tilt.cos()) - at.tan() * tilt.tan();
    if half < -1.0 { return Sun::Always; }
    if half > 1.0 { return Sun::Never; }
    let half = half.acos().to_degrees();
    Sun::Rises { rise: 720.0 - 4.0 * (longitude + half) - ahead, set: 720.0 - 4.0 * (longitude - half) - ahead }
}

pub fn day_of_year(year: i32, month: u32, day: u32) -> u32 {
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let before = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334][(month.clamp(1, 12) - 1) as usize];
    before + day + (leap && month > 2) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(s: Sun, rise: f64, set: f64) {
        let Sun::Rises { rise: r, set: t } = s else { panic!("{s:?}") };
        assert!((r - rise).abs() < 4.0 && (t - set).abs() < 4.0, "{r} {t}");
    }

    #[test]
    fn as_in_the_almanac() {
        // Istanbul: 8:26 and 17:41 on 26 December, 5:32 and 20:39 on 21 June, all three hours ahead.
        near(sun(41.01, 28.98, day_of_year(2026, 12, 26)), 5.0 * 60.0 + 26.0, 14.0 * 60.0 + 41.0);
        near(sun(41.01, 28.98, day_of_year(2026, 6, 21)), 2.0 * 60.0 + 32.0, 17.0 * 60.0 + 39.0);
        // The north of Norway knows neither in the middle of winter and summer.
        assert_eq!(sun(69.65, 18.96, 355), Sun::Never);
        assert_eq!(sun(69.65, 18.96, 172), Sun::Always);
    }

    #[test]
    fn counts_days() {
        assert_eq!((day_of_year(2026, 1, 1), day_of_year(2026, 12, 31), day_of_year(2028, 12, 31), day_of_year(2028, 3, 1)), (1, 365, 366, 61));
    }
}
