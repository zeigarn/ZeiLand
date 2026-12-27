// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Nonsense for every parser: random bytes, shuffled words, torn files. The numbers come from a fixed seed, so a failure
//! comes back on the next run. Nothing may panic, hang or grow.

use std::time::{Duration, Instant};
use zei_brain::{calc, codes, ics, kinds, pages, tasks, weather, when};
use when::LocalTime;

struct Dice(u64);
impl Dice {
    fn roll(&mut self) -> u64 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) }
    fn below(&mut self, n: usize) -> usize { (self.roll() >> 33) as usize % n.max(1) }
    fn pick<'a, T: ?Sized>(&mut self, list: &[&'a T]) -> &'a T { list[self.below(list.len())] }
    fn bytes(&mut self, max: usize) -> Vec<u8> { (0..self.below(max)).map(|_| self.roll() as u8).collect() }
    /// Changes, doubles, drops or cuts a few bytes.
    fn hurt(&mut self, text: &[u8]) -> Vec<u8> {
        let mut b = text.to_vec();
        for _ in 0..1 + self.below(6) {
            if b.is_empty() { break; }
            let (i, j) = (self.below(b.len()), self.below(b.len()));
            match self.below(6) {
                0 => b[i] = self.roll() as u8, 1 => { b.remove(i); } 2 => b.insert(i, b[j]), 3 => b.truncate(i.max(1)),
                4 => { let piece = b[i.min(j)..i.max(j)].to_vec(); if b.len() < 20_000 { b.splice(i..i, piece); } }
                _ => b[i] = *self.pick(&[b"0", b"9", b"-", b":", b";", b"=", b",", b"\n", b" ", b"\\", b"\"", b"Z"]).first().unwrap(),
            }
        }
        b
    }
}

const WORDS: &[&str] = &["yarın", "bugün", "tomorrow", "cuma", "friday", "haftaya", "next", "salı", "sat", "sun", "15", "9", "24", "31", "2026", "0", "99999", "999999", "ocak", "january", "feb", "şubat", "'", "'da", "'ün", "de", "at", "on", "in", "for", "saat", "dk", "gün", "sonra", "ago",
    ":", ".", ",", "-", "/", "(", ")", "+", "*", "x", "^", "%", "!", "=", "?", "of", "@", "#", "$", "₺", "am", "pm", "buçuk", "yarım", "half", "past", "quarter", "to", "kala", "geçe", "km", "mil", "kg", "f", "°", "²", "sqrt", "kök", "sin", "pi", "e", "e5", "bin", "milyon", "usd", "tl", "kaç", "how", "many",
    "yüzde", "kaçı", "kod", "code", "şifre", "G", "timer", "a", "an", "every", "her", "ayın", "'inde", "the", "st", "th", "Kadıköy", "İ", "ı", "\u{307}", "\u{200b}", "\u{202f}", "👍🏽", "٣", "½", "0x", "ff", "1e", "bir", "on", "beş", "gece", "yarısı", "night", "noon", "ile", "kadar", "until", "from", "between", "and",
    "indirim", "off", "mod", "'in", "karesi", "is", "what", "percent", "\n", "\t", "  "];

fn zones(name: &str, utc: i64) -> Option<i32> { match name { "" => Some(10_800), "odd" => Some((utc % 100_000) as i32 * if utc % 2 == 0 { 1 } else { -1 }), "huge" => Some(i32::MAX), _ => None } }

fn everything(text: &str) {
    let clock = Instant::now();
    for now in [LocalTime::parse("2026-12-26T14:00").unwrap(), LocalTime::from_seconds(i64::MIN), LocalTime::from_seconds(i64::MAX)] {
        for turkish in [true, false] {
            let e = when::quick_add(text, now, turkish);
            assert!(e.minutes.is_none_or(|m| (1..=366 * 1440).contains(&m)) && (!e.all_day || e.start.is_some_and(|s| s == s.midnight())), "{text:?} {e:?}");
            assert!(e.title.len() <= text.len() && !e.title.contains("  ") && e.title.trim() == e.title, "{text:?} {e:?}");
            if let Some(s) = e.start { s.from_now(now, turkish); s.date.near(now.date, turkish); assert_eq!(LocalTime::parse(&s.iso()), Some(s)); }
        }
    }
    for turkish in [true, false] {
        if let Some(a) = calc::calculate(text, turkish) { assert!(a.value.is_finite() && !a.text.is_empty() && !a.plain.is_empty() && a.text.len() < 120, "{text:?} {a:?}"); }
        if let Some(x) = calc::exchange(text, turkish) { assert!(x.from != x.to && x.amount.is_finite()); x.answer(&calc::Rates { base: "USD".into(), rates: [("TRY".into(), 42.0), ("EUR".into(), 1e-300)].into(), ..Default::default() }, turkish); }
        pages::find(text, turkish, 5);
        weather::town_url(text, turkish);
    }
    if let Some(d) = when::timer(text) { assert!(d >= Duration::from_secs(1) && d < Duration::from_secs(360_000)); }
    when::time_of_day(text);
    if let Some(c) = codes::login_code(text) { assert!((4..=8).contains(&c.len()) && c.bytes().all(|b| b.is_ascii_digit()), "{text:?} {c}"); }
    kinds::kind(text);
    kinds::colour(text);
    for max in [0, 1, 5, 80] { assert!(kinds::preview(text, max).chars().count() <= max, "{text:?}"); }
    let _ = (weather::parse(text), weather::parse_towns(text), calc::Rates::parse(text), LocalTime::parse(text), when::Date::parse(text));
    if let Ok(b) = tasks::Book::load(text) { let again = tasks::Book::load(&b.save()).unwrap(); assert!(again.tasks == b.tasks && again.events == b.events, "{text:?}"); }
    assert!(clock.elapsed() < Duration::from_secs(1), "{:?} for {text:?}", clock.elapsed());
}

/// Runs until the time is up or the rounds are done, whichever is first, so slow machines do not wait. FUZZ=5 in the
/// environment rolls other dice than usual.
fn rounds(seed: u64, n: usize, mut f: impl FnMut(&mut Dice)) {
    let other = std::env::var("FUZZ").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
    let (mut dice, clock) = (Dice(seed ^ other.wrapping_mul(0x9e37_79b9_7f4a_7c15)), Instant::now());
    for _ in 0..n { if clock.elapsed() > Duration::from_secs(4) { break; } f(&mut dice); }
}

#[test]
fn random_bytes() {
    rounds(0x9e37_79b9_7f4a_7c15, 20_000, |d| { let b = d.bytes(200); everything(&String::from_utf8_lossy(&b)); });
    rounds(7, 20_000, |d| { let s: String = (0..d.below(60)).map(|_| char::from_u32(d.below(0x3000) as u32).unwrap_or(' ')).collect(); everything(&s); });
    rounds(11, 40_000, |d| { let s: String = (0..d.below(40)).map(|_| (32 + d.below(95) as u8) as char).collect(); everything(&s); });
}

#[test]
fn shuffled_words() {
    rounds(3, 120_000, |d| {
        let mut s = String::new();
        for _ in 0..1 + d.below(12) { s += d.pick(WORDS); if d.below(3) > 0 { s.push(' '); } }
        everything(&s);
    });
    rounds(5, 300, |d| { let s: String = (0..3000).map(|_| d.pick(WORDS)).collect(); everything(&s); });
}

#[test]
fn torn_json() {
    let book = r#"{"version":1,"tasks":[{"id":1,"title":"süt","due":"2026-12-26T15:00","done":true,"done_at":"2026-12-26T15:00"},{"id":2,"title":"x"}],"events":[{"id":3,"title":"y","start":"2026-12-27","all_day":true,"minutes":60}]}"#;
    let sky = r#"{"current":{"time":"2026-12-26T14:15","temperature_2m":9.4,"weather_code":61},"hourly":{"time":["2026-12-26T14:00"],"temperature_2m":[1e39]},"daily":{"time":["2026-12-26"],"temperature_2m_max":[10],"temperature_2m_min":[5],"sunrise":["x"]}}"#;
    for json in [book, sky] { rounds(13, 20_000, |d| { let b = d.hurt(json.as_bytes()); everything(&String::from_utf8_lossy(&b)); }); }
    // Brackets as deep as a file can hold.
    for open in ["[", "{\"a\":", "{\"tasks\":["] { everything(&open.repeat(100_000 / open.len())); }
}

#[test]
fn torn_calendars() {
    const NAMES: &[&str] = &["BEGIN:VEVENT", "END:VEVENT", "BEGIN:VTIMEZONE", "END:VTIMEZONE", "BEGIN:STANDARD", "END:STANDARD", "BEGIN:DAYLIGHT", "END:DAYLIGHT", "BEGIN:VCALENDAR", "END:VCALENDAR", "BEGIN:VALARM", "UID:1", "UID:2", "SUMMARY:a\\nb\\", "TZID:z", "TZID:odd",
        "DTSTART:20261226T100000", "DTSTART;TZID=z:20260326T020000", "DTSTART;TZID=odd:20260326T020000", "DTSTART;TZID=huge:20260326T020000Z", "DTSTART;VALUE=DATE:00010101", "DTSTART:99991231T235959", "DTEND:20261226T110000Z", "DTEND:19000101", "DURATION:P99999999W", "DURATION:-PT5M",
        "EXDATE:20261226T100000,20261227", "RDATE:20261230,99991231", "RECURRENCE-ID:20261226T100000", "STATUS:CANCELLED", "SEQUENCE:5", "TZOFFSETFROM:+0200", "TZOFFSETTO:-2359", "TZOFFSETTO:+0300", " folded", "\tfolded", "DTSTART", ";;;:::", "\"", "DTSTART;TZID=\"z:20261226"];
    const RULES: &[&str] = &["FREQ=DAILY", "FREQ=WEEKLY", "FREQ=MONTHLY", "FREQ=YEARLY", "FREQ=SECONDLY", "INTERVAL=0", "INTERVAL=2", "INTERVAL=99999999999", "COUNT=3", "COUNT=4294967295", "UNTIL=20270101", "UNTIL=00010101T000000Z", "BYDAY=MO,-1SU,53FR", "BYDAY=5MO", "BYDAY=ğ", "BYDAY=1", "BYMONTHDAY=31,-31,0", "BYMONTH=2,13,-1", "BYSETPOS=-1,1,366", "BYYEARDAY=366,-366", "WKST=SU", "="];
    let whole = "BEGIN:VCALENDAR\r\nBEGIN:VTIMEZONE\r\nTZID:z\r\nBEGIN:STANDARD\r\nDTSTART:16010101T030000\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\nRRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=10\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\nBEGIN:VEVENT\r\nUID:1\r\nDTSTART;TZID=z:20260701T100000\r\nDURATION:PT1H\r\nRRULE:FREQ=MONTHLY;COUNT=8;BYDAY=WE;BYSETPOS=1\r\nEXDATE;TZID=z:20260805T100000\r\nSUMMARY:Görüşme\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let ask = |b: &[u8]| {
        let clock = Instant::now();
        let cal = ics::Calendar::parse(b);
        for (from, to) in [("2026-12-01", "2027-02-01"), ("0001-01-01", "9999-12-31"), ("2026-12-26", "2026-12-26")] {
            let (from, to) = (LocalTime::parse(from).unwrap(), LocalTime::parse(to).unwrap());
            let all = cal.events_between(from, to, &zones);
            assert!(all.len() <= 5000 && all.iter().all(|o| o.start < to && o.end >= o.start && (o.end > from || o.start >= from)));
        }
        assert!(clock.elapsed() < Duration::from_secs(4), "{:?}\n{}", clock.elapsed(), String::from_utf8_lossy(b));
    };
    for end in 0..whole.len() { ask(&whole.as_bytes()[..end]); }
    rounds(17, 4000, |d| { let b = d.hurt(whole.as_bytes()); ask(&b); });
    rounds(19, 1500, |d| {
        let mut s = String::new();
        for _ in 0..d.below(60) {
            if d.below(4) == 0 { s += "RRULE:"; for _ in 0..1 + d.below(5) { s += d.pick(RULES); s.push(';'); } } else { s += d.pick(NAMES); }
            s += d.pick(&["\r\n", "\n", "\r"]);
        }
        ask(s.as_bytes());
    });
    rounds(23, 3000, |d| { let b = d.bytes(2000); ask(&b); });
}
