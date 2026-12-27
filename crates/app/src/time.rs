// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The clock on the wall and how to say it.
use windows::Win32::System::SystemInformation::GetLocalTime;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Now { pub year: i32, pub month: u32, pub day: u32, pub weekday: u32, pub hour: u32, pub minute: u32, pub second: u32, pub ms: u32 }

pub fn now() -> Now {
    let t = unsafe { GetLocalTime() };
    Now { year: t.wYear as i32, month: t.wMonth as u32, day: t.wDay as u32, weekday: t.wDayOfWeek as u32, hour: t.wHour as u32, minute: t.wMinute as u32, second: t.wSecond as u32, ms: t.wMilliseconds as u32 }
}

/// How many minutes this clock is ahead of universal time.
pub fn ahead() -> i32 {
    let (here, there) = (now(), unsafe { windows::Win32::System::SystemInformation::GetSystemTime() });
    let m = (here.hour * 60 + here.minute) as i32 - (there.wHour as i32 * 60 + there.wMinute as i32);
    // A day apart where the date line is near; steps of five so that a minute passing in between does not show.
    let m = if m > 14 * 60 { m - 1440 } else if m < -12 * 60 { m + 1440 } else { m };
    (m as f32 / 5.0).round() as i32 * 5
}

const MONTHS: [(&str, &str); 12] = [("Ocak", "January"), ("Şubat", "February"), ("Mart", "March"), ("Nisan", "April"), ("Mayıs", "May"), ("Haziran", "June"),
    ("Temmuz", "July"), ("Ağustos", "August"), ("Eylül", "September"), ("Ekim", "October"), ("Kasım", "November"), ("Aralık", "December")];
const DAYS: [(&str, &str); 7] = [("Pazar", "Sunday"), ("Pazartesi", "Monday"), ("Salı", "Tuesday"), ("Çarşamba", "Wednesday"), ("Perşembe", "Thursday"), ("Cuma", "Friday"), ("Cumartesi", "Saturday")];

pub fn month(m: u32) -> &'static str { let n = MONTHS[(m.clamp(1, 12) - 1) as usize]; crate::tr(n.0, n.1) }
pub fn day(d: u32) -> &'static str { let n = DAYS[(d % 7) as usize]; crate::tr(n.0, n.1) }
pub fn short(s: &str) -> String { s.chars().take(3).collect() }

/// A moment in seconds since 1970 as a day on this clock: "26 Aralık 2026, 14:30".
pub fn date_of(seconds: u64) -> Option<String> {
    use windows::Win32::{Foundation::{FILETIME, SYSTEMTIME}, System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime}};
    let t = (seconds + 11_644_473_600) * 10_000_000;
    let (mut utc, mut here) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        FileTimeToSystemTime(&FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 }, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut here).ok()?;
    }
    Some(if crate::english() { format!("{} {}, {}, {:02}:{:02}", month(here.wMonth as u32), here.wDay, here.wYear, here.wHour, here.wMinute) } else { format!("{} {} {}, {:02}:{:02}", here.wDay, month(here.wMonth as u32), here.wYear, here.wHour, here.wMinute) })
}

impl Now {
    pub fn clock(&self, seconds: bool) -> String { if seconds { format!("{:02}:{:02}:{:02}", self.hour, self.minute, self.second) } else { format!("{:02}:{:02}", self.hour, self.minute) } }
    /// "26 Ara Cmt" / "Sat Dec 26"
    pub fn date_short(&self) -> String {
        let (m, d) = (short(month(self.month)), short(day(self.weekday)));
        if crate::english() { format!("{d} {m} {}", self.day) } else { format!("{} {m} {}", self.day, ["Paz", "Pzt", "Sal", "Çar", "Per", "Cum", "Cmt"][self.weekday as usize % 7]) }
    }
    /// "26 Aralık Cumartesi" / "Saturday, December 26"
    pub fn date_long(&self) -> String {
        if crate::english() { format!("{}, {} {}", day(self.weekday), month(self.month), self.day) } else { format!("{} {} {}", self.day, month(self.month), day(self.weekday)) }
    }
    pub fn ms_to_next(&self, seconds: bool) -> u64 { (if seconds { 1000 - self.ms } else { (60 - self.second) * 1000 - self.ms } + 5) as u64 }
}
