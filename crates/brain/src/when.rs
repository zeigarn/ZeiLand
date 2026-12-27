// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Dates, times and lengths of time the way people type them, in Turkish and in English, with or without the marks:
//! "yarın 15:00 dişçi", "dentist at 3 pm tomorrow", "timer 1h 30".

use crate::lex::{Token, cut, head};
pub use crate::civil::*;
use std::time::Duration;

/// What was understood of one typed line.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Entry {
    /// The line without the parts that became a date, a length or a place.
    pub title: String,
    /// Midnight of the day if `all_day`.
    pub start: Option<LocalTime>,
    pub all_day: bool,
    pub minutes: Option<u32>,
    pub place: Option<String>,
    /// The line without its date and time only. A task has neither a place nor a length: in its name both stay as they were typed.
    pub whole: String,
    /// "in 5 minutes": a time counted from now.
    pub soon: bool,
}

impl Entry {
    /// Something to do rather than something that takes its time. "Turn off the oven in 5 minutes" is to be said then, not before.
    pub fn is_task(&self) -> bool { self.start.is_none() || self.minutes.is_none() && (self.all_day || self.soon && self.place.is_none()) }
    pub fn name(&self) -> &str { if self.is_task() { &self.whole } else { &self.title } }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Part { Morning, Noon, Afternoon, Evening, Night, Midnight }

#[derive(Clone, Copy, PartialEq, Debug)]
enum Day { On(Date), Days(Date, u32), Weekday(u32), Moment(LocalTime) }

/// Turkish endings of a number: "9'da" at, "9'dan" from, "9'a" to, "9'u" past.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Case { None, At, From, To, Past }

#[derive(Clone, Copy, Debug)]
struct Clock { hour: u32, minute: u32, exact: bool, sure: bool, case: Case }

/// A length: whole months and days are counted on the calendar, the rest in seconds.
#[derive(Clone, Copy, Default, Debug)]
struct Span { months: i64, days: i64, seconds: i64 }

const WEEKDAYS: [&[&str]; 7] = [
    &["pazartesi", "monday", "mon", "pzt"], &["sali", "tuesday", "tue", "tues"], &["carsamba", "wednesday", "weds", "crs"],
    &["persembe", "thursday", "thu", "thur", "thurs", "prs"], &["cuma", "friday", "fri"], &["cumartesi", "saturday", "cmt"], &["pazar", "sunday"],
];
/// Short names that are words of their own ("sat" is "sell", "sun" is "offer"); these need a date or time beside them.
const SHY_DAYS: [(&str, u32); 6] = [("sal", 1), ("wed", 2), ("car", 2), ("cum", 4), ("sat", 5), ("sun", 6)];
const MONTHS_TR: [&str; 12] = ["ocak", "subat", "mart", "nisan", "mayis", "haziran", "temmuz", "agustos", "eylul", "ekim", "kasim", "aralik"];
const MONTHS_EN: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
const AFTER_AMOUNT: [&str; 24] = ["tl", "lira", "try", "euro", "eur", "usd", "dolar", "dollars", "kurus", "kg", "kilo", "gr", "gram", "km", "m", "cm", "mm", "lt", "litre", "gb", "mb", "tane", "adet", "kisi"];

struct Reader<'a> { src: &'a str, t: Vec<Token<'a>>, used: Vec<bool>, now: LocalTime, turkish: bool }

impl<'a> Reader<'a> {
    fn new(src: &'a str, now: LocalTime, turkish: bool) -> Reader<'a> {
        let t = cut(src);
        Reader { src, used: vec![false; t.len()], t, now, turkish }
    }
    fn is(&self, i: usize, s: &str) -> bool { self.t.get(i).is_some_and(|t| t.is(s)) }
    fn any(&self, i: usize, list: &[&str]) -> bool { self.t.get(i).is_some_and(|t| t.any(list)) }
    fn glued(&self, i: usize) -> bool { self.t.get(i).is_some_and(|t| t.glued) }
    fn glued_sign(&self, i: usize, signs: &[&str]) -> bool { self.any(i, signs) && self.glued(i) }
    /// A word can begin here: not in the middle of "B12" or "1.2.3".
    fn begins(&self, i: usize) -> bool { !self.glued(i) || i == 0 || self.any(i - 1, &["(", "[", ",", ";", "\"", "@"]) && !self.t[i - 1].glued || self.any(i - 1, &["(", "[", ";", "\""]) }
    /// A word can end before `j`.
    fn ends(&self, j: usize) -> bool {
        !self.glued(j) || self.any(j, &[",", ".", ";", "!", "?", ")", "]", "\"", ":"]) && !self.glued(j + 1)
    }
    /// The same for a clock, which may go on as "14:00-15:30"; whoever asked looks at what follows.
    fn stops(&self, j: usize) -> bool { self.ends(j) || self.glued_sign(j, &["-"]) && self.t.get(j + 1).is_some_and(|t| t.glued && t.digits()) }
    fn use_up(&mut self, a: usize, b: usize) { self.used[a..b].fill(true); }
    fn free(&self, a: usize, b: usize) -> bool { b <= self.used.len() && !self.used[a..b].contains(&true) }

    /// "'da", "da" or nothing behind a number or a name; the length and the case.
    fn case(&self, i: usize) -> (usize, Case) {
        let (at, quoted) = if self.glued_sign(i, &["'"]) { (i + 1, 1) } else { (i, 0) };
        let Some(t) = self.t.get(at).filter(|t| t.word() && t.glued) else { return (0, Case::None) };
        let case = match t.text.as_str() {
            "de" | "da" | "te" | "ta" => Case::At, "den" | "dan" | "ten" | "tan" => Case::From,
            "e" | "a" | "ye" | "ya" => Case::To, "i" | "u" | "yi" | "yu" => Case::Past, _ => return (0, Case::None),
        };
        (quoted + 1, case)
    }

    // ---- numbers and lengths ----

    /// A number of things: "5", "1,5", "on beş", "bir buçuk", "half an". 1 as language is Turkish, 2 English, 0 either.
    fn amount(&self, i: usize) -> Option<(usize, f64, u8)> {
        let t = self.t.get(i)?;
        let half = |j: usize, n: f64, lang: u8| if self.is(j, "bucuk") { (j + 1, n + 0.5, 1) } else if self.is(j, "and") && self.is(j + 1, "a") && self.is(j + 2, "half") { (j + 3, n + 0.5, 2) } else { (j, n, lang) };
        if t.digits() {
            if t.raw.len() > 6 { return None; }
            if self.glued_sign(i + 1, &[".", ","]) && self.glued(i + 2) && self.t[i + 2].digits() && self.t[i + 2].raw.len() <= 3 {
                return Some((i + 3, format!("{}.{}", t.raw, self.t[i + 2].raw).parse().ok()?, 0));
            }
            return Some(half(i + 1, t.raw.parse().ok()?, 0));
        }
        if t.is("half") { return Some((i + 1 + self.any(i + 1, &["a", "an"]) as usize, 0.5, 2)); }
        if t.is("quarter") { return Some((i + 1 + self.is(i + 1, "of") as usize + self.any(i + 1 + self.is(i + 1, "of") as usize, &["a", "an"]) as usize, 0.25, 2)); }
        match t.text.as_str() { "yarim" => return Some((i + 1, 0.5, 1)), "ceyrek" => return Some((i + 1, 0.25, 1)), _ => {} }
        if let Some(n) = english_number(&t.text) {
            if n >= 20 && let Some(one) = self.t.get(i + 1 + self.glued_sign(i + 1, &["-"]) as usize).and_then(|t| english_number(&t.text)).filter(|o| (1..10).contains(o)) {
                return Some(half(i + 2 + self.glued_sign(i + 1, &["-"]) as usize, (n + one) as f64, 2));
            }
            return Some(half(i + 1, n as f64, 2));
        }
        let n = turkish_number(&t.text)?;
        if n >= 10 && n % 10 == 0 && let Some(one) = self.t.get(i + 1).and_then(|t| turkish_number(&t.text)).filter(|o| *o < 10) {
            return Some(half(i + 2, (n + one) as f64, 1));
        }
        Some(half(i + 1, n as f64, 1))
    }

    /// "1 saat 30 dk", "2 weeks", "1h30m"; true if it was "a 2-hour one" ("2 saatlik").
    /// `short` lets a lone "m", "h" or "s" stand away from its number.
    fn span(&self, i: usize, short: bool) -> Option<(usize, Span, bool)> {
        let (mut j, mut out, mut last, mut found, mut long) = (i, Span::default(), u32::MAX, None, false);
        while let Some((e, n, lang)) = self.amount(if found.is_some() && self.any(j, &["ve", "and"]) { j + 1 } else { j }) {
            let e = e + self.glued_sign(e, &["-"]) as usize;
            let Some(word) = self.t.get(e).filter(|t| t.word()) else {
                // "1h 30": the bare rest is counted in the next smaller unit.
                if last == 3600 && short && n < 60.0 && n.fract() == 0.0 && self.t[j].digits() && self.ends(e) { out.seconds += n as i64 * 60; found = Some(e); }
                if last == 60 && short && n < 60.0 && n.fract() == 0.0 && self.t[j].digits() && self.ends(e) { out.seconds += n as i64; found = Some(e); }
                break;
            };
            let Some((size, unit_lang, lik)) = time_unit(&word.text) else { break };
            if lang * unit_lang == 2 || size >= last || (word.text.len() == 1 && !word.glued && !short) { break; }
            let whole = n.fract() == 0.0;
            match size {
                YEAR if whole => out.months += n as i64 * 12,
                MONTH if whole => out.months += n as i64,
                604_800 if whole => out.days += n as i64 * 7,
                86_400 if whole => out.days += n as i64,
                s if s <= 604_800 => out.seconds += (n * s as f64).round() as i64,
                _ => break,
            }
            (last, j, long) = (size, e + 1, lik);
            // "an hour and a half", "2 hours and a half"
            if self.is(j, "and") && self.is(j + 1, "a") && self.is(j + 2, "half") && size <= 3600 { out.seconds += size as i64 / 2; j += 3; }
            found = Some(j);
            if lik { break; }
        }
        let end = found?;
        self.ends(end).then_some((end, out, long))
    }

    // ---- days ----

    fn weekday(&self, i: usize) -> Option<(usize, u32)> {
        let t = self.t.get(i)?;
        for (n, names) in WEEKDAYS.iter().enumerate() {
            let turkish = names[0];
            let ending = t.text.strip_prefix(turkish).filter(|e| matches!(*e, "ya" | "ye" | "yi" | "den" | "dan"));
            // "pazara", "pazarda" are the market more often than the day.
            if names.contains(&t.text.as_str()) || ending.is_some() && n != 6 {
                let mut j = i + 1;
                if self.glued_sign(j, &["'"]) { j += self.case(j).0; }
                if self.any(j, &["gunu", "gunune", "gun"]) { j += 1; }
                return Some((j, n as u32));
            }
        }
        let &(_, n) = SHY_DAYS.iter().find(|(s, _)| t.is(s))?;
        let before = i > 0 && self.any(i - 1, &["on", "next", "this", "coming", "by", "haftaya", "gelecek", "onumuzdeki"]);
        let j = i + 1 + self.is(i + 1, ",") as usize;
        let after = self.clock(j).is_some_and(|(e, c)| c.sure && self.ends(e)) || self.is(j, "at") && self.clock(j + 1).is_some() || self.month_day(j).is_some();
        (before || after).then_some((i + 1, n))
    }

    fn month(&self, i: usize) -> Option<(usize, u32)> {
        let t = self.t.get(i).filter(|t| t.word())?;
        let w = t.text.as_str();
        for n in 0..12 {
            let (tr, en) = (MONTHS_TR[n], MONTHS_EN[n]);
            let ending = w.strip_prefix(tr).or_else(|| w.strip_prefix(match n { 0 => "ocag", 11 => "aralig", _ => "\0" }));
            if ending.is_some_and(|e| matches!(e, "" | "ta" | "te" | "da" | "de" | "a" | "e" | "i" | "u" | "tan" | "ten" | "dan" | "den")) {
                return Some((i + 1 + if self.glued_sign(i + 1, &["'"]) { self.case(i + 1).0 } else { 0 }, n as u32 + 1));
            }
            let short_en = w == &en[..3] || (n == 8 && w == "sept");
            // Left out: "mar", "may", "kas", "ara", which are other words in the other language or in the same one.
            let short_tr = w.len() == 3 && w == &tr[..3] && !matches!(n, 2 | 4 | 10 | 11);
            if w == en || short_en || short_tr { return Some((i + 1 + (self.is(i + 1, ".") && self.glued(i + 1)) as usize, n as u32 + 1)); }
        }
        None
    }

    fn year(&self, i: usize) -> Option<(usize, i32)> {
        let j = i + self.is(i, ",") as usize;
        let t = self.t.get(j).filter(|t| t.digits() && t.raw.len() == 4)?;
        let y = t.small()? as i32;
        ((1900..2200).contains(&y) && self.ends(j + 1) && !self.any(j + 1, &AFTER_AMOUNT)).then_some((j + 1, y))
    }

    /// "15 ocak 2027", "January 15th", "15th of January".
    fn month_day(&self, i: usize) -> Option<(usize, Date)> {
        let ordinal = |j: usize| j + self.t.get(j).is_some_and(|t| t.glued && t.any(&["st", "nd", "rd", "th"])) as usize;
        let (mut j, m, d) = if let Some(d) = self.t.get(i)?.small() {
            let j = ordinal(i + 1);
            let j = j + self.is(j, "of") as usize + self.glued_sign(j, &["."]) as usize;
            let (e, m) = self.month(j)?;
            (e, m, d)
        } else {
            let (e, m) = self.month(i)?;
            // "ekim 15" is not how a date is written in Turkish; "Mart 3 kişi" is.
            if MONTHS_TR[m as usize - 1] == self.t[i].text { return None; }
            let d = self.t.get(e)?.small()?;
            (ordinal(e + 1), m, d)
        };
        let date = if let Some((e, y)) = self.year(j) { j = e; Date::new(y, m, d)? } else { self.upcoming(m, d)? };
        if self.any(j, &["gunu", "gunune", "tarihinde", "tarihine", "tarihli"]) { j += 1; }
        if let Some((e, w)) = self.weekday_name(j + self.is(j, ",") as usize) && w == date.weekday() { j = e; }
        self.ends(j).then_some((j, date))
    }
    /// Only full, certain names; `weekday` asks this module's other half for dates and must not go in circles.
    fn weekday_name(&self, i: usize) -> Option<(usize, u32)> {
        if SHY_DAYS.iter().any(|(s, _)| self.is(i, s)) { None } else { self.weekday(i) }
    }

    /// "15.01.2027", "15/1/27", "2027-01-15", "15/01"; "15.01" only if `dotted`, because it may be a time.
    fn numbers(&self, i: usize, dotted: bool) -> Option<(usize, Date)> {
        let (a, b) = (self.t.get(i)?.small()?, self.t.get(i + 2)?.small()?);
        let sep = self.t.get(i + 1).filter(|t| t.glued && t.any(&[".", "/", "-"]))?.text.as_str();
        if !self.glued(i + 2) { return None; }
        let (la, lb) = (self.t[i].raw.len(), self.t[i + 2].raw.len());
        // American order only with slashes, only in English, and never against the numbers themselves.
        let (d, m) = if b > 12 || (sep == "/" && !self.turkish && a <= 12) { (b, a) } else { (a, b) };
        if self.glued_sign(i + 3, &[sep]) && self.glued(i + 4) && let Some(c) = self.t.get(i + 4).and_then(Token::small) {
            let end = i + 5 + self.case(i + 5).0;
            if !self.ends(end) { return None; }
            if la == 4 && lb <= 2 { return Some((end, Date::new(a as i32, b, c)?)); }
            let year = match self.t[i + 4].raw.len() { 4 => c as i32, 2 => 2000 + c as i32, _ => return None };
            return Some((end, Date::new(year, m, d)?));
        }
        if la > 2 || lb > 2 || !self.ends(i + 3) || self.any(i + 3, &AFTER_AMOUNT) { return None; }
        let plain = match sep { "/" => !matches!((a, b), (1, 2) | (1, 3) | (2, 3) | (1, 4) | (3, 4) | (24, 7) | (7, 24)), "." => dotted && la == 2 && lb == 2 && b <= 12, _ => false };
        if !plain { return None; }
        self.upcoming(m, d).map(|x| (i + 3, x))
    }

    /// The next time that day comes; 29 February can be eight years away.
    fn upcoming(&self, month: u32, day: u32) -> Option<Date> {
        let today = self.now.date;
        (0..9).filter_map(|n| Date::new(today.year() + n, month, day)).find(|d| *d >= today)
    }

    /// "5-7 ocak", "June 5-7": the first day and how many there are.
    fn days(&self, i: usize) -> Option<(usize, Date, u32)> {
        let english = self.month(i).filter(|_| self.t[i].word());
        let a = english.map_or(i, |(e, _)| e);
        let (from, to) = (self.t.get(a)?.small()?, self.t.get(a + 2)?.small()?);
        if !self.is(a + 1, "-") || from >= to || to > 31 { return None; }
        let (e, last) = match english {
            Some((_, m)) => { let e = a + 3; if !self.ends(e) { return None; } match self.year(e) { Some((e, y)) => (e, Date::new(y, m, to)?), None => (e, self.upcoming(m, to)?) } }
            None => self.month_day(a + 2)?,
        };
        Some((e, last.plus(from as i64 - to as i64), to - from + 1))
    }

    fn day_of_month(&self, day: u32) -> Option<Date> {
        let first = self.now.date.first_of_month();
        (0..12).filter_map(|n| { let m = first.plus_months(n); Date::new(m.year(), m.month(), day) }).find(|d| *d >= self.now.date)
    }

    fn day(&self, i: usize) -> Option<(usize, Day, Option<Part>)> {
        let today = self.now.date;
        let on = |j: usize, days: i64| Some((j, Day::On(today.plus(days)), None));
        let t = self.t.get(i)?;
        // Words that lead to a date and go with it; "on" is also ten in Turkish: "on gün sonra".
        let ten = t.is("on") && self.span(i, false).is_some();
        if t.any(&["on", "by", "until", "till", "due", "the", "coming", "for"]) && !ten {
            if t.any(&["on", "the"]) && let Some(d) = self.t.get(i + 1).and_then(Token::small) && self.t.get(i + 2).is_some_and(|t| t.glued && t.any(&["st", "nd", "rd", "th"]))
                && self.ends(i + 3) && self.month(i + 3 + self.is(i + 3, "of") as usize).is_none() { return Some((i + 3, Day::On(self.day_of_month(d)?), None)); }
            let next = self.t.get(i + 1).filter(|t| t.word() || t.digits())?;
            if t.is("the") && !next.any(&["day", "weekend", "coming", "end"]) && !next.digits() { return None; }
            if t.is("for") && self.span(i + 1, false).is_some() { return None; }
            return self.day(i + 1);
        }
        if let Some((j, first, n)) = self.days(i) { return Some((j, Day::Days(first, n), None)); }
        if let Some((j, date)) = self.month_day(i).or_else(|| self.numbers(i, false)) { return Some((j, Day::On(date), None)); }

        // "in 2 hours", "3 gün sonra", "2 weeks from now"
        let ahead = t.any(&["in", "after"]) as usize;
        if let Some((e, span, lik)) = self.span(i + ahead, false) && !lik {
            let later = if self.any(e, &["sonra", "sonraya", "later", "icinde"]) { 1 } else if self.is(e, "from") && self.is(e + 1, "now") { 2 } else { 0 };
            if ahead + later > 0 && self.ends(e + later) {
                let j = e + later;
                let date = today.plus_months(span.months).plus(span.days);
                if span.seconds > 0 {
                    let mut from = self.now;
                    from.date = date;
                    return Some((j, Day::Moment(from.plus(span.seconds).with_second(0)), None));
                }
                if span.days > 0 && span.days % 7 == 0 && let Some((e, w)) = self.weekday_name(j) { return Some((e, Day::On(date.monday().plus(w as i64)), None)); }
                return Some((j, Day::On(date), None));
            }
        }
        let next_week = |w: u32| Day::On(today.monday().plus(7 + w as i64));
        let saturday = |j: usize, weeks: i64| Some((j, Day::On(if today.weekday() == 6 && weeks == 0 { today } else { today.monday().plus(5 + 7 * weeks) }), None));
        let two = |a: &str, b: &str| t.is(a) && self.is(i + 1, b);
        match t.text.as_str() {
            "bugun" | "bugune" => return on(i + 1 + self.is(i + 1, "icin") as usize, 0),
            "today" | "tod" => return on(i + 1, 0),
            "tonight" | "tonite" => return Some((i + 1, Day::On(today), Some(Part::Evening))),
            "yarindan" if self.is(i + 1, "sonra") => return on(i + 2 + self.any(i + 2, &["gun", "gune"]) as usize, 2),
            "yarin" | "yarina" | "yarindan" | "yarinki" => return on(i + 1 + self.is(i + 1, "icin") as usize, 1),
            "tomorrow" | "tmrw" | "tmr" | "tomorow" | "tommorow" | "tommorrow" => return on(i + 1, 1),
            "oburgun" => return on(i + 1, 2),
            "obur" | "obursu" if self.any(i + 1, &["gun", "gune"]) => return on(i + 2, 2),
            "day" if self.is(i + 1, "after") && self.is(i + 2, "tomorrow") => return on(i + 3, 2),
            "dun" | "yesterday" => return on(i + 1, -1),
            "haftasonu" | "weekend" => return saturday(i + 1, 0),
            _ => {}
        }
        let end_of = |j: usize, date: Date| Some((j + self.is(j, "kadar") as usize, Day::On(date.plus(-1)), None));
        if t.is("ay") && self.any(i + 1, &["sonu", "sonunda", "sonuna"]) { return end_of(i + 2, today.first_of_month().plus_months(1)); }
        if t.any(&["yil", "sene"]) && self.any(i + 1, &["sonu", "sonunda", "sonuna"]) { return end_of(i + 2, Date::new(today.year(), 1, 1)?.plus_months(12)); }
        if two("end", "of") {
            let j = i + 2 + self.any(i + 2, &["the", "this"]) as usize;
            if self.is(j, "month") { return end_of(j + 1, today.first_of_month().plus_months(1)); }
            if self.is(j, "year") { return end_of(j + 1, Date::new(today.year(), 1, 1)?.plus_months(12)); }
        }
        if two("hafta", "sonu") { return saturday(i + 2, 0); }
        if t.is("haftaya") {
            if self.any(i + 1, &["bugun", "today"]) { return on(i + 2, 7); }
            if self.is(i + 1, "hafta") && self.is(i + 2, "sonu") { return saturday(i + 3, 1); }
            if let Some((e, w)) = self.weekday(i + 1) { return Some((e, next_week(w), None)); }
            return on(i + 1, 7);
        }
        if t.any(&["bu", "this"]) {
            if let Some((_, p)) = self.part(i + 1) && !matches!(p, Part::Noon | Part::Midnight) { return on(i + 1, 0); }
            if self.is(i + 1, "weekend") { return saturday(i + 2, 0); }
            if self.is(i + 1, "hafta") && self.is(i + 2, "sonu") { return saturday(i + 3, 0); }
            let (e, w) = self.weekday(i + 1 + self.is(i + 1, "hafta") as usize)?;
            return Some((e, Day::Weekday(w), None));
        }
        if t.any(&["gelecek", "onumuzdeki", "next"]) {
            match self.t.get(i + 1)?.text.as_str() {
                "hafta" | "haftaya" | "week" => {
                    if self.is(i + 2, "sonu") { return saturday(i + 3, 1); }
                    let j = i + 2 + self.is(i + 2, "on") as usize;
                    if let Some((e, w)) = self.weekday(j) { return Some((e, next_week(w), None)); }
                    return on(i + 2, 7);
                }
                "weekend" => return saturday(i + 2, 1),
                "ay" | "ayin" if let Some(d) = self.t.get(i + 2).and_then(Token::small) => {
                    let q = i + 3 + self.glued_sign(i + 3, &["'"]) as usize;
                    if !self.t.get(q).is_some_and(|t| t.word() && t.glued) { return None; }
                    let m = today.first_of_month().plus_months(1);
                    return Some((q + 1, Day::On(Date::new(m.year(), m.month(), d)?), None));
                }
                "ay" | "month" => return Some((i + 2, Day::On(today.plus_months(1)), None)),
                "yil" | "sene" | "year" => return Some((i + 2, Day::On(today.plus_months(12)), None)),
                _ => {}
            }
            let (e, w) = self.weekday(i + 1)?;
            // "önümüzdeki" is the one that comes first, "next" and "gelecek" the one in the week after this.
            return Some((e, if t.is("onumuzdeki") { Day::Weekday(w) } else { next_week(w) }, None));
        }
        if t.is("ayin") && let Some(d) = self.t.get(i + 1).and_then(Token::small) {
            let q = self.glued_sign(i + 2, &["'"]) as usize;
            let word = self.t.get(i + 2 + q).is_some_and(|t| t.word() && t.glued) as usize;
            return Some((i + 2 + if word > 0 { q + 1 } else { 0 }, Day::On(self.day_of_month(d)?), None));
        }
        if let Some(d) = t.small() && self.glued_sign(i + 1, &["'"]) && self.glued(i + 2) && self.any(i + 2, &["inde", "sinde", "unde", "unda", "sinda", "ine", "sine", "une", "una", "sina"]) {
            return Some((i + 3, Day::On(self.day_of_month(d)?), None));
        }
        let (e, w) = self.weekday(i)?;
        let c = e + self.is(e, ",") as usize;
        if let Some((j, date)) = self.month_day(c).or_else(|| self.numbers(c, false)) { return Some((j, Day::On(date), None)); }
        if self.is(e, "next") && self.is(e + 1, "week") { return Some((e + 2, next_week(w), None)); }
        Some((e, Day::Weekday(w), None))
    }

    // ---- times ----

    fn part(&self, i: usize) -> Option<(usize, Part)> {
        let mut j = i;
        if self.is(j, "in") && self.is(j + 1, "the") { j += 2; } else if self.any(j, &["at", "around"]) && self.any(j + 1, &["night", "noon", "midnight", "midday"]) { j += 1; }
        let part = match self.t.get(j)?.text.as_str() {
            "sabah" | "sabahi" | "sabahleyin" | "sabaha" | "morning" => Part::Morning,
            "ogleden" if self.is(j + 1, "sonra") => return Some((j + 2, Part::Afternoon)),
            "ogleden" if self.is(j + 1, "once") => return Some((j + 2, Part::Morning)),
            "ogle" | "oglen" | "ogleyin" | "oglene" | "oglende" | "noon" | "midday" => Part::Noon,
            "afternoon" | "ikindi" => Part::Afternoon,
            "aksam" if self.any(j + 1, &["ustu", "uzeri"]) => return Some((j + 2, Part::Evening)),
            "aksam" | "aksami" | "aksama" | "aksamleyin" | "aksamustu" | "evening" => Part::Evening,
            "gece" if self.any(j + 1, &["yarisi", "yarisinda", "yarisina"]) => return Some((j + 2, Part::Midnight)),
            "gece" | "gecesi" | "geceye" | "geceleyin" | "night" => Part::Night,
            "midnight" => Part::Midnight,
            _ => return None,
        };
        Some((j + 1, part))
    }

    fn clock(&self, i: usize) -> Option<(usize, Clock)> {
        let t = self.t.get(i)?;
        let past = |j: usize| if self.is(j, "past") { Some(1) } else if self.is(j, "to") { Some(-1) } else { None };
        // "half past 9", "20 to 5"
        if let Some((e, n)) = if t.is("half") { Some((i + 1, 30)) } else if t.is("quarter") { Some((i + 1, 15)) } else { t.small().filter(|n| *n < 60).map(|n| (i + 1, n as i32)) }
            && let Some(way) = past(e) && !(t.is("half") && way < 0) && let Some(h) = self.t.get(e + 1).and_then(|t| t.small().or_else(|| english_number(&t.text))).filter(|h| (1..=12).contains(h)) {
            let m = h as i32 * 60 + way * n;
            let (j, pm) = self.half_day(e + 2);
            if t.word() || pm.is_some() {
                let mut c = Clock { hour: m as u32 / 60, minute: m as u32 % 60, exact: false, sure: true, case: Case::None };
                if let Some(pm) = pm { c.hour = c.hour % 12 + if pm { 12 } else { 0 }; c.exact = true; }
                return self.stops(j).then_some((j, c));
            }
        }
        // "saat 1530"
        if t.digits() && t.raw.len() == 4 && i > 0 && self.any(i - 1, &["saat", "at"]) && let Some(n) = t.small().filter(|n| n / 100 < 24 && n % 100 < 60) {
            let (len, case) = self.case(i + 1);
            return self.stops(i + 1 + len).then_some((i + 1 + len, Clock { hour: n / 100, minute: n % 100, exact: true, sure: true, case }));
        }
        let Some(hour) = t.small().filter(|h| *h <= 24 && t.raw.len() <= 2) else { return self.clock_words(i) };
        let mut c = Clock { hour, minute: 0, exact: hour > 12 || t.raw.len() == 2 && hour < 10, sure: false, case: Case::None };
        let mut j = i + 1;
        let minute = |j: usize| self.t.get(j).filter(|t| t.glued && t.raw.len() == 2).and_then(Token::small).filter(|m| *m < 60);
        if self.glued_sign(j, &[":"]) {
            c.minute = minute(j + 1)?;
            c.sure = true;
            j += 2;
            // Seconds are read and dropped.
            if self.glued_sign(j, &[":"]) { minute(j + 1)?; j += 2; }
        } else if self.glued_sign(j, &["."]) && let Some(m) = minute(j + 1) {
            if self.any(j + 2, &AFTER_AMOUNT) || self.glued_sign(j + 2, &[".", ",", "%"]) && self.glued(j + 3) { return None; }
            (c.minute, c.sure) = (m, t.raw.len() == 2 || i > 0 && (self.used[i - 1] || self.any(i - 1, &["saat", "at"])));
            j += 2;
        }
        // "yarın 15 30 toplantı": only beside a date or "saat", and only minutes people make dates with.
        if j == i + 1 && t.raw.len() == 2 && i > 0 && (self.used[i - 1] || self.any(i - 1, &["saat", "at"])) && self.ends(j + 1)
            && let Some(m) = self.t.get(j).filter(|t| !t.glued && t.raw.len() == 2).and_then(Token::small).filter(|m| *m < 60 && m % 5 == 0)
            && !self.t.get(j + 1).is_some_and(|t| t.any(&AFTER_AMOUNT) || time_unit(&t.text).is_some()) { (c.minute, c.sure) = (m, true); j += 1; }
        let (e, pm) = self.half_day(j);
        if let Some(pm) = pm {
            if hour > 12 || hour == 0 { return None; }
            c = Clock { hour: hour % 12 + if pm { 12 } else { 0 }, exact: true, sure: true, ..c };
            return self.stops(e).then_some((e, c));
        }
        if self.is(j, "o") && self.is(j + 1, "'") && self.is(j + 2, "clock") { c.sure = true; return Some((j + 3, c)); }
        if self.is(j, "oclock") { c.sure = true; return Some((j + 1, c)); }
        if c.minute == 0 && !self.glued(j) && self.any(j, &["bucuk", "bucukta", "bucuga", "bucuktan"]) {
            let w = &self.t[j].text;
            (c.minute, c.sure) = (30, w == "bucukta");
            c.case = match w.as_str() { "bucukta" => Case::At, "bucuga" => Case::To, "bucuktan" => Case::From, _ => Case::None };
            return self.stops(j + 1).then_some((j + 1, c));
        }
        let (n, mut case) = self.case(j);
        j += n;
        // "14:00 dan 16:00 ya kadar": the endings on their own.
        if n == 0 && c.sure && self.any(j, &["dan", "den", "tan", "ten"]) { (case, j) = (Case::From, j + 1); }
        if n == 0 && c.sure && self.any(j, &["a", "e", "ya", "ye"]) && self.is(j + 1, "kadar") { (case, j) = (Case::To, j + 1); }
        c.case = case;
        // "9'u 20 geçe", "10'a çeyrek kala"
        if matches!(case, Case::Past | Case::To) && c.minute == 0 && let Some((e, n, _)) = self.amount(j) {
            let m = if n == 0.25 { 15 } else { n as u32 };
            let after = case == Case::Past && self.any(e, &["gece", "geciyor"]);
            let before = case == Case::To && self.any(e, &["kala", "var"]);
            if m < 60 && (after || before) && hour > 0 {
                let total = if after { hour * 60 + m } else { hour * 60 - m };
                return Some((e + 1, Clock { hour: total / 60, minute: total % 60, sure: true, case: Case::At, ..c }));
            }
        }
        if case == Case::At { c.sure = true; }
        // "cuma 9 da": the ending apart from its number, but only the one that belongs to it.
        if case == Case::None && c.minute == 0 && !self.glued(j) && self.is(j, at_ending(hour)) && i > 0 && (self.used[i - 1] || self.any(i - 1, &["saat"])) { c.sure = true; j += 1; }
        self.stops(j).then_some((j, c))
    }

    /// "am", "p.m.", "pm"
    fn half_day(&self, i: usize) -> (usize, Option<bool>) {
        if self.any(i, &["am", "pm"]) { return (i + 1, Some(self.is(i, "pm"))); }
        if self.any(i, &["a", "p"]) && self.glued_sign(i + 1, &["."]) && self.is(i + 2, "m") && self.glued(i + 2) {
            return (i + 3 + self.glued_sign(i + 3, &["."]) as usize, Some(self.is(i, "p")));
        }
        (i, None)
    }

    /// Hours in words: "dokuzda", "on birde", and behind "at" or "saat" also "nine", "dokuz".
    fn clock_words(&self, i: usize) -> Option<(usize, Clock)> {
        let asked = i > 0 && self.any(i - 1, &["at", "saat", "around"]);
        let clock = |hour, sure| Clock { hour, minute: 0, exact: false, sure, case: if sure { Case::At } else { Case::None } };
        if asked && self.any(i, &["yarim", "yarimda"]) { return Some((i + 1, Clock { minute: 30, exact: true, ..clock(12, true) })); }
        let w = &self.t[i];
        if asked && let Some(h) = english_number(&w.text).filter(|h| (1..=12).contains(h) && !w.any(&["a", "an"])) {
            let (e, pm) = self.half_day(i + 1);
            if h == 1 && pm.is_none() && i + 1 < self.t.len() { return None; }
            let hour = pm.map_or(h, |pm| h % 12 + if pm { 12 } else { 0 });
            return Some((e, Clock { exact: pm.is_some(), ..clock(hour, false) }));
        }
        let (tens, last) = if w.is("on") && i + 1 < self.t.len() && self.hour_word(i + 1).is_some_and(|(h, _)| h < 3) { (10, i + 1) } else { (0, i) };
        let (h, at) = self.hour_word(last)?;
        let bucuk = !at && self.any(last + 1, &["bucuk", "bucukta"]);
        if !at && !asked && !self.is(last + 1, "bucukta") { return None; }
        let mut c = clock(h + tens, at);
        if bucuk { c.minute = 30; c.sure = self.is(last + 1, "bucukta"); }
        (h + tens <= 12 && self.ends(last + 1)).then_some((last + 1 + bucuk as usize, c))
    }
    fn hour_word(&self, i: usize) -> Option<(u32, bool)> {
        let w = &self.t.get(i)?.text;
        if let Some(n) = turkish_number(w).filter(|n| *n <= 12) { return Some((n, false)); }
        let n = ["de", "da", "te", "ta"].iter().find_map(|s| turkish_number(w.strip_suffix(s)?)).filter(|n| *n <= 12)?;
        // "onda" is "in it", "birde" often a misspelt "bir de".
        if n == 10 || n == 1 { return if i > 0 && self.any(i - 1, &["saat", "on", "aksam", "sabah"]) { Some((n, true)) } else { None }; }
        Some((n, true))
    }

    /// A time or a stretch of time with the words around it.
    fn time(&self, i: usize, known: Option<Part>) -> Option<(usize, Clock, Option<Clock>, Option<Part>)> {
        let (mut j, mut part, mut lead, mut range_only) = (i, None, false, false);
        if let Some((e, p)) = self.part(i) { (j, part) = (e, Some(p)); }
        if self.any(j, &["saat", "saati"]) {
            // "1 saat 10 dakika" is a length.
            if j > 0 && !self.used[j - 1] && self.t[j - 1].digits() { return None; }
            (lead, j) = (true, j + 1);
        } else if self.any(j, &["at", "@", "around"]) { (lead, j) = (true, j + 1); }
        else if self.any(j, &["from", "between", "by", "until", "till"]) { (range_only, j) = (true, j + 1); }
        if j > i && !lead && !range_only && part.is_none() { return None; }
        let (mut e, mut first) = self.clock(j)?;
        if self.t.get(e).is_some_and(|t| t.word() && time_unit(&t.text).is_some()) && !first.sure { return None; }
        let beside = i > 0 && self.used[i - 1];
        let fits = |p: Option<Part>| match p {
            Some(Part::Morning) => (5..=11).contains(&first.hour), Some(Part::Noon) => matches!(first.hour, 11 | 12 | 1 | 2), Some(Part::Afternoon) => (1..=6).contains(&first.hour),
            Some(Part::Evening) => (5..=11).contains(&first.hour) || first.hour > 16, Some(Part::Night) => matches!(first.hour, 1..=4 | 8..=12 | 20..=24), _ => false,
        };
        let mut second = None;
        let until = if self.any(e, &["-", "to", "until", "till", "ile"]) || self.is(e, "and") && self.any(i, &["between"]) { 1 } else if first.case == Case::From { 0 } else { usize::MAX };
        if until != usize::MAX && let Some((e2, c2)) = self.clock(e + until) {
            let both = first.sure || c2.sure || lead || range_only || beside;
            let cases = first.case != Case::From || c2.case == Case::To;
            if both && cases && !(self.any(e2, &AFTER_AMOUNT) && !c2.sure) {
                e = e2 + self.any(e2, &["kadar", "arasi", "arasinda"]) as usize;
                second = Some(c2);
                first.sure = true;
            }
        }
        if range_only && second.is_none() && !(first.sure && self.any(i, &["by", "until", "till"])) { return None; }
        if !(first.sure || lead || fits(part) || beside && fits(known)) { return None; }
        if part.is_none() && let Some((e2, p)) = self.part(e) && (self.any(e, &["in", "at"]) || p == Part::Midnight) { (e, part) = (e2, Some(p)); }
        // The ending may stand alone after a clock with minutes: "15:00 da".
        if self.any(e, &["de", "da", "te", "ta"]) && (first.minute > 0 || first.hour > 12) && first.case == Case::None && second.is_none() { e += 1; }
        if self.is(e, "kadar") && matches!(first.case, Case::To) { e += 1; }
        self.ends(e).then_some((e, first, second, part))
    }

    // ---- places and what is left ----

    fn place(&mut self) -> Option<String> {
        let n = self.t.len();
        let free = |r: &Reader, j: usize| j < n && !r.used[j] && (r.t[j].word() || r.t[j].digits());
        for i in 0..n {
            if self.used[i] { continue; }
            let sign = self.t[i].is("@") && self.begins(i) && !self.t[i].glued;
            if sign || (i > 0 && self.t[i].is("at") && !self.t[i].glued) {
                let mut j = i + 1;
                if !sign && self.any(j, &["home", "work", "school"]) { j += 1; } else if !sign && self.is(j, "the") && self.any(j + 1, &["office", "gym", "airport", "hospital", "clinic", "library", "school", "station", "hotel"]) { j += 2; }
                else { while free(self, j) && (sign || self.t[j].capital() || self.t[j].digits() && j > i + 1) || j > i + 1 && j + 1 < n && !self.used[j] && self.t[j].glued && self.glued(j + 1) { j += 1; } }
                if j == i + 1 { continue; }
                self.use_up(i, j);
                return Some(self.src[self.t[i + 1].start..self.t[j - 1].end].into());
            }
        }
        // "Kadıköy'de": only names carry the apostrophe.
        for i in 1..n.saturating_sub(1) {
            if self.used[i] || !self.glued_sign(i, &["'"]) || !self.t[i - 1].capital() || self.used[i - 1] { continue; }
            let (len, case) = self.case(i);
            if case != Case::At || !self.ends(i + len) { continue; }
            let mut a = i - 1;
            // The first word has a capital for being the first one.
            while a > 1 && self.t[a - 1].capital() && !self.used[a - 1] && !self.glued(a) { a -= 1; }
            let text = self.src[self.t[a].start..self.t[i - 1].end].to_string();
            self.use_up(a, i + len);
            return Some(text);
        }
        None
    }

    fn title(&self) -> String {
        let mut out = String::new();
        let mut i = 0;
        while i < self.t.len() {
            if self.used[i] { i += 1; continue; }
            let a = i;
            while i < self.t.len() && !self.used[i] { i += 1; }
            let piece = &self.src[self.t[a].start..self.t[i - 1].end];
            // Signs that held the pieces together have nothing to hold any more.
            let piece = if a > 0 { piece.trim_start_matches([',', ';', '-', '–', '—', ':', '.', '|', '\'', '’', ' ']) } else { piece };
            let piece = if i < self.t.len() { piece.trim_end_matches([',', ';', '-', '–', '—', ':', '|', ' ']) } else { piece };
            for word in piece.split_whitespace() { if !out.is_empty() { out.push(' '); } out += word; }
        }
        out.trim_end_matches([',', ';', '-', '–', '—', ':', '|', ' ']).trim_start_matches([',', ';', '-', '–', '—', ':', '|', ' ']).into()
    }
}

const MONTH: u32 = 2_592_000;
const YEAR: u32 = 31_536_000;

/// Seconds of the unit, its language (1 Turkish, 2 English, 0 both), and whether it says "lasting": "saatlik".
fn time_unit(w: &str) -> Option<(u32, u8, bool)> {
    let (base, lik) = match w.strip_suffix("lik").or_else(|| w.strip_suffix("luk")) { Some(b) if b.len() >= 2 => (b, true), _ => (w, false) };
    let (size, lang) = match base {
        "sn" | "saniye" => (1, 1), "dk" | "dak" | "dakika" => (60, 1), "sa" | "saat" => (3600, 1), "gun" => (86_400, 1), "hafta" => (604_800, 1), "ay" => (MONTH, 1), "yil" | "sene" => (YEAR, 1),
        "s" => (1, 0), "m" => (60, 0), "h" => (3600, 0),
        "sec" | "secs" | "second" | "seconds" => (1, 2), "min" | "mins" | "minute" | "minutes" => (60, 2), "hr" | "hrs" | "hour" | "hours" => (3600, 2),
        "day" | "days" => (86_400, 2), "week" | "weeks" | "wk" | "wks" => (604_800, 2), "month" | "months" => (MONTH, 2), "year" | "years" => (YEAR, 2),
        _ => return None,
    };
    if lik && lang != 1 { return None; }
    Some((size, lang, lik))
}

fn turkish_number(w: &str) -> Option<u32> {
    const ONES: [&str; 9] = ["bir", "iki", "uc", "dort", "bes", "alti", "yedi", "sekiz", "dokuz"];
    const TENS: [&str; 9] = ["on", "yirmi", "otuz", "kirk", "elli", "altmis", "yetmis", "seksen", "doksan"];
    if let Some(n) = ONES.iter().position(|o| *o == w) { return Some(n as u32 + 1); }
    let (t, rest) = TENS.iter().enumerate().find_map(|(n, t)| Some((n as u32 + 1, w.strip_prefix(t)?)))?;
    if rest.is_empty() { return Some(t * 10); }
    ONES.iter().position(|o| *o == rest).map(|n| t * 10 + n as u32 + 1)
}

fn english_number(w: &str) -> Option<u32> {
    const SMALL: [&str; 20] = ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen", "twenty"];
    if matches!(w, "a" | "an") { return Some(1); }
    if let Some(n) = SMALL.iter().position(|s| *s == w) { return Some(n as u32 + 1); }
    Some(match w { "thirty" => 30, "forty" => 40, "fifty" => 50, "sixty" => 60, "ninety" => 90, _ => return None })
}

/// The "at" that fits the sound of the number: "9 da", "3 te".
fn at_ending(hour: u32) -> &'static str {
    match hour { 0 | 10 | 6 | 9 | 16 | 19 => "da", 3..=5 | 13..=15 | 23 | 24 => "te", _ => "de" }
}

/// The hour on the 24 hour clock, the minute, and whether it belongs to the morning after.
fn settle(c: Clock, part: Option<Part>, today: bool) -> (u32, u32, bool) {
    let h = c.hour;
    if h == 24 { return (0, c.minute, true); }
    if c.exact { return (h, c.minute, false); }
    let night = today && matches!(part, Some(Part::Night)) && h <= 5;
    let hour = match part {
        Some(Part::Morning) => h,
        Some(Part::Noon) => if h < 5 { h + 12 } else { h },
        Some(Part::Afternoon) => h % 12 + 12,
        Some(Part::Evening | Part::Night | Part::Midnight) if h == 12 => return (0, c.minute, true),
        Some(Part::Night) if h <= 5 => h,
        Some(Part::Evening | Part::Night | Part::Midnight) => h + 12,
        // Nobody has the dentist at 3 in the night.
        None => if (1..=6).contains(&h) { h + 12 } else { h },
    };
    (hour, c.minute, night)
}

/// Reads one typed line. What is not a date, a length or a place stays in the title as it was typed; without a date or a
/// time `start` is None and the line is simply something to do.
pub fn quick_add(text: &str, now: LocalTime, turkish: bool) -> Entry {
    let text = head(text, 2000);
    let mut r = Reader::new(text, now, turkish);
    r.t.truncate(300);
    r.used.truncate(300);
    let (mut day, mut part, mut out) = (None, None, Entry::default());

    'day: for dotted in [false, true] {
        for i in 0..r.t.len() {
            // Days gone by are not something to plan.
            if !r.begins(i) || i > 0 && r.any(i - 1, &["gecen", "last", "gectigimiz"]) || (dotted && i > 0 && r.any(i - 1, &["saat", "at"])) { continue; }
            let found = if dotted { r.numbers(i, true).filter(|(e, _)| r.case(*e).1 == Case::None).map(|(e, d)| (e, Day::On(d), None)) } else { r.day(i) };
            let Some((e, d, p)) = found.filter(|(e, ..)| r.ends(*e)) else { continue };
            // Repeating dates are not made here: the first day is taken and the words stay for the reader.
            let repeating = i > 0 && r.any(i - 1, &["her", "every", "each"]);
            if !repeating { r.use_up(i, e); }
            let before = r.is(e, "once") && r.any(e - 1, &["tan", "ten", "dan", "den"]);
            let e = e + (!repeating && (before || r.is(e, "kadar"))) as usize;
            if !repeating { r.use_up(i, e); }
            (day, part) = (Some(d), p);
            // "yarın sabah", "Friday evening"; before the day too: "akşam yarın" is rare, "evening of" unknown.
            if part.is_none() && let Some((e2, p)) = r.part(e) && r.ends(e2) {
                part = Some(p);
                // "yarın akşam yemeği": the evening is said and the dinner keeps its name.
                let meal = r.t.get(e2).is_some_and(|t| ["yeme", "namaz", "ezan"].iter().any(|m| t.text.starts_with(m)));
                if !meal && !repeating { r.use_up(e, e2); }
            }
            break 'day;
        }
    }

    let mut clock = None;
    for i in 0..r.t.len() {
        if matches!(day, Some(Day::Moment(_))) { break; }
        if !r.begins(i) || r.used[i] { continue; }
        if let Some((e, first, second, p)) = r.time(i, part).filter(|(e, ..)| r.free(i, *e)) {
            r.use_up(i, e);
            (clock, part) = (Some((first, second)), p.or(part));
            break;
        }
    }
    // "at noon", "gece yarısı": a time in itself.
    if clock.is_none() && part.is_none() && !matches!(day, Some(Day::Moment(_))) {
        for i in 0..r.t.len() {
            let Some((e, p)) = r.part(i).filter(|(e, p)| matches!(p, Part::Noon | Part::Midnight) && r.begins(i) && r.ends(*e) && r.free(i, *e)) else { continue };
            if r.t.get(e).is_some_and(|t| t.text.starts_with("yeme") || t.any(&["arasi", "arasinda", "snack", "namazi"])) { continue; }
            r.use_up(i, e);
            part = Some(p);
            break;
        }
    }

    if day.is_some() && clock.is_none() {
        for i in 0..r.t.len().saturating_sub(1) {
            if r.any(i, &["butun", "tum", "all"]) && r.any(i + 1, &["gun", "day"]) && r.free(i, i + 2) && r.begins(i) && r.ends(i + 2) { r.use_up(i, i + 2); part = None; break; }
        }
    }

    let today = now.date;
    let is_today = matches!(day, None | Some(Day::On(_))) && !matches!(day, Some(Day::On(d)) if d != today);
    let time = clock.map(|(c, _)| settle(c, part, is_today)).or(part.map(|p| match p {
        Part::Morning => (9, 0, false), Part::Noon => (12, 0, false), Part::Afternoon => (14, 0, false), Part::Evening => (19, 0, false), Part::Night => (21, 0, false), Part::Midnight => (0, 0, true),
    }));
    // "At 2 in the night", said at half past midnight, is in an hour and a half.
    let time = time.map(|(h, m, next)| (h, m, next && !(is_today && LocalTime::new(today, h, m) > now)));
    let at = |date: Date, (h, m, next): (u32, u32, bool)| LocalTime::new(date.plus(next as i64), h, m);
    let coming = |w: u32| (w + 7 - today.weekday()) % 7;
    match (day, time) {
        (Some(Day::Moment(m)), _) => (out.start, out.soon) = (Some(m), true),
        (Some(Day::On(d)), Some(t)) => {
            let mut start = at(d, t);
            // "bugün 8'de" said at ten in the morning is eight in the evening.
            if d == today && start < now && t.0 < 12 && !t.2 && clock.is_some_and(|(c, _)| !c.exact) && part.is_none() { start = start.plus(12 * 3600); }
            out.start = Some(start);
        }
        (Some(Day::Weekday(w)), Some(t)) => {
            let start = at(today.plus(coming(w) as i64), t);
            out.start = Some(if start <= now { start.plus(7 * 86_400) } else { start });
        }
        (None, Some(t)) => { let start = at(today, t); out.start = Some(if start <= now { start.plus(86_400) } else { start }); }
        (Some(Day::Days(d, n)), _) => { out.start = Some(LocalTime::new(d, 0, 0)); (out.all_day, out.minutes) = (true, Some(n * 1440)); }
        (Some(Day::On(d)), None) => { out.start = Some(LocalTime::new(d, 0, 0)); out.all_day = true; }
        (Some(Day::Weekday(w)), None) => {
            let ahead = if coming(w) == 0 { 7 } else { coming(w) };
            out.start = Some(LocalTime::new(today.plus(ahead as i64), 0, 0));
            out.all_day = true;
        }
        (None, None) => {}
    }

    out.whole = r.title();
    // Several whole days have their length already.
    if out.minutes.is_some() {
    } else if let (Some((first, Some(second))), Some(start)) = (clock, out.start) {
        let minute = |c: Clock| (c.hour % 24 * 60 + c.minute) as i64;
        let (mut from, to) = ((start.hour() * 60 + start.minute()) as i64, minute(second));
        // "3-4 pm" is in the afternoon as a whole, "11-1 pm" is not.
        if second.exact && !first.exact && part.is_none() {
            let same = if (first.hour % 12 * 60 + first.minute) as i64 + 720 < to && to >= 720 { first.hour % 12 + 12 } else { first.hour };
            if same * 60 + first.minute != from as u32 && ((same * 60 + first.minute) as i64) < to {
                out.start = Some(LocalTime::new(start.date, same, first.minute));
                from = (same * 60 + first.minute) as i64;
            }
        }
        let mut length = (to - from).rem_euclid(1440);
        if !second.exact { length = (to - from).rem_euclid(720); }
        if length > 0 { out.minutes = Some(length as u32); }
    } else {
        for i in 0..r.t.len() {
            let lead = r.is(i, "for");
            if !r.begins(i) || r.used[i] { continue; }
            let Some((e, span, lik)) = r.span(i + lead as usize, false) else { continue };
            if !r.free(i, e) || r.any(e, &["once", "ago", "before", "var", "kala", "sonra", "later"]) || span.months > 0 { continue; }
            let during = r.any(e, &["boyunca", "suresince"]);
            let minutes = span.days * 1440 + span.seconds / 60;
            if !(1..=366 * 1440).contains(&minutes) || (span.days > 0 || minutes >= 1440) && !(lead || lik || during) { continue; }
            r.use_up(i, e + during as usize);
            out.minutes = Some(minutes as u32);
            break;
        }
    }
    out.place = r.place();
    out.title = r.title();
    out
}

/// The whole text as a length for a timer: "10 dk", "timer 1h 30", "90 saniye", "1,5 saat". None if anything is left over.
/// A bare number counts as minutes, and "5:00" as minutes and seconds, only if the text also says it is a timer.
pub fn timer(text: &str) -> Option<Duration> {
    if text.len() > 200 { return None; }
    let now = LocalTime::new(Date::from_days(0), 0, 0);
    let mut r = Reader::new(text, now, true);
    const NAMES: [&str; 14] = ["timer", "countdown", "zamanlayici", "zamanlayicisi", "sayac", "sayaci", "kronometre", "alarm", "geri", "sayim", "sayimi", "timeri", "taymir", "taymer"];
    const FRONT: [&str; 8] = ["set", "start", "create", "for", "of", "kur", "baslat", "in"];
    const BACK: [&str; 11] = ["kur", "baslat", "ayarla", "icin", "bir", "please", "lutfen", "from", "now", "sonra", "later"];
    let mut named = false;
    while let Some(t) = r.t.first() {
        let name = t.any(&NAMES);
        if !(name || t.any(&FRONT) || t.any(&["a", "an", "bir", ":"]) && (named || r.any(1, &NAMES))) { break; }
        if name && t.is("geri") && !r.any(1, &["sayim", "sayimi"]) { return None; }
        named |= name;
        r.t.remove(0);
        if let Some(t) = r.t.first_mut() { t.glued = false; }
    }
    while let Some(t) = r.t.last() {
        let name = t.any(&NAMES);
        if !(name || t.any(&BACK) || t.is(".")) { break; }
        named |= name;
        r.t.pop();
    }
    r.used.resize(r.t.len(), false);
    let n = r.t.len();
    let num = |i: usize| r.t.get(i).and_then(Token::small);
    let colon = |i: usize| r.glued_sign(i, &[":"]) && r.glued(i + 1) && r.t[i + 1].raw.len() == 2 && num(i + 1).is_some_and(|m| m < 60);
    let seconds = if named && n == 1 { num(0)? as i64 * 60 }
        else if named && n == 3 && colon(1) { num(0)? as i64 * 60 + num(2)? as i64 }
        else if named && n == 5 && colon(1) && colon(3) { num(0)? as i64 * 3600 + num(2)? as i64 * 60 + num(4)? as i64 }
        else {
            let (e, span, _) = r.span(0, true)?;
            if e != n || span.months > 0 || span.days > 0 { return None; }
            span.seconds
        };
    (1..360_000).contains(&seconds).then(|| Duration::from_secs(seconds as u64))
}

/// A line that is only a time, for fields that ask for one: "15:30", "3 pm", "akşam 8".
pub fn time_of_day(text: &str) -> Option<(u32, u32)> {
    let r = Reader::new(head(text, 100), LocalTime::new(Date::from_days(0), 0, 0), true);
    let (e, c, second, part) = r.time(0, None).or_else(|| r.clock(0).map(|(e, c)| (e, c, None, None)))?;
    if e != r.t.len() || second.is_some() { return None; }
    let (h, m, _) = settle(c, part, false);
    Some((h, m))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Saturday, 26 December 2026, 14:00.
    fn now() -> LocalTime { LocalTime::parse("2026-12-26T14:00").unwrap() }

    /// "title | start | minutes | place", with "-" for nothing.
    fn show(e: &Entry) -> String {
        let start = e.start.map_or("-".into(), |s| if e.all_day { s.date.iso() } else { s.iso() });
        format!("{} | {start} | {} | {}", e.title, e.minutes.map_or("-".into(), |m| m.to_string()), e.place.as_deref().unwrap_or("-"))
    }
    fn check(turkish: bool, list: &[(&str, &str)]) {
        let wrong: Vec<String> = list.iter().filter_map(|(text, want)| { let got = show(&quick_add(text, now(), turkish)); (got != *want).then(|| format!("{text}\n   got  {got}\n   want {want}")) }).collect();
        assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
    }

    #[test]
    fn turkish_lines() {
        check(true, &[
            ("yarın 15:00 dişçi", "dişçi | 2026-12-27T15:00 | - | -"),
            ("yarin 15.00 disci", "disci | 2026-12-27T15:00 | - | -"),
            ("YARIN 15:00 DİŞÇİ", "DİŞÇİ | 2026-12-27T15:00 | - | -"),
            ("dişçi yarın saat 3'te", "dişçi | 2026-12-27T15:00 | - | -"),
            ("cuma 9'da toplantı", "toplantı | 2027-01-01T09:00 | - | -"),
            ("cuma 9 da toplantı", "toplantı | 2027-01-01T09:00 | - | -"),
            ("cuma günü toplantı", "toplantı | 2027-01-01 | - | -"),
            ("3 gün sonra", " | 2026-12-29 | - | -"),
            ("3 gün sonra araba bakımı", "araba bakımı | 2026-12-29 | - | -"),
            ("on beş gün sonra kira", "kira | 2027-01-10 | - | -"),
            ("15 ocak doğum günü", "doğum günü | 2027-01-15 | - | -"),
            ("15 Ocak'ta doğum günü", "doğum günü | 2027-01-15 | - | -"),
            ("Ayşe'nin doğum günü 3 Mart", "Ayşe'nin doğum günü | 2027-03-03 | - | -"),
            ("haftaya salı", " | 2026-12-29 | - | -"),
            ("haftaya salı 10:30 veli toplantısı", "veli toplantısı | 2026-12-29T10:30 | - | -"),
            ("haftaya bugün maç", "maç | 2027-01-02 | - | -"),
            ("gelecek hafta çarşamba kargo", "kargo | 2026-12-30 | - | -"),
            ("yarın akşam 8'de maç", "maç | 2026-12-27T20:00 | - | -"),
            ("yarın akşam 8 maç", "maç | 2026-12-27T20:00 | - | -"),
            ("bu akşam sinema", "sinema | 2026-12-26T19:00 | - | -"),
            ("yarın akşam yemeği", "akşam yemeği | 2026-12-27T19:00 | - | -"),
            ("akşam yemeği yarın 20:30", "akşam yemeği | 2026-12-27T20:30 | - | -"),
            ("yarın sabah koşu", "koşu | 2026-12-27T09:00 | - | -"),
            ("pazartesi sabah 9 spor", "spor | 2026-12-28T09:00 | - | -"),
            ("yarın öğleden sonra kuaför", "kuaför | 2026-12-27T14:00 | - | -"),
            ("20 dk sonra çayı kapat", "çayı kapat | 2026-12-26T14:20 | - | -"),
            ("yarım saat sonra ara", "ara | 2026-12-26T14:30 | - | -"),
            ("1 saat 15 dakika sonra fırın", "fırın | 2026-12-26T15:15 | - | -"),
            ("bir buçuk saat sonra çamaşır", "çamaşır | 2026-12-26T15:30 | - | -"),
            ("2 hafta sonra kontrol", "kontrol | 2027-01-09 | - | -"),
            ("yarın 14:00-15:30 toplantı", "toplantı | 2026-12-27T14:00 | 90 | -"),
            ("yarın 9'dan 11'e kadar ders", "ders | 2026-12-27T09:00 | 120 | -"),
            ("yarın 15:00 toplantı 2 saat", "toplantı | 2026-12-27T15:00 | 120 | -"),
            ("yarın 15:00 45 dakikalık görüşme", "görüşme | 2026-12-27T15:00 | 45 | -"),
            ("yarın 15:00 toplantı 1 saat 10 dakika", "toplantı | 2026-12-27T15:00 | 70 | -"),
            ("yarın 15:00 Kadıköy'de dişçi", "dişçi | 2026-12-27T15:00 | - | Kadıköy"),
            ("Toplantı yarın 10:00 Zorlu Center'da", "Toplantı | 2026-12-27T10:00 | - | Zorlu Center"),
            ("pazar 13:00 kahvaltı @ Moda Sahil", "kahvaltı | 2026-12-27T13:00 | - | Moda Sahil"),
            ("15.01.2027 vize", "vize | 2027-01-15 | - | -"),
            ("15.01 vize", "vize | 2027-01-15 | - | -"),
            ("15/1 vize", "vize | 2027-01-15 | - | -"),
            ("ayın 5'inde fatura", "fatura | 2027-01-05 | - | -"),
            ("saat 9'u 20 geçe otobüs", "otobüs | 2026-12-27T09:20 | - | -"),
            ("yarın 10'a çeyrek kala servis", "servis | 2026-12-27T09:45 | - | -"),
            ("yarın 9 buçukta servis", "servis | 2026-12-27T09:30 | - | -"),
            ("yarın saat dokuzda servis", "servis | 2026-12-27T09:00 | - | -"),
            ("cumaya kadar ödev", "ödev | 2027-01-01 | - | -"),
            ("hafta sonu temizlik", "temizlik | 2026-12-26 | - | -"),
            ("öbür gün tatil", "tatil | 2026-12-28 | - | -"),
            ("yarın gece yarısı yayın", "yayın | 2026-12-28T00:00 | - | -"),
            ("bu gece 2'de maç", "maç | 2026-12-27T02:00 | - | -"),
            ("bugün 8'de ara", "ara | 2026-12-26T20:00 | - | -"),
            ("yarın 15 30 toplantı", "toplantı | 2026-12-27T15:30 | - | -"),
            ("yarın saat 1530 toplantı", "toplantı | 2026-12-27T15:30 | - | -"),
            ("yarın 10 20 kişi gelecek", "10 20 kişi gelecek | 2026-12-27 | - | -"),
            ("haftaya pazartesi 9.30 toplantı 45 dk", "toplantı | 2026-12-28T09:30 | 45 | -"),
            ("yarın 14:00 dan 16:00 ya kadar ders", "ders | 2026-12-27T14:00 | 120 | -"),
            ("3 Ocak'tan önce fatura öde", "fatura öde | 2027-01-03 | - | -"),
            ("yarın bütün gün eğitim", "eğitim | 2026-12-27 | - | -"),
            ("gelecek ayın 5'inde kontrol", "kontrol | 2027-01-05 | - | -"),
            ("5-7 ocak kayak", "kayak | 2027-01-05 | 4320 | -"),
            ("ay sonuna kadar rapor", "rapor | 2026-12-31 | - | -"),
            ("geçen cuma ne oldu", "geçen cuma ne oldu | - | - | -"),
            ("16:00 çay", "çay | 2026-12-26T16:00 | - | -"),
            ("9'da uyan", "uyan | 2026-12-27T09:00 | - | -"),
            ("her cuma 9'da toplantı", "her cuma toplantı | 2027-01-01T09:00 | - | -"),
            ("cumartesi 10:00 yüzme", "yüzme | 2027-01-02T10:00 | - | -"),
            ("cumartesi 18:00 yüzme", "yüzme | 2026-12-26T18:00 | - | -"),
        ]);
    }

    #[test]
    fn english_lines() {
        check(false, &[
            ("dentist at 3 pm tomorrow", "dentist | 2026-12-27T15:00 | - | -"),
            ("dentist tomorrow at 3pm", "dentist | 2026-12-27T15:00 | - | -"),
            ("Dentist tomorrow at 3", "Dentist | 2026-12-27T15:00 | - | -"),
            ("meeting on friday at 9:30 a.m.", "meeting | 2027-01-01T09:30 | - | -"),
            ("lunch with Bob on monday at noon", "lunch with Bob | 2026-12-28T12:00 | - | -"),
            ("next tuesday review", "review | 2026-12-29 | - | -"),
            ("in 3 days", " | 2026-12-29 | - | -"),
            ("call mum in 20 minutes", "call mum | 2026-12-26T14:20 | - | -"),
            ("call mum in half an hour", "call mum | 2026-12-26T14:30 | - | -"),
            ("in an hour and a half laundry", "laundry | 2026-12-26T15:30 | - | -"),
            ("2 weeks from now checkup", "checkup | 2027-01-09 | - | -"),
            ("january 15 birthday", "birthday | 2027-01-15 | - | -"),
            ("birthday Jan 15th", "birthday | 2027-01-15 | - | -"),
            ("15th of January birthday", "birthday | 2027-01-15 | - | -"),
            ("Friday, January 15, 2027 party", "party | 2027-01-15 | - | -"),
            ("rent on the 5th", "rent | 2027-01-05 | - | -"),
            ("1/15 taxes", "taxes | 2027-01-15 | - | -"),
            ("standup 3-4 pm tomorrow", "standup | 2026-12-27T15:00 | 60 | -"),
            ("standup tomorrow from 3 to 5", "standup | 2026-12-27T15:00 | 120 | -"),
            ("workshop monday 11am - 1pm", "workshop | 2026-12-28T11:00 | 120 | -"),
            ("workshop monday 11-1 pm", "workshop | 2026-12-28T11:00 | 120 | -"),
            ("tomorrow 10:00 call for 45 minutes", "call | 2026-12-27T10:00 | 45 | -"),
            ("coffee tomorrow at 4 at Starbucks", "coffee | 2026-12-27T16:00 | - | Starbucks"),
            ("Dinner at Cafe Milano friday 8pm", "Dinner | 2027-01-01T20:00 | - | Cafe Milano"),
            ("tonight at 8 movie", "movie | 2026-12-26T20:00 | - | -"),
            ("tomorrow morning gym", "gym | 2026-12-27T09:00 | - | -"),
            ("gym at 9 in the evening", "gym | 2026-12-26T21:00 | - | -"),
            ("half past 9 bus", "bus | 2026-12-27T09:30 | - | -"),
            ("bus at quarter to 5", "bus | 2026-12-26T16:45 | - | -"),
            ("report by friday", "report | 2027-01-01 | - | -"),
            ("day after tomorrow trip", "trip | 2026-12-28 | - | -"),
            ("June 5-7 trip", "trip | 2027-06-05 | 4320 | -"),
            ("rent by end of month", "rent | 2026-12-31 | - | -"),
            ("meeting at half past three", "meeting | 2026-12-26T15:30 | - | -"),
            ("all day workshop tomorrow", "workshop | 2026-12-27 | - | -"),
            ("Sat 6pm party", "party | 2026-12-26T18:00 | - | -"),
            ("party on sat", "party | 2027-01-02 | - | -"),
            ("this weekend cleaning", "cleaning | 2026-12-26 | - | -"),
        ]);
    }

    #[test]
    fn ordinary_words_stay() {
        for text in ["sun cream", "arabayı sat", "elini salla", "sat 2 bikes", "teklif sun", "march on", "may the force", "pazara git", "pazarda balık", "Kasım ile konuş", "ekim 15 kişi",
            "2 ekmek al", "today's report", "1.2.3 sürümü", "B12 vitamini", "3 mayo", "1/2 kg kıyma", "look at the report", "süt 12.50 TL", "a@b.com adresine yaz", "ara", "5. bölüm",
            "akşam 3 ekmek al", "midnight snack", "in the end", "on the road", "for a friend", "the day"] {
            let e = quick_add(text, now(), true);
            assert_eq!((e.title.as_str(), e.start, e.minutes, &e.place), (text, None, None, &None));
        }
        // Now is a Saturday morning in these tests; just after midnight the night is this one.
        let late = LocalTime::new(now().date, 0, 30);
        for (text, hours) in [("gece 2'de ilaç", 2), ("bu gece 2'de ilaç", 2), ("gece 11'de ilaç", 23)] { assert_eq!(quick_add(text, late, true).start, Some(LocalTime::new(now().date, hours, 0)), "{text}"); }
        // What only an entry has a place for is not taken out of a task.
        for (text, name) in [("Ankara'da otel bak", "Ankara'da otel bak"), ("5m kablo al", "5m kablo al"), ("2 saat ders çalış", "2 saat ders çalış"), ("5 dk sonra fırını kapat", "fırını kapat"), ("yarın Kadıköy'de kira öde", "Kadıköy'de kira öde")] {
            let e = quick_add(text, now(), true);
            assert!(e.is_task() && e.name() == name, "{text}: {e:?}");
        }
        let e = quick_add("yarın 15'te Kadıköy'de dişçi 45 dk", now(), true);
        assert!(!e.is_task() && e.name() == "dişçi", "{e:?}");
        let e = quick_add("  çok   boşluklu  iş ", now(), true);
        assert_eq!((e.title.as_str(), e.start), ("çok boşluklu iş", None));
    }

    #[test]
    fn timers() {
        let s = |t: &str| timer(t).map(|d| d.as_secs());
        for (text, want) in [("10 dk", 600), ("timer 1h 30", 5400), ("90 saniye", 90), ("1,5 saat", 5400), ("1.5 saat", 5400), ("yarım saat", 1800), ("bir buçuk saat", 5400), ("2 buçuk saat", 9000),
            ("1h30m", 5400), ("1 saat 30 dakika", 5400), ("half an hour", 1800), ("an hour and a half", 5400), ("set a timer for 10 minutes", 600), ("10 dakikalık zamanlayıcı kur", 600),
            ("10 min timer", 600), ("timer 5", 300), ("timer 5:00", 300), ("timer 1:00:05", 3605), ("5m", 300), ("5 dk 30", 330), ("on beş dakika", 900), ("geri sayım 20 sn", 20),
            ("çeyrek saat", 900), ("2 saat", 7200), ("a minute", 60), ("yirmi beş dk", 1500), ("twenty-five minutes", 1500)] {
            assert_eq!(s(text), Some(want), "{text}");
        }
        for text in ["", "10", "timer", "5:00", "10 dk yumurta", "0 dk", "3 days later", "1000000 saat", "dk", "5 ay", "-5 dk", "10 elma", "geri", "saat 5", "on minute", "timer 5:99", "99999999999999999999 dk"] { assert_eq!(s(text), None, "{text}"); }
    }

    #[test]
    fn times_alone() {
        for (text, want) in [("15:30", Some((15, 30))), ("3 pm", Some((15, 0))), ("akşam 8", Some((20, 0))), ("9", Some((9, 0))), ("9'da", Some((9, 0))), ("25:00", None), ("x", None), ("9 elma", None)] {
            assert_eq!(time_of_day(text), want, "{text}");
        }
    }
}
