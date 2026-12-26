//! What the search finds, best first: programs, open windows, sums, settings, things to do, files, the web.
use std::path::PathBuf;

use zei_core::{Color, rgb, text::score};
use zei_gfx::icon;

use crate::{cx::{Action, Cx}, tr};

#[derive(Clone, Debug, PartialEq)]
pub enum Face { App(String), File(String), Glyph(char, Color) }

#[derive(Clone, Debug, PartialEq)]
pub enum Run {
    App(String), Window(isize), Open(String), Copy(String), Command(&'static str), Timer(u64), Task(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group { Best, Apps, Windows, Actions, Settings, Files, Web }

impl Group {
    pub fn name(self) -> &'static str {
        match self {
            Group::Best => tr("En iyi sonuç", "Top hit"), Group::Apps => tr("Uygulamalar", "Apps"), Group::Windows => tr("Açık pencereler", "Open windows"),
            Group::Actions => tr("Eylemler", "Actions"), Group::Settings => tr("Ayarlar", "Settings"), Group::Files => tr("Dosyalar", "Files"), Group::Web => tr("Web", "Web"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hit { pub title: String, pub sub: String, pub face: Face, pub group: Group, pub score: f32, pub run: Run }

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mode { #[default] All, Apps, Files, Actions }


pub fn search(cx: &mut Cx, query: &str, mode: Mode) -> Vec<Hit> {
    let q = query.trim();
    if q.is_empty() { return vec![]; }
    let mut hits: Vec<Hit> = vec![];
    if matches!(mode, Mode::All | Mode::Apps) {
        for a in &cx.apps.list {
            let Some(s) = score(q, &a.name).or_else(|| a.target.as_ref().and_then(|t| t.file_stem()).and_then(|n| score(q, &n.to_string_lossy())).map(|s| s * 0.7)) else { continue };
            // What is started often comes first among names that fit equally well.
            let used = cx.settings.launches.get(&a.id).copied().unwrap_or(0) as f32;
            hits.push(Hit { title: a.name.clone(), sub: if a.game { tr("Oyun", "Game") } else { tr("Uygulama", "App") }.into(), face: Face::App(a.id.clone()), group: Group::Apps, score: s + (used + 1.0).ln() * 6.0, run: Run::App(a.id.clone()) });
        }
    }
    if mode == Mode::All {
        for w in &cx.windows.list {
            let name = cx.app_name(&w.app);
            if let Some(s) = score(q, &w.title) { hits.push(Hit { title: w.title.clone(), sub: name, face: Face::App(w.app.clone()), group: Group::Windows, score: s * 0.75, run: Run::Window(w.hwnd) }); }
        }
    }
    if matches!(mode, Mode::All | Mode::Actions) {
        for (key, glyph, color, turkish, english, words) in COMMANDS {
            let name = tr(turkish, english);
            let s = [name, turkish, english].iter().filter_map(|n| score(q, n)).chain(words.split(' ').filter_map(|w| score(q, w).map(|s| s * 0.8))).fold(0.0, f32::max);
            if s > 0.0 { hits.push(Hit { title: name.into(), sub: tr("Eylem", "Action").into(), face: Face::Glyph(*glyph, rgb(*color)), group: Group::Actions, score: s * 0.85, run: Run::Command(key) }); }
        }
    }
    crate::services::find_more(cx, q, mode, &mut hits);
    if mode == Mode::All {
        understood(cx, q, &mut hits);
        let address = q.contains('.') && !q.contains(' ') && q.rsplit('.').next().is_some_and(|t| (2..=12).contains(&t.len()) && t.chars().all(|c| c.is_ascii_alphabetic())) || q.starts_with("http");
        if address { hits.push(Hit { title: q.into(), sub: tr("Siteyi aç", "Open website").into(), face: Face::Glyph(icon::GLOBE, rgb(0x0A84FF)), group: Group::Web, score: 78.0, run: Run::Open(if q.contains("://") { q.into() } else { format!("https://{q}") }) }); }
        hits.push(Hit { title: q.into(), sub: tr("Web'de ara", "Search the web").into(), face: Face::Glyph(icon::MAGNIFYING_GLASS, rgb(0x0A84FF)), group: Group::Web, score: 1.0, run: Run::Open(format!("{}{}", cx.settings.search_web, encode(q))) });
    }
    hits.sort_by(|a, b| b.score.total_cmp(&a.score));
    // The best one stands alone at the top, the rest by kind; within a kind the order stays.
    let mut kept: Vec<Hit> = vec![];
    let count = |kept: &Vec<Hit>, g: Group| kept.iter().filter(|h| h.group == g).count();
    for (i, mut h) in hits.into_iter().enumerate() {
        if i == 0 { h.group = Group::Best; kept.push(h); continue; }
        let most = match h.group { Group::Apps => if mode == Mode::Apps { 40 } else { 5 }, Group::Files => if mode == Mode::Files { 60 } else { 6 }, Group::Windows | Group::Settings => 3, Group::Actions => if mode == Mode::Actions { 40 } else { 3 }, _ => 2 };
        if count(&kept, h.group) < most { kept.push(h); }
    }
    let first = 1.min(kept.len());
    kept[first..].sort_by_key(|h| h.group);
    kept
}

/// What is not looked up but worked out: sums, money, timers, tasks; and Windows' settings by their names.
fn understood(cx: &mut Cx, q: &str, hits: &mut Vec<Hit>) {
    use zei_brain::{calc, pages, when};
    let turkish = !crate::english();
    let answer = |a: calc::Answer, icon: char, score: f32| Hit { sub: a.note.map_or(q.to_owned(), |n| format!("{q} · {n}")), title: a.text, face: Face::Glyph(icon, rgb(0xFF9F0A)), group: Group::Best, score, run: Run::Copy(a.plain) };
    let timer = when::timer(q);
    if let Some(x) = calc::exchange(q, turkish) {
        cx.agenda.want_rates();
        match cx.agenda.rates.as_ref().and_then(|r| x.answer(r, turkish)) {
            Some(a) => hits.push(answer(a, icon::CURRENCY_CIRCLE_DOLLAR, 300.0)),
            None => hits.push(Hit { title: tr("Kurlar alınıyor…", "Getting the rates…").into(), sub: q.into(), face: Face::Glyph(icon::CURRENCY_CIRCLE_DOLLAR, rgb(0xFF9F0A)), group: Group::Best, score: 300.0, run: Run::Copy(q.into()) }),
        }
    } else if let Some(a) = calc::calculate(q, turkish) { hits.push(answer(a, icon::CALCULATOR, if timer.is_some() { 120.0 } else { 300.0 })); }
    if let Some(t) = timer {
        let s = t.as_secs();
        hits.push(Hit { title: format!("{} · {}", tr("Zamanlayıcı", "Timer"), when::length(s as i64, turkish)), sub: tr("Başlat", "Start").into(), face: Face::Glyph(icon::TIMER, rgb(0xFF9F0A)), group: Group::Best, score: 290.0, run: Run::Timer(s) });
    }
    // "yarın 15'te dişçi": only when there is a day or an hour in it, so that plain words stay words.
    if q.contains(' ') {
        let now = crate::agenda::now();
        let e = when::quick_add(q, now, turkish);
        if let Some(s) = e.start && !e.title.is_empty() {
            let day = s.date.near(now.date, turkish);
            let time = if e.all_day { String::new() } else { format!(" {}", s.clock(true)) };
            hits.push(Hit { title: e.title, sub: format!("{} · {day}{time}", if e.all_day { tr("Görev ekle", "Add task") } else { tr("Takvime ekle", "Add to calendar") }), face: Face::Glyph(icon::CALENDAR_DOTS, rgb(0xFF453A)), group: Group::Actions, score: 60.0, run: Run::Task(q.into()) });
        }
    }
    for (s, p) in pages::find(q, turkish, 4) {
        hits.push(Hit { title: p.title(turkish).into(), sub: tr("Windows ayarı", "Windows setting").into(), face: Face::Glyph(page_icon(p.icon), rgb(0x5E5CE6)), group: Group::Settings, score: s * 0.8, run: Run::Open(p.uri.into()) });
    }
}

/// The brain names its icons; the font wants their places.
fn page_icon(name: &str) -> char { icon::ALL.iter().find(|i| i.0 == name).map_or(icon::GEAR_SIX, |i| i.1) }

/// For an address: letters, digits and a few signs as they are, everything else as %XX.
pub fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else if b == b' ' { "+".into() } else { format!("%{b:02X}") }).collect()
}

/// key, icon, colour, Turkish, English, more words
type Command = (&'static str, char, u32, &'static str, &'static str, &'static str);
pub const COMMANDS: &[Command] = &[
    ("lock", icon::LOCK, 0x8E8E93, "Kilitle", "Lock", "ekran lock kilit"),
    ("sleep", icon::MOON, 0x5E5CE6, "Uyut", "Sleep", "uyku sleep suspend"),
    ("restart", icon::ARROW_CLOCKWISE, 0xFF9F0A, "Yeniden başlat", "Restart", "reboot restart"),
    ("off", icon::POWER, 0xFF453A, "Bilgisayarı kapat", "Shut down", "shutdown kapat off"),
    ("sign-out", icon::SIGN_OUT, 0x8E8E93, "Oturumu kapat", "Sign out", "logout cikis"),
    ("dark", icon::CIRCLE_HALF, 0x3A3A3C, "Koyu / açık görünüm", "Dark / light mode", "tema theme dark light karanlik"),
    ("night", icon::SUN_HORIZON, 0xFF9F0A, "Gece ışığı", "Night light", "mavi blue"),
    ("work", icon::BRIEFCASE, 0x0A84FF, "Çalışma modu", "Work scene", "is mod odak focus"),
    ("game", icon::GAME_CONTROLLER, 0x30D158, "Oyun modu", "Game scene", "mod gaming"),
    ("evening", icon::MOON_STARS, 0xFF9F0A, "Akşam modu", "Evening scene", "mod gece aksam night"),
    ("mic", icon::MICROPHONE, 0xFF453A, "Mikrofonu aç / kapat", "Mute / unmute microphone", "mikrofon mute"),
    ("screenshot", icon::CAMERA, 0x30D158, "Ekran görüntüsü al", "Take a screenshot", "screenshot snip ekran"),
    ("bin", icon::TRASH, 0x8E8E93, "Geri dönüşüm kutusunu boşalt", "Empty the recycle bin", "cop trash bin"),
    ("desktop", icon::DESKTOP, 0x0A84FF, "Masaüstünü göster", "Show desktop", "minimize"),
    ("task-manager", icon::GAUGE, 0x30D158, "Görev yöneticisi", "Task manager", "taskmgr"),
    ("settings", icon::SLIDERS, 0x8E8E93, "ZeiLand ayarları", "ZeiLand settings", "zeiland ayar"),
];

pub fn run(cx: &mut Cx, hit: &Run, other: bool) {
    match hit {
        Run::App(id) if other => {
            if let Some(t) = cx.apps.by_id(id).and_then(|a| a.target.clone()) { cx.act(Action::OpenAsAdmin(t)); } else { cx.launch(id); }
        }
        Run::App(id) => cx.launch(id),
        Run::Window(h) => cx.act(Action::Activate(*h)),
        Run::Open(t) if other && !t.contains("://") => cx.act(Action::Reveal(PathBuf::from(t))),
        Run::Open(t) => cx.act(Action::Open(t.clone())),
        Run::Copy(t) => crate::clip_text::set(t),
        Run::Command(c) => crate::services::command(cx, c),
        Run::Timer(s) => crate::services::start_timer(cx, *s),
        Run::Task(line) => crate::agenda::add_line(cx, line),
    }
}


#[cfg(test)]
mod tests {
    #[test]
    fn addresses() { assert_eq!(super::encode("çay & 1+1"), "%C3%A7ay+%26+1%2B1"); }
}
