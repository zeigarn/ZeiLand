// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! A calendar date and a time on the wall clock, without time zones. Every value is a real one: sums stop at the years
//! 1 and 9999 instead of wrapping or failing.

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

const DAY: i64 = 86_400;
const FIRST: i32 = -719_162; // 0001-01-01
const LAST: i32 = 2_932_896; // 9999-12-31

const MONTHS_TR: [&str; 12] = ["Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül", "Ekim", "Kasım", "Aralık"];
const MONTHS_EN: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAYS_TR: [&str; 7] = ["Pazartesi", "Salı", "Çarşamba", "Perşembe", "Cuma", "Cumartesi", "Pazar"];
const DAYS_EN: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAYS_TR_SHORT: [&str; 7] = ["Pzt", "Sal", "Çar", "Per", "Cum", "Cmt", "Paz"];

pub fn leap(year: i32) -> bool { year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) }

pub fn month_len(year: i32, month: u32) -> u32 {
    match month { 2 => 28 + leap(year) as u32, 4 | 6 | 9 | 11 => 30, _ => 31 }
}

/// `month` is 1 to 12, anything else counts as the nearest of them.
pub fn month_name(month: u32, turkish: bool) -> &'static str {
    (if turkish { MONTHS_TR } else { MONTHS_EN })[month.clamp(1, 12) as usize - 1]
}
pub fn month_short(month: u32, turkish: bool) -> &'static str { crate::lex::head(month_name(month, turkish), if turkish && matches!(month, 2 | 8) { 4 } else { 3 }) }
/// `weekday` counts from Monday, 0 to 6.
pub fn day_name(weekday: u32, turkish: bool) -> &'static str { (if turkish { DAYS_TR } else { DAYS_EN })[weekday as usize % 7] }
pub fn day_short(weekday: u32, turkish: bool) -> &'static str {
    if turkish { DAYS_TR_SHORT[weekday as usize % 7] } else { &DAYS_EN[weekday as usize % 7][..3] }
}

/// Kept as the number of days since 1 January 1970.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Date(i32);

impl Date {
    /// None for a day that does not exist, such as 30 February.
    pub fn new(year: i32, month: u32, day: u32) -> Option<Date> {
        if !(1..=9999).contains(&year) || !(1..=12).contains(&month) || day == 0 || day > month_len(year, month) { return None; }
        // The year is counted from March, so the leap day is its last day (Howard Hinnant's days_from_civil).
        let y = year - (month <= 2) as i32;
        let era = y.div_euclid(400);
        let yoe = y.rem_euclid(400);
        let doy = (153 * ((month as i32 + 9) % 12) + 2) / 5 + day as i32 - 1;
        Some(Date(era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468))
    }

    pub fn from_days(days: i64) -> Date { Date(days.clamp(FIRST as i64, LAST as i64) as i32) }
    pub fn days(self) -> i64 { self.0 as i64 }

    pub fn ymd(self) -> (i32, u32, u32) {
        let z = self.0 + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        (yoe + era * 400 + (month <= 2) as i32, month as u32, (doy - (153 * mp + 2) / 5 + 1) as u32)
    }
    pub fn year(self) -> i32 { self.ymd().0 }
    pub fn month(self) -> u32 { self.ymd().1 }
    pub fn day(self) -> u32 { self.ymd().2 }

    /// 0 is Monday, 6 is Sunday.
    pub fn weekday(self) -> u32 { (self.0 + 3).rem_euclid(7) as u32 }
    pub fn plus(self, days: i64) -> Date { Date::from_days(self.days().saturating_add(days)) }
    /// The same day some months on, or the last one of a shorter month.
    pub fn plus_months(self, months: i64) -> Date {
        let (y, m, d) = self.ymd();
        let n = (y as i64 * 12 + m as i64 - 1).saturating_add(months).clamp(12, 9999 * 12 + 11);
        let (y, m) = ((n / 12) as i32, (n % 12) as u32 + 1);
        Date::new(y, m, d.min(month_len(y, m))).unwrap_or(self)
    }
    pub fn first_of_month(self) -> Date { self.plus(1 - self.day() as i64) }
    pub fn monday(self) -> Date { self.plus(-(self.weekday() as i64)) }
    /// ISO 8601 week with the year it belongs to: 1 January can be in week 53 of the year before.
    pub fn week(self) -> (i32, u32) {
        let thursday = self.monday().plus(3);
        let year = thursday.year();
        (year, ((thursday.days() - Date::new(year, 1, 1).map_or(0, Date::days)) / 7 + 1) as u32)
    }

    /// "2026-12-26"
    pub fn iso(self) -> String { let (y, m, d) = self.ymd(); format!("{y:04}-{m:02}-{d:02}") }
    pub fn parse(s: &str) -> Option<Date> {
        let mut parts = s.trim().split('-');
        let mut next = |len: usize| parts.next().filter(|p| p.len() == len && p.bytes().all(|b| b.is_ascii_digit()))?.parse::<u32>().ok();
        let date = Date::new(next(4)? as i32, next(2)?, next(2)?);
        if parts.next().is_some() { None } else { date }
    }

    /// "26 Aralık Cumartesi", "Saturday, December 26"
    pub fn words(self, turkish: bool) -> String {
        let (_, m, d) = self.ymd();
        let (month, day) = (month_name(m, turkish), day_name(self.weekday(), turkish));
        if turkish { format!("{d} {month} {day}") } else { format!("{day}, {month} {d}") }
    }
    /// "26 Aralık 2026 Cumartesi", "Saturday, December 26, 2026"
    pub fn words_year(self, turkish: bool) -> String {
        let (y, m, d) = self.ymd();
        let (month, day) = (month_name(m, turkish), day_name(self.weekday(), turkish));
        if turkish { format!("{d} {month} {y} {day}") } else { format!("{day}, {month} {d}, {y}") }
    }
    /// "26 Ara", "Dec 26"
    pub fn short(self, turkish: bool) -> String {
        let (_, m, d) = self.ymd();
        if turkish { format!("{d} {}", month_short(m, true)) } else { format!("{} {d}", month_short(m, false)) }
    }
    /// The way a person would say it on the day `today`: "yarın", "Perşembe", "12 Oca", "Jan 12, 2028".
    pub fn near(self, today: Date, turkish: bool) -> String {
        match self.days() - today.days() {
            -1 => if turkish { "dün" } else { "yesterday" }.into(),
            0 => if turkish { "bugün" } else { "today" }.into(),
            1 => if turkish { "yarın" } else { "tomorrow" }.into(),
            2..=6 => day_name(self.weekday(), turkish).into(),
            // Next January is still plain "12 Oca" in December; only a date that could be mistaken gets its year.
            n if self.year() == today.year() || (0..=183).contains(&n) => self.short(turkish),
            _ => if turkish { format!("{} {}", self.short(true), self.year()) } else { format!("{}, {}", self.short(false), self.year()) },
        }
    }
}

/// A date with a time of day, as a clock on the wall shows it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct LocalTime { pub date: Date, second: u32 }

impl LocalTime {
    /// Hours and minutes beyond the end of the day stop at its last minute.
    pub fn new(date: Date, hour: u32, minute: u32) -> LocalTime {
        LocalTime { date, second: (hour.min(48) * 3600 + minute.min(1440) * 60).min(86_340) }
    }
    pub fn with_second(self, second: u32) -> LocalTime { LocalTime { second: self.second / 60 * 60 + second.min(59), ..self } }
    /// Seconds since 1 January 1970, 00:00 on the same clock.
    pub fn seconds(self) -> i64 { self.date.days() * DAY + self.second as i64 }
    pub fn from_seconds(s: i64) -> LocalTime {
        let date = Date::from_days(s.div_euclid(DAY));
        let second = if date.days() == s.div_euclid(DAY) { s.rem_euclid(DAY) as u32 } else { 0 };
        LocalTime { date, second }
    }
    pub fn plus(self, seconds: i64) -> LocalTime { LocalTime::from_seconds(self.seconds().saturating_add(seconds)) }
    pub fn midnight(self) -> LocalTime { LocalTime { second: 0, ..self } }
    pub fn hour(self) -> u32 { self.second / 3600 }
    pub fn minute(self) -> u32 { self.second / 60 % 60 }
    pub fn second(self) -> u32 { self.second % 60 }

    /// "2026-12-26T15:00", with seconds only if there are any.
    pub fn iso(self) -> String {
        let tail = if self.second() > 0 { format!(":{:02}", self.second()) } else { String::new() };
        format!("{}T{:02}:{:02}{tail}", self.date.iso(), self.hour(), self.minute())
    }
    /// Reads `iso` back; a date alone is its midnight.
    pub fn parse(s: &str) -> Option<LocalTime> {
        let s = s.trim();
        let date = Date::parse(s.get(..10)?)?;
        let Some(rest) = s.get(10..).filter(|r| !r.is_empty()) else { return Some(LocalTime::new(date, 0, 0)) };
        let mut parts = rest.strip_prefix(['T', ' '])?.trim_end_matches('Z').split(':');
        let mut next = |max: u32| parts.next()?.split('.').next()?.parse::<u32>().ok().filter(|n| *n < max);
        let (h, m) = (next(24)?, next(60)?);
        Some(LocalTime::new(date, h, m).with_second(next(60).unwrap_or(0)))
    }

    /// "15:00", or "3:00 PM" if the clock counts to twelve.
    pub fn clock(self, hours24: bool) -> String {
        if hours24 { return format!("{:02}:{:02}", self.hour(), self.minute()); }
        format!("{}:{:02} {}", (self.hour() + 11) % 12 + 1, self.minute(), if self.hour() < 12 { "AM" } else { "PM" })
    }
    /// How far it is from `now`: "5 dk sonra", "in 5 min", "2 sa 10 dk önce", "yarın", "in 3 days".
    pub fn from_now(self, now: LocalTime, turkish: bool) -> String {
        let s = self.seconds() - now.seconds();
        let (ahead, days) = (s >= 0, self.date.days() - now.date.days());
        if s.abs() < 30 { return if turkish { "şimdi" } else { "now" }.into(); }
        if s.abs() >= 12 * 3600 && days != 0 {
            return match (days.abs(), turkish) {
                (1, _) => self.date.near(now.date, turkish),
                (n, true) => format!("{n} gün {}", if ahead { "sonra" } else { "önce" }),
                (n, false) => if ahead { format!("in {n} days") } else { format!("{n} days ago") },
            };
        }
        // A meeting in 4 minutes and 40 seconds is "in 5 min"; one that began 40 seconds ago began "1 min ago".
        let text = length((s.abs() + 59) / 60 * 60, turkish);
        match (turkish, ahead) {
            (true, true) => format!("{text} sonra"), (true, false) => format!("{text} önce"),
            (false, true) => format!("in {text}"), (false, false) => format!("{text} ago"),
        }
    }
}

/// "1 sa 30 dk", "1 h 30 min", "45 sn": at most two parts, the smaller one cut, not rounded.
pub fn length(seconds: i64, turkish: bool) -> String {
    let s = seconds.max(0);
    let names = if turkish { ["gün", "sa", "dk", "sn"] } else { ["d", "h", "min", "s"] };
    let parts = [s / DAY, s / 3600 % 24, s / 60 % 60, s % 60];
    let first = parts.iter().position(|n| *n > 0).unwrap_or(3);
    let mut out = format!("{} {}", parts[first], names[first]);
    if first < 3 && parts[first + 1] > 0 { out += &format!(" {} {}", parts[first + 1], names[first + 1]); }
    out
}

/// A running clock: "4:05", "1:04:05".
pub fn countdown(seconds: i64) -> String {
    let s = seconds.max(0);
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

impl Serialize for Date { fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> { s.serialize_str(&self.iso()) } }
impl Serialize for LocalTime { fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> { s.serialize_str(&self.iso()) } }
impl<'de> Deserialize<'de> for Date {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Date, D::Error> {
        Date::parse(&String::deserialize(d)?).ok_or_else(|| D::Error::custom("not a date"))
    }
}
impl<'de> Deserialize<'de> for LocalTime {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<LocalTime, D::Error> {
        LocalTime::parse(&String::deserialize(d)?).ok_or_else(|| D::Error::custom("not a time"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Date { Date::parse(s).unwrap() }
    fn t(s: &str) -> LocalTime { LocalTime::parse(s).unwrap() }

    #[test]
    fn days_and_dates_agree_over_all_years() {
        assert_eq!(d("1970-01-01").days(), 0);
        assert_eq!((d("0001-01-01").days(), d("9999-12-31").days()), (FIRST as i64, LAST as i64));
        let (mut y, mut m, mut day) = (1, 1, 1);
        for n in FIRST..=LAST {
            let date = Date(n);
            assert_eq!(date.ymd(), (y, m, day));
            if n % 7 == 0 { assert_eq!(Date::new(y, m, day), Some(date)); }
            day += 1;
            if day > month_len(y, m) { day = 1; m += 1; }
            if m > 12 { m = 1; y += 1; }
        }
    }

    #[test]
    fn weekdays_and_weeks() {
        assert_eq!(d("2026-12-26").weekday(), 5);
        assert_eq!(d("2000-02-29").weekday(), 1);
        for (date, week) in [("2026-12-26", (2026, 52)), ("2027-01-01", (2026, 53)), ("2024-12-30", (2025, 1)), ("2021-01-03", (2020, 53)), ("2026-01-01", (2026, 1))] {
            assert_eq!(d(date).week(), week, "{date}");
        }
        assert_eq!(d("2027-01-31").plus_months(1), d("2027-02-28"));
        assert_eq!(d("2026-12-26").plus_months(-12), d("2025-12-26"));
        assert_eq!(d("2026-12-26").first_of_month(), d("2026-12-01"));
    }

    #[test]
    fn stays_inside_the_calendar() {
        assert_eq!(Date::new(2026, 2, 29), None);
        assert_eq!(Date::new(2026, 13, 1), None);
        assert_eq!(Date::from_days(i64::MAX).iso(), "9999-12-31");
        assert_eq!(Date::from_days(i64::MIN).plus_months(i64::MIN).year(), 1);
        assert_eq!(LocalTime::from_seconds(i64::MIN).plus(i64::MIN).iso(), "0001-01-01T00:00");
        assert_eq!(LocalTime::new(d("2026-12-26"), u32::MAX, u32::MAX).iso(), "2026-12-26T23:59");
        for bad in ["", "2026", "2026-1-2", "2026-12-26x", "26.12.2026", "2026-12-26T25:00", "ğğğğğğ", "2026-12-26-01"] { assert_eq!(LocalTime::parse(bad), None, "{bad}"); }
        assert_eq!(t("2026-12-26T15:30:05").iso(), "2026-12-26T15:30:05");
    }

    #[test]
    fn said_in_both_languages() {
        let day = d("2026-12-26");
        assert_eq!((day.words(true), day.words(false)), ("26 Aralık Cumartesi".into(), "Saturday, December 26".into()));
        assert_eq!((day.words_year(true), day.words_year(false)), ("26 Aralık 2026 Cumartesi".into(), "Saturday, December 26, 2026".into()));
        assert_eq!((day.short(true), day.short(false)), ("26 Ara".into(), "Dec 26".into()));
        let shorts: Vec<&str> = (1..=12).map(|m| month_short(m, true)).collect();
        assert_eq!(shorts, ["Oca", "Şub", "Mar", "Nis", "May", "Haz", "Tem", "Ağu", "Eyl", "Eki", "Kas", "Ara"]);
        for (date, tr, en) in [("2026-12-27", "yarın", "tomorrow"), ("2026-12-25", "dün", "yesterday"), ("2026-12-31", "Perşembe", "Thursday"),
            ("2027-01-12", "12 Oca", "Jan 12"), ("2028-01-12", "12 Oca 2028", "Jan 12, 2028"), ("2025-12-20", "20 Ara 2025", "Dec 20, 2025")] {
            assert_eq!((d(date).near(day, true).as_str(), d(date).near(day, false).as_str()), (tr, en));
        }
        assert_eq!((t("2026-12-26T00:05").clock(false), t("2026-12-26T15:00").clock(false), t("2026-12-26T09:00").clock(true)), ("12:05 AM".into(), "3:00 PM".into(), "09:00".into()));
    }

    #[test]
    fn distances() {
        let now = t("2026-12-26T21:00");
        for (at, tr, en) in [("2026-12-26T21:05", "5 dk sonra", "in 5 min"), ("2026-12-26T21:04:20", "5 dk sonra", "in 5 min"), ("2026-12-26T23:10", "2 sa 10 dk sonra", "in 2 h 10 min"),
            ("2026-12-26T21:00:10", "şimdi", "now"), ("2026-12-26T20:55", "5 dk önce", "5 min ago"), ("2026-12-27T15:00", "yarın", "tomorrow"),
            ("2026-12-27T01:00", "4 sa sonra", "in 4 h"), ("2026-12-29T10:00", "3 gün sonra", "in 3 days"), ("2026-12-20T10:00", "6 gün önce", "6 days ago")] {
            assert_eq!((t(at).from_now(now, true).as_str(), t(at).from_now(now, false).as_str()), (tr, en), "{at}");
        }
        assert_eq!((length(5400, true), length(45, false), length(90_061, true)), ("1 sa 30 dk".into(), "45 s".into(), "1 gün 1 sa".into()));
        assert_eq!((countdown(245), countdown(3845), countdown(-5)), ("4:05".into(), "1:04:05".into(), "0:00".into()));
    }
}
