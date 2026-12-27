// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Plays the program on a stage: `--do="m 1280 1400; w 400; s 0 1200 2560 240 out.png"` moves a pretended pointer and
//! takes pictures of our windows over the wallpaper. Nothing shows on the real screen and nothing real is touched.
use std::{path::Path, time::{Duration, Instant}};

use zei_core::{Pixels, Rect, vec2};
use zei_shell::Win;

use crate::{cx::Cx, host::{self, KeyPress, Raw}, tr, ui::{Button, Pointer}};

pub struct Script { steps: std::vec::IntoIter<String>, pub next: Instant, at: (f32, f32), over: isize, down: bool, pub shots: Vec<(Rect, String)>, pub opens: Vec<String> }

impl Script {
    pub fn new(text: &str) -> Script {
        let steps: Vec<String> = text.split(';').map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect();
        Script { steps: steps.into_iter(), next: Instant::now() + Duration::from_millis(100), at: (0.0, 0.0), over: 0, down: false, shots: vec![], opens: vec![] }
    }

    /// Does what is due. True at the end.
    pub fn step(&mut self, windows: &[(isize, Rect, Rect)]) -> bool {
        while Instant::now() >= self.next {
            let Some(step) = self.steps.next() else { return true };
            let (what, rest) = step.split_once(' ').unwrap_or((&step, ""));
            let n: Vec<f32> = rest.split(' ').filter_map(|v| v.parse().ok()).collect();
            if let ("m", [x, y, ..]) = (what, n.as_slice()) {
                self.at = (*x, *y);
                host::AT.set(vec2(*x, *y));
                // As with Windows, the window it was pressed in keeps it until it is let go of.
                let over = if self.down { self.over } else { windows.iter().rev().find(|w| w.2.contains(vec2(*x, *y))).map_or(0, |w| w.0) };
                if over != self.over && self.over != 0 { host::push(Raw::Pointer(self.over, Pointer::Leave)); }
                self.over = over;
            }
            let area = windows.iter().find(|w| w.0 == self.over).map_or(Rect::ZERO, |w| w.1);
            let at = vec2(self.at.0 - area.x, self.at.1 - area.y);
            let point = |p: Pointer| host::push(Raw::Pointer(self.over, p));
            let last = windows.last().map_or(0, |w| w.0);
            match what { "d" => self.down = true, "u" => self.down = false, _ => {} }
            match what {
                "m" => point(Pointer::Move(at)),
                "d" => point(Pointer::Down(Button::Left, at)),
                "u" => point(Pointer::Up(Button::Left, at)),
                "c" => { point(Pointer::Down(Button::Left, at)); point(Pointer::Up(Button::Left, at)); }
                "r" => { point(Pointer::Down(Button::Right, at)); point(Pointer::Up(Button::Right, at)); }
                "z" => point(Pointer::Wheel(at, n.first().copied().unwrap_or(-1.0))),
                "k" => host::push(Raw::Key(last, KeyPress { code: n.first().copied().unwrap_or(0.0) as u16, ctrl: false, shift: false, alt: false })),
                "t" => for c in rest.chars() { host::push(Raw::Char(last, c)); },
                "o" => { self.opens.push(rest.to_owned()); return false; }
                "w" => { self.next = Instant::now() + Duration::from_millis(n.first().copied().unwrap_or(100.0) as u64); return false; }
                "s" => if let ([x, y, w, h], Some(file)) = (n.as_slice(), rest.rsplit(' ').next()) {
                    self.shots.push((zei_core::rect(*x, *y, *w, *h), file.to_owned()));
                    self.next = Instant::now() + Duration::from_millis(30);
                    return false;
                },
                _ => eprintln!("unknown step: {step}"),
            }
        }
        false
    }
}

/// Lays a window's picture over the stage.
pub fn lay(on: &mut Pixels, p: &Pixels, r: Rect) {
    let (ox, oy) = (r.x as i32, r.y as i32);
    for y in 0..p.h as i32 { for x in 0..p.w as i32 {
        let (tx, ty) = (x + ox, y + oy);
        if tx < 0 || ty < 0 || tx >= on.w as i32 || ty >= on.h as i32 { continue; }
        let a = p.at(x as u32, y as u32);
        if a == [0; 4] { continue; }
        let mut b = on.at(tx as u32, ty as u32);
        for c in 0..3 { b[c] = (a[c] as u32 + b[c] as u32 * (255 - a[3] as u32) / 255).min(255) as u8; }
        b[3] = 255;
        on.set(tx as u32, ty as u32, b);
    } }
}

pub fn save(stage: &Pixels, area: Rect, file: &str) {
    let area = area.intersect(&zei_core::rect(0.0, 0.0, stage.w as f32, stage.h as f32));
    let mut out = Pixels::new(area.w as u32, area.h as u32);
    for y in 0..out.h { for x in 0..out.w { let mut p = stage.at(x + area.x as u32, y + area.y as u32); p[3] = 255; out.set(x, y, p); } }
    if let Err(e) = zei_gfx::save_png(&out, Path::new(file)) { eprintln!("{file}: {e:?}"); }
}

/// A few open windows that are not there, so that pictures never show what the user has open.
pub fn pretend_windows(cx: &mut Cx) {
    let screen = cx.screens.first().map_or(0, |s| s.info.handle);
    let titles = [("Microsoft.Windows.Explorer", tr("Belgeler", "Documents")), ("Brave", tr("Yeni Sekme - Brave", "New Tab - Brave")), ("Brave", "ZeiLand - GitHub"), ("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", "PowerShell"), ("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", tr("notlar.txt", "notes.txt"))];
    cx.windows.list = titles.iter().enumerate().filter(|(_, t)| cx.apps.by_id(t.0).is_some()).map(|(i, t)| Win {
        hwnd: -(i as isize) - 10, title: t.1.into(), app: t.0.into(), program: None, pid: 0, minimized: false, screen,
    }).collect();
    // `--many`: a program with more windows than fit beside each other.
    if std::env::args().any(|a| a == "--many") { let w = cx.windows.list.iter().find(|w| w.app == "Brave").cloned(); cx.windows.list.extend(w.into_iter().flat_map(|w| (0..30).map(move |i| Win { hwnd: -100 - i, title: format!("{} {i}", w.title), ..w.clone() }))); }
    cx.windows.recent = cx.windows.list.iter().map(|w| w.hwnd).collect();
    cx.windows.active = cx.windows.recent.get(1).copied().unwrap_or(0);
}

pub fn pretend_jumps() -> zei_shell::jumps::Jumps {
    let jump = |title: &str, target: &str| zei_shell::jumps::Jump { title: title.into(), target: target.into(), arguments: String::new() };
    (vec![jump(tr("Yeni pencere", "New window"), "a.exe"), jump(tr("Yeni gizli pencere", "New private window"), "a.exe")],
     vec![jump(tr("bütçe.pdf", "budget.pdf"), r"C:\Windows\a.pdf"), jump(tr("tatil planı.txt", "holiday plan.txt"), r"C:\Windows\win.ini"), jump(tr("gün batımı.jpg", "sunset.jpg"), r"C:\Windows\a.jpg")])
}

pub fn pretend_desktops() -> Vec<zei_shell::desktops::Desktop> {
    [Some(tr("Günlük", "Daily")), Some(tr("İş", "Work")), None].iter().enumerate().map(|(i, n)| zei_shell::desktops::Desktop { id: Default::default(), name: n.map(Into::into), current: i == 0, windows: vec![] }).collect()
}

/// Sound, networks and devices that are not there either.
pub fn pretend_services(s: &mut crate::services::Services) {
    use std::sync::Arc;
    use zei_devices::{bluetooth, brightness, wifi, wireless};
    let device = |id: &str, name: &str, description: &str, headphones, default, battery| zei_audio::Device { id: id.into(), name: name.into(), description: description.into(), headphones, default, bluetooth: battery != None, battery, container: Default::default() };
    s.volume = zei_audio::Volume { available: true, level: 0.62, muted: false };
    s.mic = zei_audio::Microphone { available: true, muted: false };
    s.outputs = Arc::new([device("a", tr("Hoparlör", "Speakers"), "Realtek Audio", false, false, None), device("b", tr("Kulaklık", "Headphones"), tr("Kablosuz", "Wireless"), true, true, Some(84))]);
    s.inputs = Arc::new([device("c", tr("Mikrofon", "Microphone"), "USB", false, true, None)]);
    let mut p = zei_audio::Player::default();
    (p.id, p.app, p.title, p.artist) = (1, "Spotify.exe".into(), tr("Gece Yolculuğu", "Night Drive").into(), tr("Örnek Sanatçı", "Sample Artist").into());
    (p.cover, p.cover_generation, p.playing) = (Some(picture()), 1, true);
    (p.can_seek, p.can_next, p.can_previous) = (true, true, true);
    let p = Arc::new(p.at(Duration::from_secs(83), Duration::from_secs(214)));
    // A second one, in a browser, for the keys under its windows.
    let mut film = zei_audio::Player::default();
    (film.id, film.app, film.title, film.artist, film.can_next) = (2, "Brave".into(), tr("Deniz belgeseli", "A film about the sea").into(), tr("Örnek Kanal", "Sample Channel").into(), true);
    let film = Arc::new(film);
    (s.players, s.player) = (Arc::new([p.clone(), film]), Some(p));
    s.power = zei_machine::power::Status { battery: false, mains: true, charging: false, percent: 100, seconds_left: None, saver: false };
    (s.mode, s.night, s.quiet) = (Some(zei_machine::power::Mode::Balanced), Some(false), Some(false));
    let net = |ssid: &str, signal, connected| wifi::Network { ssid: ssid.into(), signal, lock: wifi::Lock::Password, known: connected, connected };
    s.net = wifi::State { adapter: Some("Wi-Fi".into()), power: wifi::Power::On, current: Some(wifi::Current { ssid: tr("Ev", "Home").into(), signal: Some(88) }), networks: vec![net(tr("Ev", "Home"), 88, true), net(tr("Komşu", "Neighbour"), 61, false), net(tr("Kafe", "Cafe"), 34, false)], ..Default::default() };
    let blue = |name: &str, kind, connected, battery| bluetooth::Device { id: name.into(), name: name.into(), kind, connected, battery };
    s.blue = bluetooth::State { power: bluetooth::Power::On, devices: vec![blue(tr("Kulaklık", "Headphones"), bluetooth::Kind::Headphones, true, Some(84)), blue(tr("Oyun kolu", "Controller"), bluetooth::Kind::Controller, false, None)] };
    s.monitors = vec![brightness::Monitor { id: "m".into(), name: tr("Ekran", "Display").into(), internal: false, percent: 70 }];
    s.air = vec![wireless::Device { id: "x".into(), name: tr("Fare", "Mouse").into(), kind: wireless::Kind::Mouse, connected: true, battery: Some(76), charging: false }, wireless::Device { id: "y".into(), name: tr("Klavye", "Keyboard").into(), kind: wireless::Kind::Keyboard, connected: true, battery: Some(18), charging: false }];
    let ago = |s: u64| std::time::SystemTime::now() - Duration::from_secs(s);
    let text = |id, s, from: &str, pinned, t: &str| Arc::new(zei_content::Item::made_up(id, ago(s), from, pinned, zei_content::Kind::Text { text: t.into(), styled: id % 2 == 0 }));
    let thumb = zei_gfx::decode_bytes(&picture(), 256).unwrap_or(Pixels::new(8, 8));
    s.clips = Arc::new([
        text(1, 20, tr("Not Defteri", "Notepad"), false, tr("Toplantı salı günü saat 14.00'te. Sunumun son hâlini pazartesi akşamına kadar gönder, böylece birlikte bakabiliriz.", "The meeting is on Tuesday at 2 pm. Send the final slides by Monday evening so we can look at them together.")),
        Arc::new(zei_content::Item::made_up(2, ago(300), tr("Ekran Alıntısı", "Snipping Tool"), false, zei_content::Kind::Picture { file: "a.png".into(), w: 1920, h: 1080, thumb: Arc::new(thumb) })),
        text(3, 900, "Brave", false, "https://github.com/zeigarn/ZeiLand"), text(4, 4000, "Brave", true, "#5E5CE6"),
        Arc::new(zei_content::Item::made_up(5, ago(9000), tr("Dosya Gezgini", "File Explorer"), false, zei_content::Kind::Files(Arc::new([r"C:\Windows\notepad.exe".into(), r"C:\Windows\win.ini".into()])))),
        text(6, 90000, "PowerShell", false, "git log --oneline --graph --all"),
    ]);
    let note = |id, app: &str, name: &str, sec, title: &str, body: &str| Arc::new(zei_content::Notification { id, app_id: app.into(), app: name.into(), title: title.into(), body: if body.is_empty() { vec![] } else { vec![body.into()] }, at: ago(sec), icon: None, sender: (id == 1).then(|| Arc::new(zei_gfx::decode_bytes(&picture(), 112).unwrap_or(Pixels::new(8, 8)))) });
    s.notes_access = zei_content::Access::Allowed;
    s.notifications = Arc::new([
        note(1, "Brave", "Brave", 120, tr("Ayşe", "Alice"), tr("Akşam yemeği için saat yedide buluşalım mı? Yeni açılan yere gidebiliriz.", "Shall we meet at seven for dinner? We could try the new place.")), note(2, "Brave", "Brave", 900, tr("Ayşe", "Alice"), tr("Bir de fotoğrafları gönderir misin?", "And could you send me the photos?")),
        note(3, "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", tr("Not Defteri", "Notepad"), 4000, tr("Dosya kaydedildi", "File saved"), ""), note(4, "Microsoft.Windows.Explorer", tr("Dosya Gezgini", "File Explorer"), 7300, tr("Kopyalama tamamlandı", "Copy finished"), tr("128 dosya Belgeler klasörüne kopyalandı.", "128 files were copied to Documents.")),
    ]);
    s.stats = Some(zei_machine::stats::Stats { cpu: 0.23, cpu_temperature: Some(zei_machine::cpu_temp::Reading::Value(52.0)), memory: zei_machine::stats::Memory { used: 14 << 30, total: 32 << 30 }, gpu: Some(0.41), gpu_temperature: Some(48.0), network: Some(zei_machine::stats::Traffic { down: 5_300_000, up: 84_000 }), disk: Some(zei_machine::stats::Space { free: 412 << 30, total: 1000 << 30 }) });
}

pub fn pretend_used(cx: &mut Cx) { (cx.services.plans, cx.services.work) = (crate::plans::pretend(), crate::github::pretend()); crate::usage::pretend(cx); }

pub fn pretend_agenda(a: &mut crate::agenda::Agenda) {
    use zei_brain::{tasks::Book, weather::{Day, Forecast, Hour, Now}};
    let now = crate::agenda::now();
    a.book = Book::default();
    let codes = [2u8, 2, 3, 61, 80, 3, 1, 0, 0, 71, 2, 3];
    a.forecast = Some(Forecast {
        now: Now { time: now, temperature: 9.0, feels_like: 7.0, humidity: 71.0, wind: 14.0, code: 2, day: true },
        hours: (0..24).map(|i| Hour { time: now.plus(i * 3600), temperature: 9.0 - (i as f32 - 3.0).abs() * 0.4, rain: if (5..9).contains(&i) { 60.0 } else { 5.0 }, code: codes[i as usize / 2], day: (7..18).contains(&now.plus(i * 3600).hour()) }).collect(),
        days: (0..7).map(|i| Day { date: now.date.plus(i), min: 3.0 + i as f32 * 0.6, max: 9.0 + (i % 3) as f32 * 1.4, rain: 20.0 * (i % 3) as f32, code: codes[i as usize + 3], sunrise: None, sunset: None }).collect(),
        offset: 10800, zone: String::new(),
    });
    for line in [tr("bugün 23:30'da film gecesi 2 saat", "movie night today at 23:30 for 2 hours"), tr("yarın 15'te dişçi 45 dk", "dentist tomorrow at 15:00 for 45 min"), tr("pazartesi 10:00'da toplantı 1 saat", "meeting monday at 10:00 for 1 hour"), tr("çarşamba 19'da akşam yemeği", "dinner wednesday at 19:00")] { let e = zei_brain::when::quick_add(line, now, !crate::english()); a.book.add_event(&e); }
    a.book.add(tr("Sunumu bitir", "Finish the slides"), Some(now.plus(86400)), true);
    a.book.add(tr("Ekmek al", "Buy bread"), None, false);
    a.book.add(tr("Kitabı geri ver", "Return the book"), Some(now.plus(-86400)), true);
    if let Some(i) = a.book.add(tr("Faturayı öde", "Pay the bill"), None, false) { a.book.toggle(i, now); }
}

/// What comes next in the calendar, whatever the hour the picture is taken.
pub fn pretend_next() -> Option<crate::agenda::Entry> {
    let start = crate::agenda::now().plus(25 * 60);
    Some(crate::agenda::Entry { title: tr("Toplantı", "Meeting").into(), place: String::new(), link: String::new(), start, end: start.plus(3600), all_day: false, own: None, from: 0 })
}

/// A cover: a small bitmap file with a sunset in it.
fn picture() -> std::sync::Arc<[u8]> {
    const N: i32 = 128;
    let mut b: Vec<u8> = b"BM".to_vec();
    for v in [54 + N * N * 4, 0, 54, 40, N, -N] { b.extend(v.to_le_bytes()); }
    b.extend([1, 0, 32, 0]);
    b.extend([0; 24]);
    for y in 0..N { for x in 0..N {
        let t = y as f32 / N as f32;
        let sun = ((x - 64).pow(2) + (y - 74).pow(2)) < 26 * 26 && (y < 74 || y % 9 < 6);
        let c = if sun { [90, 200, 255] } else { [lerp(110.0, 90.0, t), lerp(20.0, 60.0, t), lerp(70.0, 250.0, t)] };
        b.extend([c[0] as u8, c[1] as u8, c[2] as u8, 255]);
    } }
    b.into()
}
fn lerp(a: f32, b: f32, t: f32) -> i32 { zei_core::lerp(a, b, t) as i32 }

/// Something happens that did not.
pub fn pretend_notice(cx: &mut Cx, what: &str) {
    use crate::{island::{Face, Notice}, widgets::*};
    use zei_gfx::icon;
    cx.island.tell(match what {
        "volume" => Notice { level: Some(0.45), ..Notice::short("volume", Face::Glyph(icon::SPEAKER_LOW, zei_core::CREAM), "") },
        "headset" => Notice { battery: Some((84, false)), ..Notice::long("device", Face::Glyph(icon::HEADPHONES, accent()), tr("Kulaklık", "Headphones")).sub(tr("Bağlandı", "Connected")) },
        "file" => Notice::long("file", Face::File("a.pdf".into()), tr("ders-notları.pdf", "lecture-notes.pdf")).sub(tr("İndirildi · 2,4 MB", "Downloaded · 2.4 MB")).button(tr("Aç", "Open"), |_| {}).button(tr("Klasör", "Folder"), |_| {}),
        "ask" => Notice { lines: 1, ..Notice::long("zei", Face::Glyph(icon::QUESTION, ORANGE), tr("Hangi klasöre kaydedeyim?", "Which folder should I save it to?")) }.button(tr("Belgeler", "Documents"), |_| {}).button(tr("Masaüstü", "Desktop"), |_| {}).button(tr("İndirilenler", "Downloads"), |_| {}).seconds(9.0),
        "ring" => Notice::long("ring", Face::Glyph(icon::BELL, ORANGE), tr("Süre doldu", "Time's up")).sub("5:00").button(tr("Tamam", "OK"), |_| {}),
        _ => Notice::short("mic", Face::Glyph(icon::MICROPHONE_SLASH, RED), tr("Mikrofon kapalı", "Microphone off")).sub("Ctrl+Alt+K"),
    });
}
