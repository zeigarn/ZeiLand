// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! What the day holds: the weather, calendars from the web, the user's own entries and tasks, and the bell for them.
//! Asked for on the web are only the addresses the user gave (calendars), the place chosen (weather) and, once somebody
//! turns money into another currency, the rates of the day.
use std::{cell::{Cell, RefCell}, collections::{HashMap, HashSet}, path::PathBuf, sync::Arc, time::{Duration, Instant}};

use windows::{Win32::{Foundation::SYSTEMTIME, Globalization::ucal_getWindowsTimeZoneID, System::Time::*}, core::PCWSTR};
use zei_brain::{calc::Rates, ics::Calendar, tasks::Book, weather::{self, Forecast, Town}, when::{Date, LocalTime}};
use zei_core::Settings;
use zei_gfx::icon;
use zei_machine::http;

use crate::{cx::{Action, Cx}, island::{Face, Notice}, tr, widgets::*};

pub enum News { Weather(Result<Forecast, ()>), Towns(String, Vec<Town>), Calendar(String, Option<Calendar>), Rates(Option<Rates>) }

/// Something in the calendar, wherever it comes from.
#[derive(Clone, PartialEq, Debug)]
pub struct Entry { pub title: String, pub place: String, pub link: String, pub start: LocalTime, pub end: LocalTime, pub all_day: bool, /** Our own ones can be taken out again. */ pub own: Option<u64>, /** Which calendar, for its colour. */ pub from: usize }

type Post = Arc<dyn Fn(News) + Send + Sync>;

pub struct Agenda {
    post: Post,
    file: PathBuf,
    pub book: Book,
    /// The file could not be read: it is left alone and nothing is written over it.
    pub damaged: bool,
    pub forecast: Option<Forecast>,
    place: Option<(f64, f64)>, ask_weather: Option<Instant>, got_weather: Option<Instant>,
    pub towns: Vec<Town>, pub towns_for: String,
    /// By address.
    calendars: HashMap<String, Source>, order: Vec<String>,
    /// What lies between two days, worked out once.
    seen: RefCell<Option<((Date, Date), Arc<[Entry]>)>>,
    /// What begins next, or began a moment ago. As of the last ring.
    pub next: Option<Entry>,
    pub rates: Option<Rates>, asked_rates: Option<Instant>,
    /// Everything up to here has been rung for.
    rung: LocalTime,
    /// When the next bell is to be looked for, unless something changes before.
    look: Cell<Option<Instant>>,
    /// What was told of before it began, and so needs no word when it does.
    told: HashSet<(i64, String)>,
}

/// One calendar of the web.
struct Source { calendar: Option<Arc<Calendar>>, /** The last asking worked. */ ok: bool, heard: bool, ask: Instant, failed: u32 }

pub fn now() -> LocalTime { let n = crate::time::now(); LocalTime::new(Date::new(n.year, n.month, n.day).unwrap_or(Date::from_days(0)), n.hour, n.minute).with_second(n.second) }

const WEATHER: Duration = Duration::from_secs(30 * 60);
const CALENDARS: Duration = Duration::from_secs(20 * 60);
const AGAIN: Duration = Duration::from_secs(4 * 60);

impl Agenda {
    pub fn new(data: &std::path::Path, post: impl Fn(News) + Send + Sync + 'static) -> Agenda {
        let file = data.join("agenda.json");
        let (text, damaged) = zei_core::read_own(&file, |t| Book::load(t).is_ok());
        let book = text.and_then(|t| Book::load(&t).ok()).unwrap_or_default();
        Agenda {
            post: Arc::new(post), file, book, damaged, forecast: None, place: None, ask_weather: None, got_weather: None, towns: vec![], towns_for: String::new(), calendars: HashMap::new(), order: vec![],
            seen: RefCell::default(), next: None, rates: None, asked_rates: None, rung: now(), look: Cell::new(None), told: HashSet::new(),
        }
    }

    /// The settings may name another place or other calendars.
    pub fn apply(&mut self, s: &Settings) {
        self.look.set(None);
        let place = s.weather_place.as_ref().map(|p| (p.latitude, p.longitude));
        if place != self.place { self.place = place; self.forecast = None; self.ask_weather = place.map(|_| Instant::now()); }
        if s.calendars != self.order {
            self.order = s.calendars.clone();
            self.calendars.retain(|k, _| s.calendars.contains(k));
            for c in &s.calendars { self.calendars.entry(c.clone()).or_insert_with(|| Source { calendar: None, ok: false, heard: false, ask: Instant::now(), failed: 0 }); }
            self.seen.take();
        }
    }

    /// Asks the web when it is time. Says when to come back.
    pub fn tick(&mut self) -> Option<Instant> {
        let now = Instant::now();
        if let Some((lat, lon)) = self.place && self.ask_weather.is_some_and(|t| t <= now) {
            self.ask_weather = Some(now + WEATHER);
            let post = self.post.clone();
            http::fetch(http::Request::new(weather::forecast_url(lat, lon, false)), move |r| post(News::Weather(r.ok().and_then(|b| weather::parse(&String::from_utf8_lossy(&b)).ok()).ok_or(()))));
        }
        for (url, source) in self.calendars.iter_mut().filter(|s| s.1.ask <= now) {
            source.ask = now + CALENDARS;
            let (post, url) = (self.post.clone(), url.clone());
            let request = http::Request { limit: 32 << 20, timeout: Duration::from_secs(60), ..http::Request::new(secure(&url)) };
            http::fetch(request, move |r| post(News::Calendar(url, r.ok().filter(|b| b.windows(15).take(4096).any(|w| w.eq_ignore_ascii_case(b"BEGIN:VCALENDAR"))).map(|b| Calendar::parse(&b)))));
        }
        self.calendars.values().map(|s| s.ask).chain(self.ask_weather).min()
    }

    pub fn heard(&mut self, n: News) {
        match n {
            News::Weather(Ok(f)) => { self.forecast = Some(f); self.got_weather = Some(Instant::now()); }
            News::Weather(Err(())) => {
                self.ask_weather = Some(Instant::now() + AGAIN);
                // Yesterday's weather is worse than none.
                if self.got_weather.is_none_or(|t| t.elapsed() > Duration::from_secs(3 * 3600)) { self.forecast = None; }
            }
            News::Towns(q, list) => { self.towns_for = q; self.towns = list; }
            News::Calendar(url, c) => if let Some(s) = self.calendars.get_mut(&url) {
                (s.ok, s.heard) = (c.is_some(), true);
                match c {
                    Some(c) => { s.calendar = Some(Arc::new(c)); s.failed = 0; }
                    // Longer and longer pauses: an address that is gone is not asked for all day.
                    None => { s.ask = Instant::now() + (AGAIN * (1 << s.failed.min(5))).min(Duration::from_secs(2 * 3600)); s.failed += 1; }
                }
                self.seen.take();
                self.look.set(None);
            },
            News::Rates(r) => if r.is_some() { self.rates = r; },
        }
    }

    pub fn find_town(&self, name: &str) {
        let (post, name) = (self.post.clone(), name.to_owned());
        http::fetch(http::Request::new(weather::town_url(&name, !crate::english())), move |r| if let Some(t) = r.ok().and_then(|b| weather::parse_towns(&String::from_utf8_lossy(&b)).ok()) { post(News::Towns(name, t)); });
    }

    /// Rates of the European Central Bank; the same for everyone, so asking tells nothing. New ones once in a while.
    pub fn want_rates(&mut self) {
        let old = if self.rates.is_some() { 6 * 3600 } else { 60 };
        if self.asked_rates.is_some_and(|t| t.elapsed().as_secs() < old) { return; }
        self.asked_rates = Some(Instant::now());
        let post = self.post.clone();
        http::fetch(http::Request::new("https://open.er-api.com/v6/latest/EUR"), move |r| post(News::Rates(r.ok().and_then(|b| Rates::parse(&String::from_utf8_lossy(&b))))));
    }

    /// The name of a calendar, and whether it could be read the last time. None before the first answer.
    pub fn calendar(&self, url: &str) -> Option<(String, bool)> { self.calendars.get(url).filter(|s| s.heard).map(|s| (s.calendar.as_ref().map(|c| c.name.clone()).unwrap_or_default(), s.ok)) }

    pub fn save(&self) {
        self.seen.take();
        self.look.set(None);
        zei_core::write_later(&self.file, self.book.save());
    }

    /// Everything from the first to the last day, both with all of it.
    pub fn between(&self, first: Date, last: Date) -> Arc<[Entry]> {
        if let Some((k, l)) = &*self.seen.borrow() && *k == (first, last) { return l.clone(); }
        let (from, to) = (LocalTime::new(first, 0, 0), LocalTime::new(last.plus(1), 0, 0));
        let mut all: Vec<Entry> = self.book.events_between(from, to).into_iter().map(|e| Entry { title: e.title.clone(), place: e.place.clone(), link: String::new(), start: e.start, end: e.end(), all_day: e.all_day, own: Some(e.id), from: 0 }).collect();
        for (i, url) in self.order.iter().enumerate() {
            let Some(c) = self.calendars.get(url).and_then(|c| c.calendar.as_ref()) else { continue };
            all.extend(c.events_between(from, to, &offset).into_iter().map(|o| Entry { title: o.title, place: o.place, link: o.link, start: o.start, end: o.end, all_day: o.all_day, own: None, from: i + 1 }));
        }
        all.sort_by(|a, b| (a.start.date.max(first), !a.all_day, a.start).cmp(&(b.start.date.max(first), !b.all_day, b.start)));
        let all: Arc<[Entry]> = all.into();
        *self.seen.borrow_mut() = Some(((first, last), all.clone()));
        all
    }
    /// Not to be mixed up with what the calendar on screen keeps ready.
    fn fresh(&self, first: Date, last: Date) -> Arc<[Entry]> { let kept = self.seen.take(); let all = self.between(first, last); *self.seen.borrow_mut() = kept; all }
}

pub fn on(all: &[Entry], day: Date) -> impl Iterator<Item = &Entry> {
    let (from, to) = (LocalTime::new(day, 0, 0), LocalTime::new(day.plus(1), 0, 0));
    all.iter().filter(move |e| e.start < to && (e.end > from || e.start >= from))
}

/// What to have in mind now: from three hours before it begins until ten minutes after.
fn next_up(all: &[Entry], now: LocalTime) -> Option<Entry> { all.iter().filter(|e| !e.all_day && e.end > now && e.start.plus(600) > now && e.start <= now.plus(3 * 3600)).min_by_key(|e| e.start).cloned() }

/// Calendars are private: never without encryption.
fn secure(url: &str) -> String {
    let bare = url.trim().split_once("://").map_or(url.trim(), |u| u.1);
    format!("https://{bare}")
}

/// Rings for what begins. Says when the next look is due.
pub fn ring(cx: &mut Cx) -> Option<Instant> {
    if cx.services.stage { return None; }
    // Asked for with every picture that moves, but working out calendars takes a moment. Never relied on for longer
    // than half a minute: the clock may be set.
    if let Some(t) = cx.agenda.look.get() && t > Instant::now() { return Some(t); }
    let now = now();
    let from = cx.agenda.rung;
    // The clock was set back, or the PC slept through it: only what is still news is told.
    let since = if from > now { now } else { from.max(now.plus(-15 * 60)) };
    cx.agenda.rung = now;
    let before = cx.settings.remind_minutes.unwrap_or(0) as i64 * 60;
    let mut told: Vec<Notice> = vec![];
    for t in cx.agenda.book.ringing(since, now) {
        let id = t.id;
        told.push(Notice::long("ring", Face::Glyph(icon::CHECK_CIRCLE, ORANGE), t.title.clone()).sub(tr("Görev", "Task")).seconds(3600.0)
            .button(tr("Yapıldı", "Done"), move |cx| { cx.agenda.book.toggle(id, self::now()); cx.agenda.save(); crate::services::stop_ringing(cx); })
            .button(tr("10 dk sonra", "In 10 min"), move |cx| { if let Some(t) = cx.agenda.book.task_mut(id) { t.due = Some(self::now().plus(600)); } cx.agenda.save(); crate::services::stop_ringing(cx); }));
    }
    let coming = cx.agenda.fresh(now.date, now.plus(before + 86_400).date);
    cx.agenda.next = next_up(&coming, now);
    if cx.settings.remind_minutes.is_some() {
        for e in coming.iter().filter(|e| !e.all_day) {
            // One that was added too late for the warning is told of as it begins.
            let due = |t: LocalTime| t > since && t <= now;
            let key = (e.start.seconds(), e.title.clone());
            if !due(e.start.plus(-before)) && !(due(e.start) && !cx.agenda.told.contains(&key)) { continue; }
            cx.agenda.told.retain(|t| t.0 > now.seconds() - 86_400);
            cx.agenda.told.insert(key);
            let mut sub = format!("{} · {}", e.start.clock(true), e.start.from_now(now, !crate::english()));
            if !e.place.is_empty() && !e.place.starts_with("http") { sub = format!("{sub} · {}", e.place); }
            let mut n = Notice::long("event", Face::Glyph(icon::CALENDAR_DOTS, colour(e.from)), e.title.clone()).sub(sub).seconds(30.0);
            if !e.link.is_empty() { let l = e.link.clone(); n = n.button(tr("Katıl", "Join"), move |cx| cx.act(Action::Open(l.clone()))); }
            told.push(n.button(tr("Tamam", "OK"), |_| {}));
        }
    }
    let rings = told.iter().any(|n| n.kind == "ring");
    for n in told { cx.island.tell(n); }
    if rings && cx.settings.timer_sound { crate::services::chime(); }

    // The next bell: a task's time, an entry's beginning less the warning.
    let next = cx.agenda.book.tasks.iter().filter(|t| !t.done && !t.all_day).filter_map(|t| t.due).chain(coming.iter().filter(|e| !e.all_day && cx.settings.remind_minutes.is_some()).flat_map(|e| [e.start.plus(-before), e.start])).filter(|t| *t > now).min();
    let wait = next.map_or(3600, |t| (t.seconds() - now.seconds()).clamp(1, 3600));
    let next = Instant::now() + Duration::from_secs(wait.min(30) as u64) + Duration::from_millis(50);
    cx.agenda.look.set(Some(next));
    Some(next)
}

/// One typed line becomes a task or an entry, whichever it reads like.
pub fn add_line(cx: &mut Cx, line: &str) {
    let mut e = zei_brain::when::quick_add(line, now(), !crate::english());
    let task = e.is_task();
    if task { e.title = std::mem::take(&mut e.whole); }
    let mut c = e.title.chars();
    e.title = c.next().map(|f| if f == 'i' && !crate::english() { 'İ'.to_string() } else { f.to_uppercase().collect() }).unwrap_or_default() + c.as_str();
    let (title, start) = (e.title.clone(), e.start);
    if task { cx.agenda.book.add(&title, start, e.all_day); } else { e.minutes.get_or_insert(60); cx.agenda.book.add_event(&e); }
    cx.agenda.save();
    let when = start.map_or(String::new(), |s| format!("{}{}", s.date.near(now().date, !crate::english()), if e.all_day { String::new() } else { format!(" {}", s.clock(true)) }));
    cx.island.tell(Notice::long("added", Face::Glyph(icon::CHECK_CIRCLE, GREEN), title).sub(format!("{} {when}", tr("Eklendi ·", "Added ·"))));
}

pub fn colour(from: usize) -> zei_core::Color { [ORANGE, BLUE, zei_core::rgb(0xA98BE0), GREEN, zei_core::rgb(0xFE809B), zei_core::rgb(0x17C7C2)][from % 6] }

pub fn sky(code: u8, day: bool) -> char {
    match weather::icon(code, day) {
        "SUN" => icon::SUN, "MOON_STARS" => icon::MOON_STARS, "CLOUD_SUN" => icon::CLOUD_SUN, "CLOUD_MOON" => icon::CLOUD_MOON, "CLOUD_FOG" => icon::CLOUD_FOG,
        "CLOUD_RAIN" => icon::CLOUD_RAIN, "CLOUD_SNOW" => icon::CLOUD_SNOW, "CLOUD_LIGHTNING" => icon::CLOUD_LIGHTNING, _ => icon::CLOUD,
    }
}
pub fn sky_colour(code: u8, day: bool, dark: bool) -> zei_core::Color {
    use weather::Sky::*;
    let c = match weather::sky(code) { Clear if day => zei_core::rgb(0xFFCC00), PartlyCloudy if day => zei_core::rgb(0xFFD84D), Clear | PartlyCloudy => zei_core::rgb(0xB9B4FF), Rain | Showers | Drizzle | FreezingRain => zei_core::rgb(0x5AC8FA), Snow | SnowShowers => zei_core::rgb(0xDFF3FF), Thunder | Hail => zei_core::rgb(0xFFB340), _ => zei_core::rgb(0xD8DCE4) };
    // On light glass the same colours, deeper.
    if dark { return c; }
    let k = if c.luminance() > 0.7 && c.r - c.b < 0.2 { 0.55 } else { 0.82 };
    zei_core::Color { r: c.r * k, g: c.g * k, b: c.b * k, a: 1.0 }
}

// ---- Time zones ----

/// Seconds east of Greenwich in a zone at a moment. Knows Windows' names, the usual ones ("Europe/Istanbul") and, for "",
/// this computer's own.
pub fn offset(zone: &str, utc: i64) -> Option<i32> {
    thread_local! { static KNOWN: RefCell<HashMap<String, Option<DYNAMIC_TIME_ZONE_INFORMATION>>> = RefCell::default(); }
    let info = KNOWN.with_borrow_mut(|k| k.entry(zone.to_owned()).or_insert_with(|| find_zone(zone)).to_owned())?;
    let t = LocalTime::from_seconds(utc);
    let (y, m, d) = t.date.ymd();
    let from = SYSTEMTIME { wYear: y as u16, wMonth: m as u16, wDayOfWeek: 0, wDay: d as u16, wHour: t.hour() as u16, wMinute: t.minute() as u16, wSecond: t.second() as u16, wMilliseconds: 0 };
    let mut to = SYSTEMTIME::default();
    unsafe { SystemTimeToTzSpecificLocalTimeEx(Some(&info), &from, &mut to).ok()?; }
    let there = LocalTime::new(Date::new(to.wYear as i32, to.wMonth as u32, to.wDay as u32)?, to.wHour as u32, to.wMinute as u32).with_second(to.wSecond as u32);
    Some((there.seconds() - t.seconds()) as i32)
}

fn find_zone(zone: &str) -> Option<DYNAMIC_TIME_ZONE_INFORMATION> {
    unsafe {
        if zone.is_empty() { let mut i = DYNAMIC_TIME_ZONE_INFORMATION::default(); GetDynamicTimeZoneInformation(&mut i); return Some(i); }
        let named = |name: &str| (0..).map_while(|n| { let mut i = DYNAMIC_TIME_ZONE_INFORMATION::default(); (EnumDynamicTimeZoneInformation(n, &mut i) == 0).then_some(i) }).find(|i| {
            let key = &i.TimeZoneKeyName;
            let key = String::from_utf16_lossy(&key[..key.iter().position(|c| *c == 0).unwrap_or(key.len())]);
            key.eq_ignore_ascii_case(name)
        });
        if let Some(i) = named(zone) { return Some(i); }
        let wide: Vec<u16> = zone.encode_utf16().chain([0]).collect();
        let (mut name, mut error) = ([0u16; 128], windows::Win32::Globalization::UErrorCode(0));
        let n = ucal_getWindowsTimeZoneID(PCWSTR(wide.as_ptr()).0, -1, name.as_mut_ptr(), name.len() as i32, &mut error);
        if error.0 > 0 || n <= 0 { return None; }
        named(&String::from_utf16_lossy(&name[..(n as usize).min(name.len())]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Asks the real services: `cargo test -p zeiland -- --ignored the_web`
    #[test]
    #[ignore]
    fn the_web_answers() {
        let folder = std::env::temp_dir().join(format!("zeiland web {}", std::process::id()));
        let (tell, told) = std::sync::mpsc::channel();
        let tell = std::sync::Mutex::new(tell);
        let mut a = Agenda::new(&folder, move |n| { let _ = tell.lock().unwrap().send(n); });
        let holidays = "webcal://calendar.google.com/calendar/ical/tr.turkish%23holiday%40group.v.calendar.google.com/public/basic.ics".to_owned();
        let gone = "https://calendar.google.com/calendar/ical/nobody-here/public/basic.ics".to_owned();
        a.apply(&Settings { weather_place: Some(zei_core::settings::Place { name: "İstanbul".into(), latitude: 41.0, longitude: 29.0 }), calendars: vec![holidays.clone(), gone.clone()], ..Settings::default() });
        assert!(a.calendar(&holidays).is_none(), "not asked yet");
        a.tick();
        a.want_rates();
        a.find_town("Şanlıurfa");
        let since = Instant::now();
        while since.elapsed().as_secs() < 25 && (a.forecast.is_none() || a.rates.is_none() || a.towns.is_empty() || a.calendar(&holidays).is_none() || a.calendar(&gone).is_none()) {
            if let Ok(n) = told.recv_timeout(Duration::from_secs(1)) { a.heard(n); }
        }
        let f = a.forecast.as_ref().expect("weather");
        println!("weather: {:.0}°, code {}, {} hours, {} days", f.now.temperature, f.now.code, f.hours.len(), f.days.len());
        println!("towns: {:?}", a.towns.iter().map(|t| format!("{} / {} / {}", t.name, t.region, t.country)).collect::<Vec<_>>());
        println!("1 USD = {:?} TRY, of {}", a.rates.as_ref().expect("rates").rate("USD", "TRY"), a.rates.as_ref().unwrap().date);
        let (name, ok) = a.calendar(&holidays).expect("calendar");
        assert!(ok && !name.is_empty());
        let from = now().date;
        println!("calendar “{name}”: {:?}", a.between(from, from.plus(120)).iter().map(|e| format!("{:?} {}", e.start.date, e.title)).collect::<Vec<_>>());
        assert_eq!(a.calendar(&gone).map(|c| c.1), Some(false));
        let (good, bad) = (a.calendars[&holidays].ask, a.calendars[&gone].ask);
        assert!(good > bad && a.tick().is_some(), "only the failed one is asked again soon");
    }
    fn at(s: &str) -> i64 { LocalTime::parse(s).unwrap().seconds() }
    #[test]
    fn zones() {
        assert_eq!(offset("Europe/Istanbul", at("2026-12-26T12:00")), Some(3 * 3600));
        assert_eq!(offset("Turkey Standard Time", at("2026-07-01T12:00")), Some(3 * 3600));
        assert_eq!((offset("Europe/Berlin", at("2026-12-26T12:00")), offset("Europe/Berlin", at("2026-07-01T12:00"))), (Some(3600), Some(7200)));
        assert_eq!(offset("America/New_York", at("2026-01-10T12:00")), Some(-5 * 3600));
        assert_eq!(offset("Nowhere/Land", 0), None);
        assert!(offset("", at("2026-07-01T12:00")).is_some());
    }
    #[test]
    fn addresses() { assert_eq!((secure("webcal://a.b/c.ics").as_str(), secure("http://a.b").as_str()), ("https://a.b/c.ics", "https://a.b")); }
}
