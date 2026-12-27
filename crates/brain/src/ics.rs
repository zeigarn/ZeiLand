// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Calendar files (iCalendar, RFC 5545) as Google, Outlook and Apple write them. A file comes from the internet, so every
//! list has an end here and repeating is counted, not trusted: the worst file costs milliseconds, not the machine.

use crate::civil::{Date, LocalTime, month_len};
use std::collections::{HashMap, HashSet};

/// Seconds east of Greenwich in the named time zone at a moment (seconds since 1970, UTC). The empty name is this
/// computer's own zone. None if the name is unknown; the time then counts as local.
pub type Resolver<'a> = &'a dyn Fn(&str, i64) -> Option<i32>;

/// One event on one day, in this computer's time. An all-day event ends at the midnight after its last day.
#[derive(Clone, PartialEq, Debug)]
pub struct Occurrence { pub uid: String, pub title: String, pub place: String, pub link: String, pub start: LocalTime, pub end: LocalTime, pub all_day: bool }

#[derive(Default, Debug)]
pub struct Calendar { pub name: String, events: Vec<Event>, zones: Vec<Zone> }

const MAX_FILE: usize = 64 * 1024 * 1024;
const MAX_LINE: usize = 64 * 1024;
const MAX_EVENTS: usize = 100_000;
const MAX_TEXT: usize = 1000;
const MAX_DATES: usize = 4000;
const MAX_ZONES: usize = 1000;
const MAX_CHANGES: usize = 200_000;
/// Days looked at for one event and for one question.
const EVENT_STEPS: u32 = 60_000;
const TOTAL_STEPS: u32 = 3_000_000;
const MAX_FOUND: usize = 5000;

/// UTC, the clock on the wall, or a place in `Calendar::zones`.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Place { Utc, Floating, Named(usize) }

#[derive(Clone, Copy, PartialEq, Debug)]
struct Stamp { wall: LocalTime, place: Place, day: bool }

#[derive(Debug)]
struct Event {
    uid: String, title: String, place: String, link: String,
    start: Stamp, end: Option<Stamp>, length: Option<i64>,
    rule: Option<Rule>, more: Vec<Stamp>, except: Vec<Stamp>, instead_of: Option<Stamp>,
    sequence: i64, cancelled: bool,
}

/// A time zone: its name and, if the file describes it, every change of the clocks as (moment, offset from then on).
#[derive(Debug)]
struct Zone { name: String, before: i32, changes: Vec<(i64, i32)> }

// ---- repeating ----

#[derive(Clone, Copy, PartialEq, Debug)]
enum Every { Day, Week, Month, Year }

#[derive(Clone, Copy, PartialEq, Debug)]
enum Until { Never, Moment(i64), Wall(LocalTime), Day(Date) }

#[derive(Clone, PartialEq, Debug)]
struct Rule {
    every: Every, interval: i64, count: Option<u32>, until: Until, week_start: u32,
    /// (which one, weekday): 0 is all of them, -1 the last.
    days: Vec<(i32, u32)>, month_days: Vec<i32>, year_days: Vec<i32>, months: Vec<u32>, positions: Vec<i32>,
}

impl Rule {
    /// None for a rule that cannot be followed; the event then stands on its first day alone, which is better than on wrong ones.
    fn parse(s: &str) -> Option<Rule> {
        let mut r = Rule { every: Every::Day, interval: 1, count: None, until: Until::Never, week_start: 0, days: vec![], month_days: vec![], year_days: vec![], months: vec![], positions: vec![] };
        let mut every = None;
        for part in s.split(';').take(32) {
            let Some((key, value)) = part.split_once('=') else { continue };
            let value = value.trim();
            let list = |max: i32| value.split(',').take(400).filter_map(|v| v.trim().parse::<i32>().ok()).filter(|n| *n != 0 && n.abs() <= max).collect::<Vec<i32>>();
            match key.trim().to_ascii_uppercase().as_str() {
                "FREQ" => every = Some(match value.to_ascii_uppercase().as_str() { "DAILY" => Every::Day, "WEEKLY" => Every::Week, "MONTHLY" => Every::Month, "YEARLY" => Every::Year, _ => return None }),
                "INTERVAL" => r.interval = value.parse::<i64>().unwrap_or(1).clamp(1, 100_000),
                "COUNT" => r.count = Some(value.parse::<u32>().ok()?.max(1)),
                "UNTIL" => r.until = match stamp(value, Place::Floating)? { s if s.day => Until::Day(s.wall.date), s if s.place == Place::Utc => Until::Moment(s.wall.seconds()), s => Until::Wall(s.wall) },
                "WKST" => r.week_start = weekday(value).unwrap_or(0),
                "BYDAY" => r.days = value.split(',').take(100).filter_map(|v| {
                    let v = v.trim();
                    let cut = v.len().checked_sub(2).filter(|c| v.is_char_boundary(*c))?;
                    let n = if cut == 0 { 0 } else { v[..cut].parse::<i32>().ok().filter(|n| *n != 0 && n.abs() <= 53)? };
                    Some((n, weekday(&v[cut..])?))
                }).collect(),
                "BYMONTHDAY" => r.month_days = list(31),
                "BYYEARDAY" => r.year_days = list(366),
                "BYMONTH" => r.months = list(12).into_iter().filter(|m| *m > 0).map(|m| m as u32).collect(),
                "BYSETPOS" => r.positions = list(366),
                "BYWEEKNO" => return None,
                _ => {}
            }
        }
        r.every = every?;
        Some(r)
    }

    /// The days of the rule in one month, into `out`.
    fn month(&self, year: i32, month: u32, start: Date, out: &mut Vec<Date>) {
        let len = month_len(year, month) as i32;
        let Some(first) = Date::new(year, month, 1) else { return };
        let day = |d: i32| first.plus(d as i64 - 1);
        if !self.month_days.is_empty() {
            out.extend(self.month_days.iter().map(|d| if *d > 0 { *d } else { len + 1 + d }).filter(|d| (1..=len).contains(d)).map(day)
                .filter(|d| self.days.is_empty() || self.days.iter().any(|(_, w)| *w == d.weekday())));
        } else if !self.days.is_empty() {
            for &(n, w) in &self.days { nth(first, len, n, w, out); }
        } else if start.day() as i32 <= len { out.push(day(start.day() as i32)); }
    }

    /// Calls `found` with every day of the rule from the first one to `to`, in order. Days long before `from` may be left
    /// out. Stops when `found` says false or `steps` runs out.
    fn each(&self, start: Date, from: Date, to: Date, steps: &mut u32, mut found: impl FnMut(Date) -> bool) {
        let (y0, m0, _) = start.ymd();
        let week = start.plus(-((start.weekday() as i64 - self.week_start as i64).rem_euclid(7)));
        // Which period holds a day, counted from the one of the first day.
        let period = |d: Date| match self.every {
            Every::Day => d.days() - start.days(), Every::Week => (d.days() - week.days()).div_euclid(7),
            Every::Month => { let (y, m, _) = d.ymd(); (y - y0) as i64 * 12 + m as i64 - m0 as i64 }, Every::Year => (d.year() - y0) as i64,
        };
        // Without a count nothing depends on the days before, so the years in between are jumped over.
        let mut k = if self.count.is_some() { 0 } else { (period(from).max(0) / self.interval - 1).max(0) };
        let last = period(to);
        let mut given = 1;
        if (start >= from || self.count.is_some() || k == 0) && (start > to || !found(start)) { return; }
        let mut days: Vec<Date> = Vec::new();
        while k * self.interval <= last {
            if *steps == 0 { return; }
            *steps -= 1;
            days.clear();
            let n = k * self.interval;
            let mut by_month = true;
            match self.every {
                Every::Day => {
                    let d = start.plus(n);
                    if (self.days.is_empty() || self.days.iter().any(|(_, w)| *w == d.weekday()))
                        && (self.month_days.is_empty() || self.month_days.iter().any(|m| *m == d.day() as i32 || *m == d.day() as i32 - month_len(d.year(), d.month()) as i32 - 1)) { days.push(d); }
                }
                Every::Week => {
                    let first = week.plus(n * 7);
                    if self.days.is_empty() { days.push(first.plus(start.days() - week.days())); }
                    else { days.extend(self.days.iter().map(|(_, w)| first.plus((*w as i64 - self.week_start as i64).rem_euclid(7)))); }
                }
                Every::Month => {
                    let m = y0 as i64 * 12 + m0 as i64 - 1 + n;
                    if m / 12 > 9999 { return; }
                    self.month((m / 12) as i32, (m % 12) as u32 + 1, start, &mut days);
                }
                Every::Year => {
                    let year = y0 as i64 + n;
                    if year > 9999 { return; }
                    let year = year as i32;
                    let Some(first) = Date::new(year, 1, 1) else { return };
                    let len = 365 + crate::civil::leap(year) as i32;
                    if !self.year_days.is_empty() {
                        days.extend(self.year_days.iter().map(|d| if *d > 0 { *d } else { len + 1 + d }).filter(|d| (1..=len).contains(d)).map(|d| first.plus(d as i64 - 1)));
                    } else if !self.months.is_empty() {
                        for m in &self.months { self.month(year, *m, start, &mut days); }
                        by_month = false;
                    } else if !self.month_days.is_empty() { for m in 1..=12 { self.month(year, m, start, &mut days); } }
                    else if !self.days.is_empty() { for &(n, w) in &self.days { nth(first, len, n, w, &mut days); } }
                    else { days.extend(Date::new(year, m0, start.day())); }
                }
            }
            if by_month && !self.months.is_empty() { days.retain(|d| self.months.contains(&d.month())); }
            days.sort_unstable();
            days.dedup();
            *steps = steps.saturating_sub(days.len() as u32);
            let chosen = |i: usize| self.positions.is_empty() || self.positions.contains(&(i as i32 + 1)) || self.positions.contains(&(i as i32 - days.len() as i32));
            for (i, d) in days.iter().enumerate() {
                if *d <= start || !chosen(i) { continue; }
                given += 1;
                if *d > to || self.count.is_some_and(|c| given > c) || !found(*d) { return; }
            }
            k += 1;
        }
    }
}

/// Every weekday `w` from `first` on over `len` days, or only the n-th of them, from the end if `n` is negative.
fn nth(first: Date, len: i32, n: i32, w: u32, out: &mut Vec<Date>) {
    let lead = (w as i32 - first.weekday() as i32).rem_euclid(7);
    let all = (len - lead + 6) / 7;
    let day = |i: i32| first.plus((lead + i * 7) as i64);
    if n == 0 { out.extend((0..all).map(day)); return; }
    let i = if n > 0 { n - 1 } else { all + n };
    if (0..all).contains(&i) { out.push(day(i)); }
}

fn weekday(s: &str) -> Option<u32> { ["MO", "TU", "WE", "TH", "FR", "SA", "SU"].iter().position(|d| d.eq_ignore_ascii_case(s.trim())).map(|n| n as u32) }

// ---- values ----

/// "20261226", "20261226T150000", "20261226T120000Z"; also with the signs some programs leave in.
fn stamp(s: &str, place: Place) -> Option<Stamp> {
    let s = s.trim();
    if s.len() > 40 { return None; }
    let utc = s.ends_with(['Z', 'z']);
    let digits: Vec<u32> = s.bytes().filter(u8::is_ascii_digit).map(|b| (b - b'0') as u32).collect();
    if s.bytes().any(|b| !(b.is_ascii_digit() || matches!(b, b'T' | b't' | b'Z' | b'z' | b'-' | b':'))) { return None; }
    let n = |a: usize, b: usize| digits[a..b].iter().fold(0, |n, d| n * 10 + d);
    if digits.len() < 8 { return None; }
    let date = Date::new(n(0, 4) as i32, n(4, 6), n(6, 8))?;
    if digits.len() == 8 { return Some(Stamp { wall: LocalTime::new(date, 0, 0), place: Place::Floating, day: true }); }
    if digits.len() < 12 || n(8, 10) > 23 || n(10, 12) > 59 { return None; }
    let second = if digits.len() >= 14 { n(12, 14) } else { 0 };
    Some(Stamp { wall: LocalTime::new(date, n(8, 10), n(10, 12)).with_second(second), place: if utc { Place::Utc } else { place }, day: false })
}

/// "PT1H30M", "P1D", "-P2W", in seconds.
fn duration(s: &str) -> Option<i64> {
    let s = s.trim();
    let (minus, s) = match s.strip_prefix('-') { Some(r) => (true, r), None => (false, s.strip_prefix('+').unwrap_or(s)) };
    let (mut out, mut n, mut any) = (0i64, 0i64, false);
    for c in s.strip_prefix(['P', 'p'])?.chars().take(40) {
        let unit = match c.to_ascii_uppercase() {
            '0'..='9' => { n = (n * 10 + c as i64 - '0' as i64).min(10_000_000); any = true; continue; }
            'W' => 604_800, 'D' => 86_400, 'H' => 3600, 'M' => 60, 'S' => 1, 'T' => continue, _ => return None,
        };
        out += n * unit;
        n = 0;
    }
    any.then_some(if minus { -out } else { out })
}

/// "+0300", "-053000"
fn offset(s: &str) -> Option<i32> {
    let s = s.trim();
    let (sign, d) = match s.split_at_checked(1)? { ("-", d) => (-1, d), ("+", d) => (1, d), _ => (1, s) };
    if !matches!(d.len(), 4 | 6) || !d.bytes().all(|b| b.is_ascii_digit()) { return None; }
    let n = |a: usize| d.get(a..a + 2).and_then(|x| x.parse::<i32>().ok()).unwrap_or(0);
    (n(0) <= 24 && n(2) < 60).then(|| sign * (n(0) * 3600 + n(2) * 60 + n(4)))
}

/// Text without its backslashes, on one line, cut at a length nobody reads to.
fn text(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    let mut count = 0;
    while let Some(c) = it.next() {
        if count >= MAX_TEXT { break; }
        let c = if c == '\\' { match it.next() { Some('n' | 'N') => '\n', Some(c) => c, None => break } } else { c };
        if c.is_whitespace() || c.is_control() { if !out.ends_with(' ') && !out.is_empty() { out.push(' '); count += 1; } } else { out.push(c); count += 1; }
    }
    out.truncate(out.trim_end().len());
    out
}

/// The address for joining a call, out of a longer text.
fn call_link(s: &str) -> Option<&str> {
    s.split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\\' | ',' | ';')).take(5000)
        .filter(|w| w.starts_with("https://") && w.len() < 800)
        .find(|w| { let host = w[8..].split('/').next().unwrap_or(""); ["meet.google.com", "zoom.us", "teams.microsoft.com", "teams.live.com", "webex.com", "whereby.com", "meet.jit.si"].iter().any(|h| host == *h || host.ends_with(h) && host[..host.len() - h.len()].ends_with('.')) })
}

// ---- the file ----

/// Whole lines out of folded ones, over bytes: some programs fold in the middle of a letter. Any line ending.
fn each_line(bytes: &[u8], mut f: impl FnMut(&str)) {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let mut line: Vec<u8> = Vec::new();
    for raw in bytes.split(|b| matches!(b, b'\r' | b'\n')) {
        // The empty piece between \r and \n, and empty lines, which mean nothing.
        let Some(first) = raw.first() else { continue };
        let folded = matches!(first, b' ' | b'\t');
        if !folded && !line.is_empty() { f(&String::from_utf8_lossy(&line)); line.clear(); }
        let raw = if folded { &raw[1..] } else { raw };
        line.extend_from_slice(&raw[..raw.len().min(MAX_LINE - line.len().min(MAX_LINE))]);
    }
    if !line.is_empty() { f(&String::from_utf8_lossy(&line)); }
}

type Property<'a> = (String, Vec<(String, &'a str)>, &'a str);

/// "DTSTART;TZID=\"Europe/Istanbul\":2026..." into the name, its parameters and the value.
fn property(line: &str) -> Option<Property<'_>> {
    let (mut quoted, mut cuts, mut colon) = (false, vec![], None);
    for (i, b) in line.bytes().enumerate() {
        match b { b'"' => quoted = !quoted, b';' if !quoted && cuts.len() < 32 => cuts.push(i), b':' if !quoted => { colon = Some(i); break; } _ => {} }
    }
    // A stray quote must not swallow the line.
    let colon = colon.or_else(|| line.find(':'))?;
    cuts.retain(|c| *c < colon);
    cuts.push(colon);
    let params = cuts.windows(2).filter_map(|w| { let (k, v) = line[w[0] + 1..w[1]].split_once('=')?; Some((k.trim().to_ascii_uppercase(), v.trim().trim_matches('"'))) }).collect();
    Some((line[..cuts[0]].trim().to_ascii_uppercase(), params, &line[colon + 1..]))
}

#[derive(Default)]
struct Draft {
    uid: String, title: String, place: String, link: String, start: Option<Stamp>, end: Option<Stamp>, length: Option<i64>,
    rule: Option<Rule>, more: Vec<Stamp>, except: Vec<Stamp>, instead_of: Option<Stamp>, sequence: i64, cancelled: bool,
}

/// One half of a VTIMEZONE: from when, from which offset to which, how often.
#[derive(Default)]
struct Change { start: Option<LocalTime>, from: Option<i32>, to: Option<i32>, rule: Option<Rule>, more: Vec<LocalTime> }

impl Calendar {
    /// Reads whatever can be read. Nonsense gives a calendar without events, never an error or a panic.
    pub fn parse(bytes: &[u8]) -> Calendar {
        let mut cal = Calendar::default();
        let mut stack: Vec<String> = Vec::new();
        let (mut draft, mut change) = (Draft::default(), Change::default());
        let (mut zone, mut changes): (String, Vec<Change>) = (String::new(), vec![]);
        let mut described: HashMap<String, (i32, Vec<(i64, i32)>)> = HashMap::new();
        let mut names: HashMap<String, usize> = HashMap::new();
        let mut room = MAX_CHANGES;
        each_line(&bytes[..bytes.len().min(MAX_FILE)], |line| {
            let Some((name, params, value)) = property(line) else { return };
            let inside = stack.last().map_or("", String::as_str);
            match name.as_str() {
                "BEGIN" => {
                    let what = value.trim().to_ascii_uppercase();
                    match what.as_str() { "VEVENT" => draft = Draft::default(), "VTIMEZONE" => { zone.clear(); changes.clear(); } "STANDARD" | "DAYLIGHT" => change = Change::default(), _ => {} }
                    // Deeper than any real file goes: count no further, the matching ENDs then close it early.
                    if stack.len() < 16 { stack.push(what); }
                    return;
                }
                "END" => {
                    let what = value.trim().to_ascii_uppercase();
                    // A missing END closes with the one around it.
                    let Some(at) = stack.iter().rposition(|s| *s == what) else { return };
                    stack.truncate(at);
                    match what.as_str() {
                        "VEVENT" if cal.events.len() < MAX_EVENTS => cal.events.extend(std::mem::take(&mut draft).finish()),
                        "STANDARD" | "DAYLIGHT" if changes.len() < 64 => changes.push(std::mem::take(&mut change)),
                        "VTIMEZONE" if described.len() < MAX_ZONES && !zone.is_empty() => {
                            if let Some(z) = clock_changes(&changes, &mut room) { described.insert(std::mem::take(&mut zone), z); }
                        }
                        _ => {}
                    }
                    return;
                }
                _ => {}
            }
            let param = |key: &str| params.iter().find(|(k, _)| k == key).map(|(_, v)| *v);
            match inside {
                "VEVENT" => {
                    let mut place = || match param("TZID") {
                        None => Place::Floating,
                        Some("UTC" | "Etc/UTC" | "GMT") => Place::Utc,
                        Some(id) => {
                            if let Some(n) = names.get(id) { return Place::Named(*n); }
                            if cal.zones.len() >= MAX_ZONES || id.len() > 200 { return Place::Floating; }
                            cal.zones.push(Zone { name: id.into(), before: 0, changes: vec![] });
                            names.insert(id.into(), cal.zones.len() - 1);
                            Place::Named(cal.zones.len() - 1)
                        }
                    };
                    match name.as_str() {
                        "UID" => draft.uid = text(value),
                        "SUMMARY" => draft.title = text(value),
                        "LOCATION" => { draft.place = text(value); if draft.link.is_empty() { draft.link = call_link(value).unwrap_or("").into(); } }
                        "DESCRIPTION" => if draft.link.is_empty() { draft.link = call_link(value).unwrap_or("").into(); },
                        "URL" => if draft.link.is_empty() && value.trim().starts_with("https://") && value.len() < 800 { draft.link = value.trim().into(); },
                        "X-GOOGLE-CONFERENCE" | "X-MICROSOFT-SKYPETEAMSMEETINGURL" => if value.trim().starts_with("https://") && value.len() < 800 { draft.link = value.trim().into(); },
                        "DTSTART" => draft.start = stamp(value, place()),
                        "DTEND" => draft.end = stamp(value, place()),
                        "DURATION" => draft.length = duration(value),
                        "RRULE" => draft.rule = Rule::parse(value),
                        "RECURRENCE-ID" => draft.instead_of = stamp(value, place()),
                        "SEQUENCE" => draft.sequence = value.trim().parse().unwrap_or(0),
                        "STATUS" => draft.cancelled = value.trim().eq_ignore_ascii_case("CANCELLED"),
                        "EXDATE" | "RDATE" => {
                            let place = place();
                            let list = if name == "EXDATE" { &mut draft.except } else { &mut draft.more };
                            // A period ("start/end") counts with its start.
                            list.extend(value.split(',').take(MAX_DATES).filter_map(|v| stamp(v.split('/').next()?, place)));
                            list.truncate(MAX_DATES);
                        }
                        _ => {}
                    }
                }
                "STANDARD" | "DAYLIGHT" => match name.as_str() {
                    "DTSTART" => change.start = stamp(value, Place::Floating).map(|s| s.wall),
                    "TZOFFSETFROM" => change.from = offset(value),
                    "TZOFFSETTO" => change.to = offset(value),
                    "RRULE" => change.rule = Rule::parse(value),
                    "RDATE" => { change.more.extend(value.split(',').take(400).filter_map(|v| stamp(v.split('/').next()?, Place::Floating)).map(|s| s.wall)); change.more.truncate(400); }
                    _ => {}
                },
                "VTIMEZONE" => if name == "TZID" && value.len() <= 200 { zone = value.trim().trim_matches('"').into(); },
                "VCALENDAR" if name == "X-WR-CALNAME" || name == "NAME" && cal.name.is_empty() => cal.name = text(value),
                _ => {}
            }
        });
        for z in &mut cal.zones { if let Some((before, changes)) = described.remove(&z.name) { (z.before, z.changes) = (before, changes); } }
        cal.keep_latest();
        cal
    }

    /// The same event can be in the file twice; the one with the higher sequence is right, then the later one.
    fn keep_latest(&mut self) {
        let mut best: HashMap<(&str, i64), usize> = HashMap::new();
        let mut drop = HashSet::new();
        for (i, e) in self.events.iter().enumerate() {
            if e.uid.is_empty() { continue; }
            let key = (e.uid.as_str(), e.instead_of.map_or(i64::MIN, |s| s.wall.seconds()));
            match best.get(&key) {
                Some(&old) if self.events[old].sequence > e.sequence => { drop.insert(i); }
                Some(&old) => { drop.insert(old); best.insert(key, i); }
                None => { best.insert(key, i); }
            }
        }
        if !drop.is_empty() { let mut i = 0; self.events.retain(|_| { i += 1; !drop.contains(&(i - 1)) }); }
    }

    pub fn is_empty(&self) -> bool { self.events.is_empty() }
    /// Events in the file; a repeating one counts once.
    pub fn len(&self) -> usize { self.events.len() }

    fn offset(&self, place: Place, utc: i64, resolve: Resolver) -> i32 {
        let known = match place {
            Place::Utc => Some(0),
            Place::Floating => None,
            Place::Named(n) => {
                let z = &self.zones[n];
                if z.changes.is_empty() {
                    // "/freeassociation.sourceforge.net/Europe/Istanbul": the known name is at the end.
                    resolve(&z.name, utc).or_else(|| { let cut = z.name.rmatch_indices('/').nth(1)?.0 + 1; resolve(&z.name[cut..], utc) })
                } else { Some(match z.changes.partition_point(|c| c.0 <= utc) { 0 => z.before, n => z.changes[n - 1].1 }) }
            }
        };
        known.or_else(|| resolve("", utc)).unwrap_or(0).clamp(-90_000, 90_000)
    }

    /// The moment of a wall clock time. An hour that comes twice in autumn is the first one; one that is left out in spring
    /// is counted on from before the change.
    fn utc(&self, wall: LocalTime, place: Place, resolve: Resolver) -> i64 {
        if place == Place::Utc { return wall.seconds(); }
        let w = wall.seconds();
        let (a, b) = (self.offset(place, w - 86_400, resolve) as i64, self.offset(place, w + 86_400, resolve) as i64);
        if a == b || self.offset(place, w - a, resolve) as i64 == a || self.offset(place, w - b, resolve) as i64 != b { w - a } else { w - b }
    }

    /// Everything that touches the time from `from` up to `to` (this computer's time), day by day, all-day events first.
    pub fn events_between(&self, from: LocalTime, to: LocalTime, resolve: Resolver) -> Vec<Occurrence> {
        let mut out = Vec::new();
        if to <= from { return out; }
        let mut steps = TOTAL_STEPS;
        // The days that were moved or cancelled one by one, by the event they belong to.
        let mut moved: HashMap<&str, Vec<Stamp>> = HashMap::new();
        for e in &self.events { if let Some(s) = e.instead_of && !e.uid.is_empty() { moved.entry(&e.uid).or_default().push(s); } }
        // Repeating ones last: a file full of them must not hide the plain ones.
        for repeating in [false, true] {
            for e in &self.events {
                if e.cancelled || out.len() >= MAX_FOUND || (e.rule.is_some() || !e.more.is_empty()) != repeating { continue; }
                if repeating && steps == 0 { break; }
                let gone = if e.instead_of.is_none() { moved.get(e.uid.as_str()).map_or(&[][..], Vec::as_slice) } else { &[] };
                self.occurrences(e, gone, from, to, resolve, &mut steps, &mut out);
            }
        }
        // What began earlier belongs to the first day asked for.
        let key = |o: &Occurrence| (o.start.date.max(from.date), !o.all_day, o.start, o.end);
        out.sort_by(|a, b| key(a).cmp(&key(b)).then_with(|| a.title.cmp(&b.title)));
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn occurrences(&self, e: &Event, gone: &[Stamp], from: LocalTime, to: LocalTime, resolve: Resolver, steps: &mut u32, out: &mut Vec<Occurrence>) {
        let length = match (e.end, e.length) {
            (Some(end), _) if e.start.day => (end.wall.date.days() - e.start.wall.date.days()).max(1) * 86_400,
            (Some(end), _) => (self.utc(end.wall, end.place, resolve) - self.utc(e.start.wall, e.start.place, resolve)).max(0),
            (None, Some(n)) if e.start.day => (n / 86_400).max(1) * 86_400,
            (None, Some(n)) => n.max(0),
            (None, None) => if e.start.day { 86_400 } else { 0 },
        };
        let mut add = |start: LocalTime| {
            let end = start.plus(length);
            if start < to && (end > from || start >= from) && out.len() < MAX_FOUND {
                out.push(Occurrence { uid: e.uid.clone(), title: e.title.clone(), place: e.place.clone(), link: e.link.clone(), start, end, all_day: e.start.day });
            }
            out.len() < MAX_FOUND
        };
        let local = |utc: i64| LocalTime::from_seconds(utc.saturating_add(self.offset(Place::Floating, utc, resolve) as i64));
        let moment = |s: &Stamp| if s.day { s.wall.seconds() } else { self.utc(s.wall, s.place, resolve) };
        if e.rule.is_none() && e.more.is_empty() {
            add(if e.start.day { e.start.wall } else { local(moment(&e.start)) });
            return;
        }
        // Left out by moment, or by day if the file gives only the day.
        let (mut moments, mut days) = (HashSet::new(), HashSet::new());
        for s in e.except.iter().chain(gone) { if s.day { days.insert(s.wall.date); } else { moments.insert(moment(s)); } }
        let left_out = |wall: LocalTime, utc: i64| days.contains(&wall.date) || !e.start.day && moments.contains(&utc);
        // Zones are at most 14 hours apart and the length reaches back.
        let (a, b) = (from.date.plus(-(length / 86_400) - 3), to.date.plus(2));
        let mut seen = HashSet::new();
        let mut one = |wall: LocalTime, place: Place| {
            let utc = if e.start.day { wall.seconds() } else { self.utc(wall, place, resolve) };
            if left_out(wall, utc) || !seen.insert(utc) { return true; }
            add(if e.start.day { wall } else { local(utc) })
        };
        let time = e.start.wall.seconds() - e.start.wall.midnight().seconds();
        let on = |d: Date| LocalTime::from_seconds(d.days() * 86_400 + time);
        if let Some(rule) = &e.rule {
            let mut left = EVENT_STEPS.min(*steps);
            let before = left;
            rule.each(e.start.wall.date, a, b, &mut left, |d| {
                let wall = on(d);
                let over = match rule.until {
                    Until::Never => false, Until::Day(u) => d > u, Until::Wall(u) => wall > u,
                    Until::Moment(u) => if e.start.day { d.days() * 86_400 > u } else { self.utc(wall, e.start.place, resolve) > u },
                };
                if over && d != e.start.wall.date { return false; }
                if d < a { return true; }
                one(wall, e.start.place)
            });
            *steps -= before - left;
        } else { one(e.start.wall, e.start.place); }
        for s in &e.more {
            *steps = steps.saturating_sub(1);
            if !one(if s.day { on(s.wall.date) } else { s.wall }, if s.day { e.start.place } else { s.place }) { break; }
        }
    }
}

impl Draft {
    fn finish(self) -> Option<Event> {
        let d = self;
        // An event without a start cannot be shown anywhere; a cancelled one still says which day is gone.
        let start = d.start.or(d.instead_of)?;
        Some(Event { uid: d.uid, title: d.title, place: d.place, link: d.link, start, end: d.end, length: d.length, rule: if d.instead_of.is_some() { None } else { d.rule }, more: d.more, except: d.except,
            instead_of: d.instead_of, sequence: d.sequence, cancelled: d.cancelled })
    }
}

/// All changes of a zone's clocks from 1969 to 2100, in order, and the offset before the first one.
fn clock_changes(list: &[Change], room: &mut usize) -> Option<(i32, Vec<(i64, i32)>)> {
    let mut all: Vec<(i64, i32, i32)> = Vec::new();
    let (first, last) = (Date::new(1969, 1, 1)?, Date::new(2100, 12, 31)?);
    for c in list {
        let (Some(start), Some(to)) = (c.start, c.to) else { continue };
        let from = c.from.unwrap_or(to);
        // The time is the one on the clocks before they change.
        let mut add = |wall: LocalTime| { if *room > 0 { *room -= 1; all.push((wall.seconds() - from as i64, from, to)); } *room > 0 };
        for w in &c.more { add(*w); }
        let Some(rule) = &c.rule else { add(start); continue };
        let mut steps = 2000;
        rule.each(start.date, first, last, &mut steps, |d| {
            let wall = LocalTime::from_seconds(d.days() * 86_400 + start.seconds() - start.midnight().seconds());
            let over = match rule.until { Until::Never => false, Until::Day(u) => d > u, Until::Wall(u) => wall > u, Until::Moment(u) => wall.seconds() - from as i64 > u };
            if over && d != start.date { return false; }
            add(wall)
        });
    }
    all.sort_unstable();
    let before = all.first()?.1;
    Some((before, all.into_iter().map(|(at, _, to)| (at, to)).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Istanbul at home; the resolver knows two more zones, one of them with summer time.
    fn zones(name: &str, utc: i64) -> Option<i32> {
        match name {
            "" | "Europe/Istanbul" => Some(10_800),
            "Asia/Kolkata" => Some(19_800),
            "Europe/Berlin" => {
                let year = LocalTime::from_seconds(utc).date.year();
                let sunday = |m| { let d = Date::new(year, m, 31).unwrap(); d.plus(-((d.weekday() as i64 + 1) % 7)).days() * 86_400 + 3600 };
                Some(if (sunday(3)..sunday(10)).contains(&utc) { 7200 } else { 3600 })
            }
            _ => None,
        }
    }
    fn at(s: &str) -> LocalTime { LocalTime::parse(s).unwrap() }
    fn wrap(body: &str) -> String { format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{}\r\nEND:VCALENDAR\r\n", body.trim().replace('\n', "\r\n")) }
    fn event(body: &str) -> String { wrap(&format!("BEGIN:VEVENT\nUID:1\nSUMMARY:x\n{}\nEND:VEVENT", body.trim())) }
    fn starts(ics: &str, from: &str, to: &str) -> Vec<String> {
        Calendar::parse(ics.as_bytes()).events_between(at(from), at(to), &zones).iter().map(|o| if o.all_day { o.start.date.iso() } else { o.start.iso() }).collect()
    }
    /// The first days of a rule that starts on `start` at 9:00 New York time, as RFC 5545 writes its examples.
    fn rule(start: &str, rule: &str, n: usize) -> String {
        let ics = event(&format!("DTSTART:{start}T090000\nRRULE:{rule}"));
        starts(&ics, "1990-01-01", "2030-01-01").iter().take(n).map(|s| s[..10].to_string()).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn google_outlook_and_apple() {
        let google = "BEGIN:VCALENDAR\nPRODID:-//Google Inc//Google Calendar 70.9054//EN\nVERSION:2.0\nX-WR-CALNAME:Ev işleri\nBEGIN:VTIMEZONE\nTZID:America/New_York\nBEGIN:DAYLIGHT\nTZOFFSETFROM:-0500\nTZOFFSETTO:-0400\nTZNAME:EDT\nDTSTART:19700308T020000\nRRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=2SU\nEND:DAYLIGHT\nBEGIN:STANDARD\nTZOFFSETFROM:-0400\nTZOFFSETTO:-0500\nTZNAME:EST\nDTSTART:19701101T020000\nRRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=1SU\nEND:STANDARD\nEND:VTIMEZONE\nBEGIN:VEVENT\nDTSTART;TZID=America/New_York:20261026T090000\nDTEND;TZID=America/New_York:20261026T093000\nRRULE:FREQ=WEEKLY;BYDAY=MO\nEXDATE;TZID=America/New_York:20261109T090000\nUID:abc@google.com\nSUMMARY:Haftalık görüşme\\, kısa\nLOCATION:Kat 2\\nOda 5\nDESCRIPTION:Join: https://meet.google.com/abc-defg-hij\\nor phone\nBEGIN:VALARM\nACTION:DISPLAY\nDESCRIPTION:This is an event reminder\nTRIGGER:-P0DT0H10M0S\nSUMMARY:not this\nEND:VALARM\nEND:VEVENT\nBEGIN:VEVENT\nDTSTART;TZID=America/New_York:20261117T140000\nDTEND;TZID=America/New_York:20261117T150000\nRECURRENCE-ID;TZID=America/New_York:20261116T090000\nUID:abc@google.com\nSUMMARY:Görüşme (kaydı)\nEND:VEVENT\nBEGIN:VEVENT\nDTSTART;VALUE=DATE:20261028\nDTEND;VALUE=DATE:20261030\nUID:tatil@google.com\nSUMMARY:Tatil\nEND:VEVENT\nEND:VCALENDAR";
        let cal = Calendar::parse(google.as_bytes());
        assert_eq!((cal.name.as_str(), cal.len()), ("Ev işleri", 3));
        let all = cal.events_between(at("2026-10-26"), at("2026-11-24"), &zones);
        let got: Vec<String> = all.iter().map(|o| format!("{} {}..{}", o.title, o.start.iso(), o.end.iso())).collect();
        // New York leaves summer time on 1 November; Istanbul does not, so the same meeting is an hour later there.
        assert_eq!(got, ["Haftalık görüşme, kısa 2026-10-26T16:00..2026-10-26T16:30", "Tatil 2026-10-28T00:00..2026-10-30T00:00", "Haftalık görüşme, kısa 2026-11-02T17:00..2026-11-02T17:30",
            "Görüşme (kaydı) 2026-11-17T22:00..2026-11-17T23:00", "Haftalık görüşme, kısa 2026-11-23T17:00..2026-11-23T17:30"]);
        assert_eq!((all[0].place.as_str(), all[0].link.as_str()), ("Kat 2 Oda 5", "https://meet.google.com/abc-defg-hij"));

        // Outlook names zones its own way, quotes them and starts them in 1601.
        let outlook = wrap("BEGIN:VTIMEZONE\nTZID:W. Europe Standard Time\nBEGIN:STANDARD\nDTSTART:16010101T030000\nTZOFFSETFROM:+0200\nTZOFFSETTO:+0100\nRRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=10\nEND:STANDARD\nBEGIN:DAYLIGHT\nDTSTART:16010101T020000\nTZOFFSETFROM:+0100\nTZOFFSETTO:+0200\nRRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=3\nEND:DAYLIGHT\nEND:VTIMEZONE\nBEGIN:VEVENT\nUID:040000008200E00074C5B7101A82E008\nSUMMARY;LANGUAGE=de-DE:Besprechung: Plan\nDTSTART;TZID=\"W. Europe Standard Time\":20260701T100000\nDTEND;TZID=\"W. Europe Standard Time\":20260701T110000\nRRULE:FREQ=MONTHLY;COUNT=8;BYDAY=WE;BYSETPOS=1\nEND:VEVENT");
        assert_eq!(starts(&outlook, "2026-01-01", "2028-01-01"), ["2026-07-01T11:00", "2026-08-05T11:00", "2026-09-02T11:00", "2026-10-07T11:00", "2026-11-04T12:00", "2026-12-02T12:00", "2027-01-06T12:00", "2027-02-03T12:00"]);
        assert_eq!(Calendar::parse(outlook.as_bytes()).events_between(at("2026-07-01"), at("2026-07-02"), &zones)[0].title, "Besprechung: Plan");

        // Apple gives a length instead of an end, and zones only the caller knows.
        let apple = event("DTSTART;TZID=Asia/Kolkata:20261226T100000\nDURATION:PT1H30M\nURL;VALUE=URI:https://example.com/a");
        let o = &Calendar::parse(apple.as_bytes()).events_between(at("2026-12-26"), at("2026-12-27"), &zones)[0];
        assert_eq!((o.start.iso(), o.end.iso(), o.link.as_str()), ("2026-12-26T07:30".into(), "2026-12-26T09:00".into(), "https://example.com/a"));
    }

    #[test]
    fn rules_of_the_standard() {
        for (start, text, want) in [
            ("19970902", "FREQ=DAILY;COUNT=3", "1997-09-02 1997-09-03 1997-09-04"),
            ("19970902", "FREQ=DAILY;UNTIL=19970904T000000Z", "1997-09-02 1997-09-03"),
            ("19970902", "FREQ=DAILY;INTERVAL=10;COUNT=5", "1997-09-02 1997-09-12 1997-09-22 1997-10-02 1997-10-12"),
            ("19980101", "FREQ=DAILY;BYMONTH=1;UNTIL=19990102T140000Z", "1998-01-01 1998-01-02 1998-01-03"),
            ("19970902", "FREQ=WEEKLY;INTERVAL=2;WKST=SU", "1997-09-02 1997-09-16 1997-09-30"),
            ("19970902", "FREQ=WEEKLY;COUNT=10;WKST=SU;BYDAY=TU,TH", "1997-09-02 1997-09-04 1997-09-09 1997-09-11 1997-09-16"),
            ("19970901", "FREQ=WEEKLY;INTERVAL=2;WKST=SU;BYDAY=MO,WE,FR", "1997-09-01 1997-09-03 1997-09-05 1997-09-15 1997-09-17"),
            ("19970805", "FREQ=WEEKLY;INTERVAL=2;COUNT=4;BYDAY=TU,SU;WKST=MO", "1997-08-05 1997-08-10 1997-08-19 1997-08-24"),
            ("19970805", "FREQ=WEEKLY;INTERVAL=2;COUNT=4;BYDAY=TU,SU;WKST=SU", "1997-08-05 1997-08-17 1997-08-19 1997-08-31"),
            ("19970905", "FREQ=MONTHLY;COUNT=10;BYDAY=1FR", "1997-09-05 1997-10-03 1997-11-07 1997-12-05"),
            ("19970907", "FREQ=MONTHLY;INTERVAL=2;COUNT=10;BYDAY=1SU,-1SU", "1997-09-07 1997-09-28 1997-11-02 1997-11-30"),
            ("19970922", "FREQ=MONTHLY;COUNT=6;BYDAY=-2MO", "1997-09-22 1997-10-20 1997-11-17 1997-12-22 1998-01-19 1998-02-16"),
            ("19970928", "FREQ=MONTHLY;BYMONTHDAY=-3", "1997-09-28 1997-10-29 1997-11-28 1997-12-29 1998-01-29 1998-02-26"),
            ("19970902", "FREQ=MONTHLY;COUNT=10;BYMONTHDAY=2,15", "1997-09-02 1997-09-15 1997-10-02 1997-10-15"),
            ("19970930", "FREQ=MONTHLY;COUNT=10;BYMONTHDAY=1,-1", "1997-09-30 1997-10-01 1997-10-31 1997-11-01 1997-11-30"),
            ("19970131", "FREQ=MONTHLY", "1997-01-31 1997-03-31 1997-05-31"),
            ("19970610", "FREQ=YEARLY;COUNT=10;BYMONTH=6,7", "1997-06-10 1997-07-10 1998-06-10 1998-07-10"),
            ("19970101", "FREQ=YEARLY;INTERVAL=3;COUNT=10;BYYEARDAY=1,100,200", "1997-01-01 1997-04-10 1997-07-19 2000-01-01 2000-04-09 2000-07-18"),
            ("19970519", "FREQ=YEARLY;BYDAY=20MO", "1997-05-19 1998-05-18 1999-05-17"),
            ("19970313", "FREQ=YEARLY;BYMONTH=3;BYDAY=TH", "1997-03-13 1997-03-20 1997-03-27 1998-03-05"),
            ("19980213", "FREQ=MONTHLY;BYDAY=FR;BYMONTHDAY=13", "1998-02-13 1998-03-13 1998-11-13 1999-08-13 2000-10-13"),
            ("19961105", "FREQ=YEARLY;INTERVAL=4;BYMONTH=11;BYDAY=TU;BYMONTHDAY=2,3,4,5,6,7,8", "1996-11-05 2000-11-07 2004-11-02"),
            ("19970904", "FREQ=MONTHLY;COUNT=3;BYDAY=TU,WE,TH;BYSETPOS=3", "1997-09-04 1997-10-07 1997-11-06"),
            ("19970929", "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-2", "1997-09-29 1997-10-30 1997-11-27 1997-12-30"),
            ("20240229", "FREQ=YEARLY", "2024-02-29 2028-02-29"),
            ("19970902", "FREQ=YEARLY;BYWEEKNO=20", "1997-09-02"),
            ("19970902", "FREQ=HOURLY", "1997-09-02"),
        ] {
            assert_eq!(rule(start, text, want.split(' ').count()), want, "{text}");
        }
        // The count is kept when only a late part is asked for.
        assert_eq!(starts(&event("DTSTART:20200101T090000\nRRULE:FREQ=DAILY;COUNT=2553"), "2026-12-26", "2027-06-01"), ["2026-12-26T09:00", "2026-12-27T09:00"]);
        // An old event without a count is found without walking there.
        assert_eq!(starts(&event("DTSTART:19010101T090000\nRRULE:FREQ=DAILY;INTERVAL=3"), "2026-12-24", "2026-12-28").len(), 1);
    }

    #[test]
    fn exceptions_and_moves() {
        let base = "DTSTART;TZID=Europe/Istanbul:20261221T100000\nDTEND;TZID=Europe/Istanbul:20261221T110000\nRRULE:FREQ=DAILY;COUNT=5";
        assert_eq!(starts(&event(&format!("{base}\nEXDATE:20261222T070000Z,20261223T070000Z")), "2026-12-01", "2027-01-01"), ["2026-12-21T10:00", "2026-12-24T10:00", "2026-12-25T10:00"]);
        assert_eq!(starts(&event(&format!("{base}\nEXDATE;VALUE=DATE:20261222")), "2026-12-01", "2026-12-24"), ["2026-12-21T10:00", "2026-12-23T10:00"]);
        assert_eq!(starts(&event(&format!("{base}\nRDATE;TZID=Europe/Istanbul:20261230T120000,20261221T100000")), "2026-12-25", "2027-01-01"), ["2026-12-25T10:00", "2026-12-30T12:00"]);
        let moved = wrap(&format!("BEGIN:VEVENT\nUID:1\n{base}\nEND:VEVENT\nBEGIN:VEVENT\nUID:1\nRECURRENCE-ID:20261222T070000Z\nSTATUS:CANCELLED\nEND:VEVENT\nBEGIN:VEVENT\nUID:1\nRECURRENCE-ID;TZID=Europe/Istanbul:20261223T100000\nDTSTART;TZID=Europe/Istanbul:20270105T100000\nEND:VEVENT"));
        assert_eq!(starts(&moved, "2026-12-01", "2027-02-01"), ["2026-12-21T10:00", "2026-12-24T10:00", "2026-12-25T10:00", "2027-01-05T10:00"]);
        assert!(starts(&event(&format!("{base}\nSTATUS:CANCELLED")), "2026-12-01", "2027-01-01").is_empty());
        let twice = wrap("BEGIN:VEVENT\nUID:1\nSEQUENCE:2\nDTSTART:20261227T100000\nEND:VEVENT\nBEGIN:VEVENT\nUID:1\nSEQUENCE:1\nDTSTART:20261226T100000\nEND:VEVENT");
        assert_eq!(starts(&twice, "2026-12-01", "2027-01-01"), ["2026-12-27T10:00"]);
    }

    #[test]
    fn all_day_and_edges() {
        let holiday = event("DTSTART;VALUE=DATE:20261230\nDTEND;VALUE=DATE:20270103");
        assert_eq!(starts(&holiday, "2027-01-02", "2027-01-03"), ["2026-12-30"]);
        assert!(starts(&holiday, "2027-01-03", "2027-01-04").is_empty());
        assert_eq!(starts(&event("DTSTART;VALUE=DATE:20200229\nRRULE:FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=-1"), "2026-01-01", "2028-12-31"), ["2026-02-28", "2027-02-28", "2028-02-29"]);
        // The end belongs to nobody: a meeting until 11:00 is not there from 11:00 on, a point in time is there at its own.
        let hour = event("DTSTART:20261226T100000\nDTEND:20261226T110000");
        assert!(starts(&hour, "2026-12-26T11:00", "2026-12-26T12:00").is_empty() && starts(&hour, "2026-12-26T09:00", "2026-12-26T10:00").is_empty());
        assert_eq!(starts(&event("DTSTART:20261226T100000"), "2026-12-26T10:00", "2026-12-26T10:01").len(), 1);
        // Berlin: 02:30 does not exist on 28 March 2027 and comes twice on 25 October 2026.
        assert_eq!(starts(&event("DTSTART;TZID=Europe/Berlin:20270328T023000"), "2027-03-01", "2027-04-01"), ["2027-03-28T04:30"]);
        assert_eq!(starts(&event("DTSTART;TZID=Europe/Berlin:20261025T023000"), "2026-10-01", "2026-11-01"), ["2026-10-25T03:30"]);
        assert_eq!(starts(&event("DTSTART;TZID=/x.org/20260101_1/Europe/Berlin:20260701T100000"), "2026-07-01", "2026-07-02"), ["2026-07-01T11:00"]);
        assert_eq!(starts(&event("DTSTART;TZID=Nowhere:20260701T100000"), "2026-07-01", "2026-07-02"), ["2026-07-01T10:00"]);
    }

    #[test]
    fn lines_folded_anyhow() {
        let ics = event("DTSTART:20261226T100000\nLOCATION:Kadıköy\\; Moda\\\\1");
        let want = Calendar::parse(ics.as_bytes()).events_between(at("2026-12-26"), at("2026-12-27"), &zones);
        assert_eq!(want[0].place, "Kadıköy; Moda\\1");
        for ending in ["\n", "\r", "\r\n"] {
            for width in [1, 2, 7, 75] {
                let mut folded = Vec::new();
                for line in ics.lines() {
                    for (i, c) in line.as_bytes().chunks(width).enumerate() { if i > 0 { folded.extend(ending.bytes()); folded.push(if i % 2 == 0 { b' ' } else { b'\t' }); } folded.extend(c); }
                    folded.extend(ending.bytes());
                }
                assert_eq!(Calendar::parse(&folded).events_between(at("2026-12-26"), at("2026-12-27"), &zones), want, "{ending:?} {width}");
            }
        }
    }

    #[test]
    fn hostile_files_end_soon() {
        let clock = std::time::Instant::now();
        let ask = |ics: &str, from: &str, to: &str| Calendar::parse(ics.as_bytes()).events_between(at(from), at(to), &zones).len();
        let mut many = String::from("BEGIN:VCALENDAR\n");
        for i in 0..20_000 { many += &format!("BEGIN:VEVENT\nUID:{i}\nDTSTART:00010101T000000\nRRULE:FREQ=DAILY;COUNT=4000000000;BYDAY=MO;BYMONTHDAY=31;BYMONTH=2\nEND:VEVENT\n"); }
        many += "BEGIN:VEVENT\nUID:real\nDTSTART:20261226T100000\nEND:VEVENT\n";
        assert_eq!(ask(&many, "2026-12-26", "2026-12-27"), 1);
        assert_eq!(ask(&event("DTSTART:20200101T000000\nRRULE:FREQ=DAILY"), "0001-01-01", "9999-12-31"), MAX_FOUND);
        assert!(ask(&event("DTSTART:20200101T000000\nRRULE:FREQ=YEARLY;INTERVAL=99999999999999;BYDAY=MO,TU"), "2020-01-01", "9999-12-31") < 200);
        let zone = format!("BEGIN:VTIMEZONE\nTZID:z\n{}END:VTIMEZONE\n", "BEGIN:STANDARD\nDTSTART:16010101T000000\nTZOFFSETFROM:+0100\nTZOFFSETTO:+0200\nRRULE:FREQ=DAILY\nEND:STANDARD\n".repeat(500));
        Calendar::parse(wrap(&zone.repeat(50)).as_bytes());
        Calendar::parse("BEGIN:VEVENT\n".repeat(200_000).as_bytes());
        Calendar::parse(format!("SUMMARY:{}", " \n a".repeat(1_000_000)).as_bytes());
        Calendar::parse(event(&format!("DTSTART:20261226\nEXDATE:{}", "20261226,".repeat(300_000))).as_bytes());
        assert!(clock.elapsed().as_secs() < 5, "{:?}", clock.elapsed());
    }
}
