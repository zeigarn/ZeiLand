//! The clock on the wall and how to say it.
use windows::Win32::System::SystemInformation::GetLocalTime;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Now { pub year: i32, pub month: u32, pub day: u32, pub weekday: u32, pub hour: u32, pub minute: u32, pub second: u32, pub ms: u32 }

pub fn now() -> Now {
    let t = unsafe { GetLocalTime() };
    Now { year: t.wYear as i32, month: t.wMonth as u32, day: t.wDay as u32, weekday: t.wDayOfWeek as u32, hour: t.wHour as u32, minute: t.wMinute as u32, second: t.wSecond as u32, ms: t.wMilliseconds as u32 }
}

const MONTHS: [(&str, &str); 12] = [("Ocak", "January"), ("Şubat", "February"), ("Mart", "March"), ("Nisan", "April"), ("Mayıs", "May"), ("Haziran", "June"),
    ("Temmuz", "July"), ("Ağustos", "August"), ("Eylül", "September"), ("Ekim", "October"), ("Kasım", "November"), ("Aralık", "December")];
const DAYS: [(&str, &str); 7] = [("Pazar", "Sunday"), ("Pazartesi", "Monday"), ("Salı", "Tuesday"), ("Çarşamba", "Wednesday"), ("Perşembe", "Thursday"), ("Cuma", "Friday"), ("Cumartesi", "Saturday")];

pub fn month(m: u32) -> &'static str { let n = MONTHS[(m.clamp(1, 12) - 1) as usize]; crate::tr(n.0, n.1) }
pub fn day(d: u32) -> &'static str { let n = DAYS[(d % 7) as usize]; crate::tr(n.0, n.1) }
pub fn short(s: &str) -> String { s.chars().take(3).collect() }
/// Two letters for the head of a calendar; Turkish needs them to tell the days apart.
pub fn tiny(d: u32) -> &'static str { crate::tr(["Pz", "Pt", "Sa", "Ça", "Pe", "Cu", "Ct"][d as usize % 7], ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"][d as usize % 7]) }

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
