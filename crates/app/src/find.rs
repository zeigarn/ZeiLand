// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! What the search finds, best first: programs, open windows, sums, settings, things to do, files, the web.
use std::path::PathBuf;

use zei_core::{Color, rgb, text::score};
use zei_gfx::icon;

use crate::{cx::{Action, Cx}, tr};

#[derive(Clone, Debug, PartialEq)]
pub enum Face { App(String), File(String), Glyph(char, Color), Sign(&'static str) }

#[derive(Clone, Debug, PartialEq)]
pub enum Run {
    App(String), Window(isize), Open(String), Copy(String), Command(&'static str), Timer(u64), Task(String),
    /// An emoji or a sign, typed where the user was; copied with Ctrl.
    Type(String),
    /// Closes all windows of a program, or ends it.
    Quit { app: String, force: bool },
    /// Percent of loudness, or of light.
    Sound(u8), Light(u8),
    /// A page of our own settings, or a search in them.
    Page(crate::settings_ui::Page), Setting(String),
    /// Windows that belong together: brings them back, or keeps those that are open now.
    Set(String), KeepSet(String),
    /// "off", "sleep" or "restart", and in how many seconds.
    Later(&'static str, u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group { Best, Apps, Windows, Actions, Settings, Symbols, Files, Web }

impl Group {
    pub fn name(self) -> &'static str {
        match self {
            Group::Best => tr("En iyi sonuç", "Top hit"), Group::Apps => tr("Uygulamalar", "Apps"), Group::Windows => tr("Açık pencereler", "Open windows"),
            Group::Actions => tr("Eylemler", "Actions"), Group::Settings => tr("Ayarlar", "Settings"), Group::Symbols => tr("Emoji ve simgeler", "Emoji and symbols"), Group::Files => tr("Dosyalar", "Files"), Group::Web => tr("Web", "Web"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hit { pub title: String, pub sub: String, pub face: Face, pub group: Group, pub score: f32, pub run: Run }

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mode { #[default] All, Apps, Files, Actions, Symbols }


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
        told(cx, q, &mut hits);
        if q.chars().count() > 2 { for (s, x) in zei_brain::symbols::find(q, !crate::english(), 2) { if s > 60.0 { hits.push(sign(x, s * 0.45)); } } }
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

fn sign(s: &'static zei_brain::symbols::Symbol, score: f32) -> Hit { Hit { title: s.name(!crate::english()).into(), sub: tr("Yaz", "Type").into(), face: Face::Sign(s.text), group: Group::Symbols, score, run: Run::Type(s.text.into()) } }

/// Sites that can be asked directly: the short word, a space, and what to look for.
const SITES: &[(&[&str], &str, &str)] = &[
    (&["yt", "youtube"], "YouTube", "https://www.youtube.com/results?search_query="), (&["w", "vp", "wiki"], "Vikipedi", "https://tr.wikipedia.org/w/index.php?search="),
    (&["gh", "github"], "GitHub", "https://github.com/search?q="), (&["harita", "map", "maps"], "Google Haritalar", "https://www.google.com/maps/search/"),
    (&["cevir", "ceviri", "translate"], "Google Çeviri", "https://translate.google.com/?sl=auto&tl=tr&op=translate&text="), (&["resim", "img", "gorsel"], "Google Görseller", "https://www.google.com/search?udm=2&q="),
];

/// Short orders: "kapat brave", "zorla kapat ...", "ses 40", "parlaklık 60", "yt ...", and our own settings.
fn told(cx: &Cx, q: &str, hits: &mut Vec<Hit>) {
    let plain = zei_core::text::folded(q);
    let words: Vec<&str> = plain.split_whitespace().collect();
    if let [what, n] = words.as_slice() && let Ok(n) = n.trim_matches('%').parse::<u8>() && n <= 100 {
        let hit = |title: &str, glyph: char, run: Run| Hit { title: format!("{title} {}", crate::widgets::percent(n as f64)), sub: tr("Ayarla", "Set").into(), face: Face::Glyph(glyph, rgb(0x0A84FF)), group: Group::Best, score: 310.0, run };
        if ["ses", "volume", "vol", "sound"].contains(what) { hits.push(hit(tr("Ses", "Volume"), icon::SPEAKER_HIGH, Run::Sound(n))); }
        if ["parlaklik", "isik", "brightness"].contains(what) && !cx.services.monitors.is_empty() { hits.push(hit(tr("Parlaklık", "Brightness"), icon::SUN, Run::Light(n))); }
    }
    if let Some((first, rest)) = q.split_once(' ') && !rest.trim().is_empty() {
        let first = zei_core::text::folded(first);
        if let Some((_, name, url)) = SITES.iter().find(|s| s.0.contains(&first.as_str())) {
            hits.push(Hit { title: rest.trim().into(), sub: format!("{name} · {}", tr("Ara", "Search")), face: Face::Glyph(icon::GLOBE, rgb(0x0A84FF)), group: Group::Web, score: 260.0, run: Run::Open(format!("{url}{}", encode(rest.trim()))) });
        }
    }
    // "30 dk sonra kapat", "uyut 1 saat"
    const LATER: [(&str, &str); 8] = [("kapat", "off"), ("kapan", "off"), ("shutdown", "off"), ("off", "off"), ("uyut", "sleep"), ("uyu", "sleep"), ("sleep", "sleep"), ("restart", "restart")];
    if words.len() > 1 && let Some((word, what)) = LATER.iter().find(|l| words.contains(&l.0)) {
        let rest = words.iter().filter(|w| *w != word && !["sonra", "icinde", "bilgisayari", "pc", "in", "after", "shut"].contains(w)).copied().collect::<Vec<_>>().join(" ");
        if let Some(t) = zei_brain::when::timer(&rest) {
            hits.push(Hit { title: format!("{} {}", zei_brain::when::length(t.as_secs() as i64, !crate::english()), match *what { "off" => tr("sonra kapat", "then shut down"), "sleep" => tr("sonra uyut", "then sleep"), _ => tr("sonra yeniden başlat", "then restart") }), sub: tr("Bir dakika kala haber verir", "Says so a minute before").into(), face: Face::Glyph(icon::POWER, rgb(0xFF453A)), group: Group::Best, score: 340.0, run: Run::Later(what, t.as_secs()) });
        }
    }
    // The order may stand before or after the name.
    const END: [&str; 5] = ["kapat", "bitir", "kill", "quit", "close"];
    if words.len() > 1 && let Some(at) = words.iter().position(|w| END.contains(w)) && (at == words.len() - 1 || at == 0 || words[0] == "zorla") {
        let force = words.contains(&"zorla") || matches!(words[at], "bitir" | "kill");
        let name = words.iter().filter(|w| !END.contains(w) && **w != "zorla").copied().collect::<Vec<_>>().join(" ");
        let mut seen: Vec<&str> = vec![];
        for w in &cx.windows.list {
            if seen.contains(&w.app.as_str()) { continue; }
            seen.push(&w.app);
            let app = cx.app_name(&w.app);
            let Some(s) = zei_core::text::score(&name, &app).filter(|_| !name.is_empty()) else { continue };
            let n = cx.windows.of(&w.app).count();
            let sub = if force { tr("Zorla kapat; kaydedilmeyen işler gider", "Force quit; unsaved work is lost").to_owned() } else if n > 1 { format!("{} ({n})", tr("Bütün pencerelerini kapat", "Close all its windows")) } else { tr("Kapat", "Close").into() };
            hits.push(Hit { title: app, sub, face: Face::App(w.app.clone()), group: Group::Best, score: 150.0 + s, run: Run::Quit { app: w.app.clone(), force } });
        }
    }
    let set = |title: String, sub: &str, score: f32, run: Run| Hit { title, sub: sub.into(), face: Face::Glyph(icon::LAYOUT, rgb(0x0A84FF)), group: Group::Actions, score, run };
    for s in &cx.settings.sets {
        let named = words.first().filter(|w| ["duzen", "layout"].contains(w)).map(|_| words[1..].join(" "));
        if let Some(k) = score(named.as_deref().filter(|n| !n.is_empty()).unwrap_or(q), &s.name).or((named.as_deref() == Some("")).then_some(150.0)) { hits.push(set(s.name.clone(), tr("Pencere düzenini aç", "Open this set of windows"), k * 1.02, Run::Set(s.name.clone()))); }
    }
    // "düzen kaydet iş"
    if let [a, b, _, ..] = words.as_slice() && (["duzen", "layout"].contains(a) && ["kaydet", "save"].contains(b) || ["kaydet", "save"].contains(a) && ["duzen", "layout"].contains(b)) {
        let name = q.split_whitespace().skip(2).collect::<Vec<_>>().join(" ");
        hits.push(set(name.clone(), tr("Açık pencereleri bu adla kaydet", "Keep the open windows under this name"), 330.0, Run::KeepSet(name)));
    }
    for (page, glyph, color, turkish, english) in crate::settings_ui::PAGES {
        if let Some(s) = [turkish, english].iter().filter_map(|n| score(q, n)).reduce(f32::max) {
            hits.push(Hit { title: tr(turkish, english).into(), sub: tr("ZeiLand ayarı", "ZeiLand setting").into(), face: Face::Glyph(glyph, rgb(color)), group: Group::Settings, score: s * 0.62, run: Run::Page(page) });
        }
    }
    if plain.chars().count() > 2 { hits.push(Hit { title: q.into(), sub: tr("ZeiLand ayarlarında ara", "Look in the ZeiLand settings").into(), face: Face::Glyph(icon::GEAR_SIX, rgb(0x8E8E93)), group: Group::Settings, score: 2.0, run: Run::Setting(q.into()) }); }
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
        if let Some(s) = e.start && !e.name().is_empty() {
            let day = s.date.near(now.date, turkish);
            let time = if e.all_day { String::new() } else { format!(" {}", s.clock(true)) };
            hits.push(Hit { title: e.name().to_owned(), sub: format!("{} · {day}{time}", if e.is_task() { tr("Görev ekle", "Add task") } else { tr("Takvime ekle", "Add to calendar") }), face: Face::Glyph(icon::CALENDAR_DOTS, rgb(0xFF453A)), group: Group::Actions, score: 60.0, run: Run::Task(q.into()) });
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
    ("drawer", icon::ARROW_LINE_DOWN, 0x5E5CE6, "Çekmece", "Drawer", "terminal quake asagi"),
    ("arrange", icon::LAYOUT, 0x0A84FF, "Pencereleri yan yana diz", "Windows side by side", "duzenle tile sirala yerlestir"),
    ("reopen", icon::CLOCK_COUNTER_CLOCKWISE, 0x5E5CE6, "Son kapananı aç", "Open what was closed last", "geri kapanan undo"),
    ("cards", icon::CARDS, 0xFFCC00, "Masaüstü kartları", "Desktop cards", "widget arac kart ekle not"),
    ("wallpaper", icon::IMAGE, 0x64D2FF, "Sıradaki duvar kâğıdı", "Next wallpaper", "duvar kagidi arka plan resim background"),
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
        Run::Type(t) => write(cx, t, other),
        Run::Quit { app, force } => for (h, pid) in cx.windows.of(app).map(|w| (w.hwnd, zei_shell::windows::ending(w.hwnd))).collect::<Vec<_>>() {
            if crate::host::on_stage() { continue; }
            match pid { Some(p) if *force => zei_shell::windows::end_process(p), _ => zei_shell::windows::close(h) }
        },
        Run::Sound(n) => cx.services.set_volume(*n as f32 / 100.0),
        Run::Light(n) => for m in cx.services.monitors.clone() { cx.services.set_brightness(&m.id, *n); },
        Run::Page(p) => crate::settings_ui::open_at(cx, *p),
        Run::Set(n) => crate::keep::open_set(cx, n),
        Run::KeepSet(n) => crate::keep::keep_set(cx, n),
        Run::Later(what, s) => crate::services::plan(cx, what, *s),
        Run::Setting(q) => { cx.settings_find = Some(q.clone()); crate::services::open_settings(cx); }
    }
}


/// Types an emoji where the user was, once the search is out of the way; or copies it.
pub fn write(cx: &mut Cx, text: &str, copy: bool) {
    cx.settings.symbols.retain(|s| s != text);
    cx.settings.symbols.insert(0, text.to_owned());
    cx.settings.symbols.truncate(36);
    cx.save();
    if copy { return crate::clip_text::set(text); }
    if crate::host::on_stage() { return; }
    let text = text.to_owned();
    zei_shell::util::worker("type", move || { std::thread::sleep(std::time::Duration::from_millis(160)); if !crate::services::is_guarded(unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() }.0 as isize) { zei_shell::keys::write(&text); } });
}

#[cfg(test)]
mod tests {
    #[test]
    fn addresses() { assert_eq!(super::encode("çay & 1+1"), "%C3%A7ay+%26+1%2B1"); }
}
