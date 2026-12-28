// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The settings: a sheet of glass with the pages on the left. Every change applies at once.
use zei_core::{Settings, motion::Feel, settings::*, *};
use zei_gfx::{Face, Glass, Shape, TextStyle, icon};
use zei_machine::{cpu_temp, update};
use zei_shell::{Screen, keys::Combo};

use crate::{combos, cx::{Action, At, Cx, Room, View}, host::KeyPress, scenes, services as sv, tr, ui::{Ui, id}, widgets::*};

const SIDE: f32 = 60.0;
const W: f32 = 860.0;
const H: f32 = 676.0;
const LEFT: f32 = 216.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Default)]
pub enum Page { #[default] General, Dock, Bar, Island, Player, Keys, Windows, Cards, Scenes, Day, Search, Shortcuts, Usage, Display, About }

pub const PAGES: [(Page, char, u32, &str, &str); 15] = [
    (Page::General, icon::GEAR_SIX, 0x8E8E93, "Genel", "General"), (Page::Dock, icon::SQUARES_FOUR, 0x0A84FF, "Dock", "Dock"), (Page::Bar, icon::ROWS, 0x5E5CE6, "Üst çubuk", "Menu bar"),
    (Page::Island, icon::NOTIFICATION, 0x1C1C1E, "Ada", "Island"), (Page::Player, icon::MUSIC_NOTES, 0xFF375F, "Çalar", "Player"), (Page::Keys, icon::KEYBOARD, 0x5856D6, "Tuşlar ve köşeler", "Keys and corners"), (Page::Windows, icon::APP_WINDOW, 0x32ADE6, "Pencereler", "Windows"), (Page::Cards, icon::CARDS, 0xFFCC00, "Masaüstü kartları", "Desktop cards"), (Page::Scenes, icon::MOON_STARS, 0xBF5AF2, "Modlar", "Scenes"), (Page::Day, icon::CALENDAR_DOTS, 0xFF453A, "Takvim ve hava", "Calendar and weather"), (Page::Search, icon::MAGNIFYING_GLASS, 0x30D158, "Arama ve pano", "Search and clipboard"),
    (Page::Shortcuts, icon::STAR, 0xFF9F0A, "Kısayollar", "Shortcuts"), (Page::Usage, icon::HOURGLASS, 0x5E5CE6, "Kullanım", "Usage"), (Page::Display, icon::CLOCK, 0x3A3A3C, "Her zaman açık ekran", "Always on display"), (Page::About, icon::INFO, 0x64D2FF, "Hakkında", "About"),
];

#[derive(Default)]
pub struct SettingsView { /** Where the mouse was pressed last. */ press: Vec2, /** Claude Code was looked at. */ asked_agents: bool, page: Page, content: f32, /** What the next keys pressed are for. */ keys: Option<&'static str>, taken: Option<String>, add: Field, adding: bool, enter: bool, asked: bool, sure: bool, /** The report was copied then. */ reported: Option<std::time::Instant>, moved: Vec2, from: Option<Vec2>, /** Looks for a setting. */ find: Field, seeking: bool }

/// Lines of a page: a title, what it means, and something to set it with.
/// With words to find in `find` only the lines that have them are there, each page and group with its head.
struct Form<'x, 'a, 'b> { ui: &'x mut Ui<'a, 'b>, cx: &'x mut Cx, r: Rect, card: Option<Rect>, find: Vec<String>, page: usize, told: Option<usize>, title: String, /** Tells apart lines with the same words. */ nth: usize }

impl Form<'_, '_, '_> {
    fn finding(&self) -> bool { !self.find.is_empty() }

    /// Whether a line belongs on what is shown; the head of its page comes before the first one.
    fn shows(&mut self, title: &str, sub: &str) -> bool {
        if !self.finding() { return true; }
        let page = &PAGES[self.page];
        let text = zei_core::text::folded(&format!("{title} {sub} {} {}", self.title, tr(page.3, page.4)));
        if !self.find.iter().all(|w| text.contains(w.as_str())) { return false; }
        if self.told.replace(self.page) != Some(self.page) {
            self.r.cut_top(8.0);
            let l = self.r.cut_top(32.0);
            let i = Rect::centered(vec2(l.x + 24.0, l.cy()), 21.0, 21.0);
            self.ui.tile_of(i, page.1, rgb(page.2));
            let ink = self.ui.ink();
            self.ui.text(tr(page.3, page.4), rect(l.x + 42.0, l.y, l.w - 60.0, l.h), &TextStyle::new(13.5, 660).color(ink));
        }
        true
    }

    fn group(&mut self, title: &str) {
        self.nth += 1;
        self.title = title.to_owned();
        if self.finding() { return; }
        self.end();
        if !title.is_empty() { let l = self.r.cut_top(30.0); heading(self.ui, title, l.inset_xy(14.0, 0.0)); }
        self.card = Some(rect(self.r.x, self.r.y, self.r.w, 0.0));
    }
    fn end(&mut self) { if self.card.take().is_some() { self.r.cut_top(16.0); } }

    /// One line; gives back the place for its control.
    fn line(&mut self, title: &str, sub: &str) -> Rect { self.line_with(title, sub, 220.0) }
    /// The words have all the room that a control of this width leaves them.
    fn line_with(&mut self, title: &str, sub: &str, control: f32) -> Rect {
        let w = self.r.w - 14.0 - control - 14.0 - 14.0;
        // Among what was found the group is part of the name: three scenes have a night light.
        let whole = if self.finding() && !self.title.is_empty() && self.title != title { format!("{} · {title}", self.title) } else { String::new() };
        let title = if whole.is_empty() { title } else { &whole };
        let lines = if sub.is_empty() { 0.0 } else { (self.ui.measure(sub, &TextStyle::new(11.5, 480)).x / (w * 0.97)).ceil().clamp(1.0, 3.0) };
        let h = 46.0 + (lines * 15.0 - 5.0).max(0.0);
        let l = self.r.cut_top(h);
        let c = self.ui.fill_soft().fade(0.55);
        // Lines of a group stand on one card: round only at its ends.
        self.ui.round(l.inset_xy(0.0, 1.0), 13.0, c);
        let (ink, soft) = (self.ui.ink(), self.ui.soft());
        if sub.is_empty() { self.ui.text(title, rect(l.x + 14.0, l.y, w, l.h), &TextStyle::new(13.5, 540).color(ink)); }
        else {
            self.ui.text(title, rect(l.x + 14.0, l.y + 8.0, w, 18.0), &TextStyle::new(13.5, 540).color(ink));
            self.ui.text(sub, rect(l.x + 14.0, l.y + 27.0, w, lines * 15.0 + 2.0), &TextStyle::new(11.5, 480).lines(lines as u8 + 1).color(soft));
        }
        rect(l.right() - 234.0, l.y, 220.0, l.h)
    }
    fn toggle(&mut self, title: &str, sub: &str, v: &mut bool) -> bool {
        if !self.shows(title, sub) { return false; }
        let r = self.line_with(title, sub, 44.0);
        let hit = switch(self.ui, id(("set", title, self.page, self.nth)), vec2(r.right() - 22.0, r.cy()), *v);
        if hit { *v = !*v; }
        hit
    }
    fn slide(&mut self, title: &str, sub: &str, glyph: char, range: (f32, f32), v: &mut f32) {
        if !self.shows(title, sub) { return; }
        let r = self.line(title, sub);
        let k = (*v - range.0) / (range.1 - range.0);
        if let Some(n) = slider(self.ui, self.cx, id(("slide", title)), rect(r.x, r.cy() - 13.0, r.w, 26.0), k, glyph, false) { *v = range.0 + n * (range.1 - range.0); }
    }
    fn choose(&mut self, title: &str, sub: &str, options: &[&str], now: usize) -> Option<usize> {
        if !self.shows(title, sub) { return None; }
        let w = options.iter().map(|o| self.ui.measure(o, &TextStyle::new(12.5, 600)).x + 22.0).fold(44.0, f32::max) * options.len() as f32;
        let r = self.line_with(title, sub, w);
        segments(self.ui, id(("choose", title, self.page, self.nth)), rect(r.right() - w, r.cy() - 14.0, w, 28.0), options, now)
    }
    fn button(&mut self, title: &str, sub: &str, text: &str, color: Option<Color>) -> bool {
        if !self.shows(title, sub) { return false; }
        let w = self.ui.measure(text, &TextStyle::new(13.0, 600)).x + 30.0;
        let r = self.line_with(title, sub, w);
        text_button(self.ui, id(("button", title, self.page, self.nth)), rect(r.right() - w, r.cy() - 14.0, w, 28.0), text, color).click
    }
    /// Two times of the day: a quarter of an hour with each press, faster when dragged.
    fn hours(&mut self, title: &str, sub: &str, from: &mut u32, to: &mut u32) {
        if !self.shows(title, sub) { return; }
        let r = self.line(title, sub);
        for (i, v) in [from, to].into_iter().enumerate() {
            let p = rect(r.right() - 224.0 + i as f32 * 118.0, r.cy() - 15.0, 106.0, 30.0);
            let key = id(("hour", title, self.page, self.nth, i));
            let t = self.ui.touch(key, p);
            let hot = self.ui.glow_of(key, t.hot || t.held);
            let c = self.ui.fill_soft();
            self.ui.round(p, 15.0, c.fade(1.0 + 0.5 * hot));
            let by = self.ui.steps(key, t.drag, 9.0);
            let mut n = *v as i32 / 15 + by;
            for (g, d, x) in [(icon::MINUS, -1, p.x + 16.0), (icon::PLUS, 1, p.right() - 16.0)] { if plain_button(self.ui, id((key, d)), vec2(x, p.cy()), 12.0, g, Face::IconBold).click { n += d; } }
            *v = n.rem_euclid(96) as u32 * 15;
            let ink = self.ui.ink();
            self.ui.text(&scenes::clock(*v), p, &TextStyle::new(13.5, 640).tabular().color(ink).center());
        }
        let c = self.ui.soft();
        self.ui.text("–", rect(r.right() - 118.0, r.y, 12.0, r.h), &TextStyle::new(13.0, 600).color(c).center());
    }
    fn note(&mut self, text: &str) {
        if self.finding() { return; }
        let h = (self.ui.measure(text, &TextStyle::new(11.5, 480)).x / (self.r.w - 30.0)).ceil().max(1.0) * 15.0;
        let l = self.r.cut_top(h + 10.0);
        let c = self.ui.soft();
        self.ui.text(text, rect(l.x + 14.0, l.y + 5.0, l.w - 28.0, h + 4.0), &TextStyle::new(11.5, 480).lines(6).color(c));
    }
}

/// A menu of the programs that are open or in the dock.
fn choose_app(cx: &mut Cx, title: &str, run: impl Fn(&mut Cx, String) + 'static) {
    let mut apps: Vec<String> = vec![];
    for a in cx.windows.list.iter().map(|w| w.app.clone()).chain(cx.settings.dock_pins.clone().unwrap_or_default()) { if apps.len() < 16 && !a.starts_with("window:") && !apps.contains(&a) { apps.push(a); } }
    let mut apps: Vec<(String, String)> = apps.into_iter().map(|a| (cx.app_name(&a), a)).collect();
    apps.sort_by_key(|a| a.0.to_lowercase());
    let run = std::rc::Rc::new(run);
    let mut m = crate::menu::Menu::new(false).head(title);
    for (name, a) in apps { let run = run.clone(); m = m.app(a.clone(), name, move |cx| { run(cx, a); cx.save(); }); }
    let p = crate::host::pointer();
    let screen = cx.screens.iter().position(|s| s.info.area.contains(p)).unwrap_or(0);
    m.open(cx, crate::cx::At { screen, x: p.x, y: p.y + 14.0 });
}

/// A choice among a few words, the chosen one on a drop that slides over.
pub fn segments(ui: &mut Ui, key: crate::ui::Id, r: Rect, options: &[&str], now: usize) -> Option<usize> {
    let back = ui.fill_soft();
    ui.round(r, r.h / 2.0, back);
    let w = r.w / options.len() as f32;
    let at = ui.spring(key, now as f32, Feel::new(0.28, 0.82));
    let thumb = if ui.dark { CREAM.alpha(0.24) } else { WHITE.alpha(0.95) };
    ui.round(rect(r.x + 2.5 + at * w, r.y + 2.5, w - 5.0, r.h - 5.0), r.h / 2.0 - 2.5, thumb);
    let mut picked = None;
    for (i, o) in options.iter().enumerate() {
        let cell = rect(r.x + i as f32 * w, r.y, w, r.h);
        let t = ui.touch(id((key, i)), cell);
        let hot = ui.glow_of(id((key, i)), t.hot);
        let c = ui.soft().mix(ui.ink(), if i == now { 1.0 } else { hot * 0.7 });
        ui.text(o, cell, &TextStyle::new(12.5, 600).color(c).center());
        if t.click && i != now { picked = Some(i); }
    }
    picked
}

fn set_corner(cx: &mut Cx, i: usize, what: &str) {
    let old = cx.settings.clone();
    if let Some(c) = cx.settings.corners.get_mut(i) { *c = what.into(); }
    cx.changed(&old);
}

/// Sets what Claude Code tells us, if asked to, and looks how it stands.
fn ask_agents(cx: &mut Cx, limits: Option<bool>, words: Option<bool>) {
    if crate::host::on_stage() { return; }
    let post = cx.services.mail();
    zei_shell::util::worker("agents", move || {
        let ok = limits.is_none() && words.is_none() || crate::agents::set(limits, words);
        post(sv::News::Agents(crate::agents::state(), ok));
    });
}

/// Opens the settings on one page.
pub fn open_at(cx: &mut Cx, page: Page) { cx.settings_page = Some(page); sv::open_settings(cx); }

fn index<T: PartialEq>(all: &[T], v: &T) -> usize { all.iter().position(|a| a == v).unwrap_or(0) }

impl SettingsView {
    /// The page's own field takes what is typed; everywhere else it goes into the search.
    fn types(&self) -> bool { !self.seeking && self.find.is_empty() && matches!(self.page, Page::Shortcuts | Page::Day | Page::Usage | Page::Windows) }

    fn general(&mut self, f: &mut Form, s: &mut Settings) {
        f.group(tr("Masaüstü", "Desktop"));
        f.toggle(tr("Görev çubuğunun yerini al", "Take the taskbar's place"), tr("Dock, üst çubuk ve arama Windows'un görev çubuğunun, Başlat'ın ve Alt+Tab'ın yerine geçer. Kapatınca ya da ZeiLand kapanınca eskisi hemen geri gelir.", "Dock, menu bar and search stand in for Windows' taskbar, Start and Alt+Tab. Turned off, or when ZeiLand closes, they come straight back."), &mut s.shell);
        // Windows is asked in the background; until it has answered the switch stands where it probably is.
        if !std::mem::replace(&mut self.asked, true) { f.cx.ask_autostart(None); }
        let mut want = f.cx.autostart.unwrap_or(true);
        if f.toggle(tr("Windows ile başlat", "Start with Windows"), "", &mut want) { f.cx.autostart = Some(want); f.cx.ask_autostart(Some(want)); }

        f.group(tr("Görünüm", "Appearance"));
        let looks = [zei_core::settings::Look::System, zei_core::settings::Look::Light, zei_core::settings::Look::Dark];
        if let Some(i) = f.choose(tr("Renk", "Colours"), "", &[tr("Windows", "Windows"), tr("Açık", "Light"), tr("Koyu", "Dark")], index(&looks, &s.look)) { s.look = looks[i]; }
        if f.shows(tr("Vurgu rengi", "Accent colour"), "") {
            let r = f.line(tr("Vurgu rengi", "Accent colour"), "");
            let all: Vec<(Accent, Color)> = ACCENTS.iter().map(|a| (a.0, rgb(a.1))).chain([(Accent::Windows, zei_machine::appearance::look().accent), (Accent::Picture, f.cx.lead.unwrap_or(AMBER))]).collect();
            for (i, (a, c)) in all.iter().enumerate() {
                let at = vec2(r.right() - 11.0 - (all.len() - 1 - i) as f32 * 24.0, r.cy());
                let t = f.ui.touch(id(("accent", i)), Rect::centered(at, 24.0, 30.0));
                let on = f.ui.spring(id(("accent", i)), (s.accent == *a) as u8 as f32, Feel::new(0.2, 0.8));
                f.ui.circle(at, 8.5, *c);
                if *a == Accent::Windows { f.ui.icon(icon::WINDOWS_LOGO, at, 9.0, ink_on(*c), Face::IconFill); }
                if *a == Accent::Picture { f.ui.icon(icon::IMAGE, at, 10.0, ink_on(*c), Face::IconFill); }
                if on > 0.02 { f.ui.ring(at, 11.5, 2.0, c.fade(on.clamp(0.0, 1.0))); }
                if t.click { s.accent = *a; }
            }
        }
        let all = [Letters::Zeigarn, Letters::Plain];
        if zei_gfx::OWN_LETTERS && let Some(i) = f.choose(tr("Yazı", "Letters"), "", &["ZEIGARN", tr("Sade", "Plain")], index(&all, &s.letters)) { s.letters = all[i]; }
        f.slide(tr("Cam", "Glass"), tr("Solda saydam, sağda mat", "Clear on the left, frosted on the right"), icon::DROP, (0.0, 1.0), &mut s.glass_strength);
        f.toggle(tr("Yayında ve kayıtta görün", "Show in streams and recordings"), tr("Paneller ekran paylaşırken de görünür. Camın arkası, panelin açıldığı andaki görüntüdür. Kapatınca cam canlı olur, ama paneller yayında görünmez.", "Panels are seen while the screen is shared, too. Behind the glass is the picture of the moment the panel opened. When off the glass is live, but panels are not seen in a stream."), &mut s.show_in_recordings);
        f.toggle(tr("Animasyonlar", "Animations"), "", &mut s.animations);
        if s.animations { let all = [0.75, 1.0, 1.4]; if let Some(i) = f.choose(tr("Hız", "Speed"), "", &[tr("Sakin", "Calm"), tr("Normal", "Normal"), tr("Hızlı", "Fast")], index(&all, &s.speed).min(2)) { s.speed = all[i]; } }

        f.group(tr("Duvar kâğıdı", "Wallpaper"));
        self.own_walls(f, s);
        let screens: Vec<_> = f.cx.screens.iter().map(|x| x.info.clone()).collect();
        for (i, x) in screens.iter().enumerate() {
            let name = if screens.len() == 1 { tr("Ekran", "Screen").to_owned() } else { format!("{} {}", tr("Ekran", "Screen"), i + 1) };
            if f.button(&name, &format!("{:.0} × {:.0}", x.area.w, x.area.h), tr("Değiştir…", "Change…"), None) {
                let x = x.clone();
                crate::pick::open_picture(tr("Duvar kâğıdı seç", "Choose a wallpaper"), move |p| if let Some(p) = p && let Err(e) = zei_shell::wallpaper::set(&x, &p) { eprintln!("wallpaper: {e}"); });
            }
        }

        let folder = s.wall_folder.as_deref().and_then(|p| p.trim_end_matches('\\').rsplit('\\').next()).unwrap_or(tr("Seçilmedi", "None chosen")).to_owned();
        if f.button(tr("Klasör", "Folder"), &folder, tr("Seç…", "Choose…"), None) { crate::walls::choose(f.cx, false); }
        if s.wall_folder.is_some() {
            f.toggle(tr("Her gün başka bir tane", "Another one every day"), "", &mut s.wall_daily);
            self.walls(f);
        }

        f.group(tr("Dil", "Language"));
        let all = [None, Some("tr".to_owned()), Some("en".to_owned())];
        if let Some(i) = f.choose(tr("Dil", "Language"), "", &["Windows", "Türkçe", "English"], index(&all, &s.language)) { s.language = all[i].clone(); }

        f.group(tr("Ayar dosyası", "Settings file"));
        if f.button(tr("Ayarları yedekle", "Save the settings"), tr("Bütün ayarlar tek dosyada; takvim adreslerin de içindedir", "All settings in one file, the addresses of your calendars included"), tr("Kaydet…", "Save…"), None) { f.cx.keep_settings(); }
        if f.button(tr("Yedekten geri yükle", "Bring back a copy"), tr("Şimdiki ayarların yerine geçer", "Takes the place of the settings of now"), tr("Seç…", "Choose…"), None) { f.cx.bring_settings(); }

        f.group(tr("Davranış", "Behaviour"));
        f.toggle(tr("Tam ekranda gizlen", "Hide in full screen"), tr("Site ve videoda çubuk ile dock çekilir, imleç kenara gelince döner. Oyunda hiçbir şey görünmez, tuşların hepsi oyunundur.", "Over pages and videos the bar and the dock step aside and come back when the pointer is at their edge. In games nothing shows, and every key belongs to the game."), &mut s.hide_in_fullscreen);
    }

    /// ZEIGARN's two wallpapers and the one that goes with the sun.
    fn own_walls(&mut self, f: &mut Form, s: &mut Settings) {
        let title = tr("ZEIGARN duvar kâğıtları", "ZEIGARN's wallpapers");
        if !f.shows(title, tr("Gece, gündüz, güneşe göre", "Night, day, with the sun")) { return; }
        let w = (f.r.w - 20.0) / 3.0;
        let h = (w * 0.5625).round();
        let l = f.r.cut_top(h + 30.0);
        let small = |f: &mut Form, day: bool| f.cx.picture(if day { "wall:day" } else { "wall:night" }, || Some(zei_core::paper::wall(480, 270, day)));
        let (night, day) = (small(f, false), small(f, true));
        for (i, (which, name)) in [(OwnWall::Night, tr("Gece", "Night")), (OwnWall::Day, tr("Gündüz", "Day")), (OwnWall::Sun, tr("Güneşe göre", "With the sun"))].into_iter().enumerate() {
            let r = rect(l.x + i as f32 * (w + 10.0), l.y, w, h);
            let key = id(("own wall", i));
            let t = f.ui.touch(key, rect(r.x, r.y, r.w, r.h + 24.0));
            f.ui.call(key, name);
            f.ui.is_on(key, s.own_wall == which);
            let hot = f.ui.glow_of(key, t.hot);
            let on = f.ui.spring(key, (s.own_wall == which) as u8 as f32, Feel::new(0.2, 1.0));
            for (img, half) in [(&day, which != OwnWall::Night), (&night, which != OwnWall::Day)] {
                let Some(img) = img.as_ref().filter(|_| half) else { continue };
                // Half of each where both take their turn.
                if which == OwnWall::Sun { f.ui.clip(if std::ptr::eq(img, day.as_ref().unwrap_or(img)) { rect(r.x, r.y, r.w / 2.0, r.h) } else { rect(r.cx(), r.y, r.w / 2.0, r.h) }); }
                f.ui.image_cover(img, r, 1.0, 14.0);
                if which == OwnWall::Sun { f.ui.unclip(); }
            }
            let c = accent();
            if on.max(hot) > 0.01 { f.ui.round_line(r.inset(-1.0), 15.0, 2.5, c.fade(on.max(hot * 0.6))); }
            let ink = f.ui.soft().mix(f.ui.ink(), on);
            f.ui.text(name, rect(r.x, r.bottom() + 5.0, r.w, 18.0), &TextStyle::new(12.5, 600).color(ink).center());
            // A second click takes it down again.
            if t.click { let to = if s.own_wall == which { OwnWall::None } else { which }; crate::walls::own(f.cx, to); s.own_wall = to; }
        }
        if s.own_wall != OwnWall::None && f.button(tr("Önceki resim", "The picture before"), "", tr("Geri koy", "Put back"), None) { crate::walls::own(f.cx, OwnWall::None); s.own_wall = OwnWall::None; }
    }

    /// All pictures of the folder, small. A click puts one on the screen.
    fn walls(&mut self, f: &mut Form) {
        if f.finding() { return; }
        crate::walls::want(f.cx);
        let all = f.cx.services.walls.1.clone();
        const N: usize = 4;
        let w = (f.r.w - 8.0 * (N as f32 - 1.0)) / N as f32;
        let h = (w * 0.5625).round();
        f.r.cut_top(8.0);
        for (row, pictures) in all.chunks(N).take(15).enumerate() {
            let l = f.r.cut_top(h + 8.0);
            for (i, p) in pictures.iter().enumerate() {
                let r = rect(l.x + i as f32 * (w + 8.0), l.y, w, h);
                let key = id(("wall", row * N + i));
                let t = f.ui.touch(key, r);
                let hot = f.ui.glow_of(key, t.hot);
                let c = f.ui.fill_soft();
                f.ui.round(r, 12.0, c);
                // Only what is in sight is read.
                if r.bottom() > 0.0 && r.y < 1200.0 && let Some(img) = f.cx.picture_file(&p.to_string_lossy(), 320) { f.ui.image_cover(&img, r, 1.0, 12.0); }
                if hot > 0.01 { let c = accent(); f.ui.round_line(r.inset(1.0), 11.0, 2.0, c.fade(hot)); }
                if t.click { crate::walls::show(f.cx, p.clone()); }
            }
        }
    }

    fn dock(&mut self, f: &mut Form, s: &mut Settings) {
        f.group(tr("Dock", "Dock"));
        f.slide(tr("Boyut", "Size"), "", icon::ARROWS_OUT_SIMPLE, (36.0, 80.0), &mut s.dock_size);
        f.slide(tr("Büyüme", "Magnification"), tr("İmlecin altındaki simge ne kadar büyüsün", "How much the icon under the pointer grows"), icon::MAGNIFYING_GLASS, (0.0, 1.0), &mut s.dock_magnify);
        let all = [Hide::Never, Hide::Covered, Hide::Always];
        if let Some(i) = f.choose(tr("Gizlen", "Hide"), "", &[tr("Hiç", "Never"), tr("Pencere gelince", "Under windows"), tr("Her zaman", "Always")], index(&all, &s.dock_hide)) { s.dock_hide = all[i]; }
        f.toggle(tr("Her ekranda göster", "On every screen"), "", &mut s.dock_all_screens);
        f.group(tr("Simgeler", "Icons"));
        let all = [Dress::Own, Dress::White, Dress::One, Dress::Plain];
        if let Some(i) = f.choose(tr("Görünüş", "Look"), tr("Kendi zeminimiz her programa uyar", "Our own grounds suit any program"), &[tr("Kendi rengi", "Own colour"), tr("Beyaz", "White"), tr("Tek renk", "One colour"), tr("Olduğu gibi", "As it is")], index(&all, &s.icon_dress)) { s.icon_dress = all[i]; }
        f.toggle(tr("Orta tuş kapatır", "Middle click closes"), tr("Kapalıyken yeni pencere açar", "While off, it opens a new window"), &mut s.middle_closes);
        f.toggle(tr("Bildirim sayısı", "Number of notifications"), tr("Programa bakınca silinir", "Goes away once you look at the program"), &mut s.dock_badges);
        f.toggle(tr("Pencere önizlemesi", "Window previews"), "", &mut s.dock_previews);
        f.toggle(tr("Açılırken zıplasın", "Bounce when starting"), "", &mut s.dock_bounce);
        f.toggle(tr("İndirilenler", "Downloads"), "", &mut s.dock_downloads);
        f.toggle(tr("Geri dönüşüm kutusu", "Recycle bin"), "", &mut s.dock_bin);
    }

    fn bar(&mut self, f: &mut Form, s: &mut Settings) {
        f.group(tr("Üst çubuk", "Menu bar"));
        f.toggle(tr("Üst çubuk", "Menu bar"), "", &mut s.bar);
        if s.bar {
            f.toggle(tr("Cam arka plan", "Glass background"), "", &mut s.bar_glass);
            f.toggle(tr("Her ekranda göster", "On every screen"), "", &mut s.bar_all_screens);
            let all = [Hide::Never, Hide::Always];
            if let Some(i) = f.choose(tr("Gizlen", "Hide"), "", &[tr("Hiç", "Never"), tr("Her zaman", "Always")], index(&all, &s.bar_hide)) { s.bar_hide = all[i]; }
            f.group(tr("Üzerinde görünenler", "What it shows"));
            f.toggle(tr("Öndeki uygulamanın adı", "Name of the app in front"), "", &mut s.bar_app_name);
            f.toggle(tr("Tarih", "Date"), "", &mut s.bar_date);
            f.toggle(tr("Saniye", "Seconds"), "", &mut s.bar_seconds);
            f.toggle(tr("Hava durumu", "Weather"), "", &mut s.bar_weather);
            f.toggle(tr("Klavye dili", "Keyboard language"), tr("Birden çok klavye varsa", "When there are several keyboards"), &mut s.bar_language);
            f.toggle(tr("Sıradaki etkinlik", "The next event"), tr("Başlamasına üç saatten az kalınca", "In the three hours before it begins"), &mut s.bar_next);
            f.toggle(tr("Masaüstünü göster", "Show desktop"), tr("Sağ köşede ince bir düğme", "A thin button in the right corner"), &mut s.bar_desktop);
            f.group(tr("Bilgisayarın durumu", "How the PC is doing"));
            f.toggle(tr("İşlemci kullanımı", "Processor load"), "", &mut s.bar_stats);
            f.toggle(tr("Ekran kartı kullanımı", "Graphics card load"), "", &mut s.bar_graphics);
            f.toggle(tr("Bellek kullanımı", "Memory in use"), "", &mut s.bar_memory);
            f.toggle(tr("Diskte boş yer", "Free space on the disk"), "", &mut s.bar_disk);
            f.toggle(tr("Ağ hızı", "Network speed"), "", &mut s.bar_speed);
            if !s.bar_order.is_empty() && f.button(tr("Sıra", "Order"), tr("Sağdaki simgeler sürüklenerek dizilir", "The signs on the right are put in order by dragging"), tr("Eski sıra", "Usual order"), None) { s.bar_order.clear(); }
        }
        let icons = f.cx.tray.clone();
        if !icons.is_empty() {
            f.group(tr("Hep görünen simgeler", "Icons that always show"));
            for i in icons.iter() {
                let mut on = s.tray_pinned.contains(&i.key);
                let name = i.tip.lines().next().unwrap_or_default().to_owned();
                if f.toggle(if name.is_empty() { &i.key } else { &name }, "", &mut on) { if on { s.tray_pinned.push(i.key.clone()); } else { s.tray_pinned.retain(|k| *k != i.key); } }
            }
        }
    }

    fn island(&mut self, f: &mut Form, s: &mut Settings) {
        f.group(tr("Adada görünenler", "On the island"));
        f.toggle(tr("Çalan müzik ve video", "Music and video playing"), "", &mut s.show_media);
        if s.show_media { f.toggle(tr("Sesle oynayan çubuklar", "Bars moving with the sound"), "", &mut s.animate_level_bars); }
        f.toggle(tr("Ses düzeyi", "Volume"), "", &mut s.show_volume);
        f.toggle(tr("Mikrofon ve kamera ışığı", "Microphone and camera lights"), "", &mut s.show_privacy_indicators);
        f.toggle(tr("Aramalar", "Calls"), "Discord, Teams, Zoom, WhatsApp…", &mut s.show_calls);
        f.toggle(tr("Windows bildirimleri", "Windows notifications"), "", &mut s.show_notifications);
        f.toggle(tr("Ekran görüntüleri", "Screenshots"), "", &mut s.show_screenshots);
        f.toggle(tr("Biten indirmeler", "Finished downloads"), "", &mut s.show_downloads);
        f.toggle(tr("USB sürücüler", "USB drives"), "", &mut s.show_drives);
        f.toggle(tr("Bluetooth ses aygıtları", "Bluetooth sound devices"), "", &mut s.show_bluetooth);
        f.toggle(tr("Kablosuz fare, klavye, kulaklık", "Wireless mice, keyboards, headsets"), "", &mut s.show_wireless_devices);
        if s.show_wireless_devices {
            f.toggle(tr("Açılıp kapanınca haber ver", "Tell when they turn on or off"), "", &mut s.announce_wireless_connections);
            for d in f.cx.services.air.clone() {
                let mut on = !s.hidden_wireless_devices.contains(&d.id);
                if f.toggle(if d.name.is_empty() { sv::air_name(d.kind) } else { &d.name }, "", &mut on) { if on { s.hidden_wireless_devices.retain(|i| *i != d.id); } else { s.hidden_wireless_devices.push(d.id.clone()); } }
            }
        }
        f.toggle(tr("Şarj ve pil", "Charging and battery"), "", &mut s.show_power);
        f.toggle("Caps Lock / Num Lock", "", &mut s.show_lock_keys);
        f.group(tr("Sistem", "System"));
        f.toggle(tr("Sistem göstergeleri", "System dials"), "", &mut s.show_stats);
        if s.show_stats {
            f.toggle(tr("İşlemci", "Processor"), "", &mut s.show_cpu);
            if s.show_cpu {
                f.toggle(tr("İşlemci sıcaklığı", "Processor temperature"), tr("Oyun açıkken okunmaz: bazı hile korumaları bunu hoş görmez", "Not read while a game runs: some guards against cheats object to it"), &mut s.show_cpu_temperature);
                // Asked anew every time the settings are looked at; nothing of it is slow.
                if s.show_cpu_temperature && !f.cx.services.stage { match cpu_temp::obstacle() {
                    _ if cpu_temp::driver_is_old() => if f.button(tr("PawnIO sürücüsü eski", "The PawnIO driver is old"), tr("Bu sürümü başka bir program kurmuş. FACEIT 2.1'den eskilerle açılmaz.", "Another program installed this version. FACEIT does not start beside those before 2.1."), tr("Yenile", "Renew"), None) { sv::install_driver(); },
                    Some(cpu_temp::Reading::DriverMissing) => if f.button(tr("Sürücü gerekli", "A driver is needed"), tr("Windows işlemci sıcaklığını yalnızca bir sürücüyle verir. PawnIO açık kaynaklı ve imzalıdır, bir kez kurulur.", "Windows gives out the processor's temperature only through a driver. PawnIO is open source and signed, and installed once."), tr("PawnIO'yu kur", "Install PawnIO"), None) { sv::install_driver(); },
                    Some(cpu_temp::Reading::NeedsAdministrator) => if f.button(tr("Yönetici yetkisi gerekli", "Administrator rights are needed"), tr("Windows ile başlat açıksa her oturumda kendiliğinden olur.", "With Start with Windows on, this happens by itself at every sign-in."), tr("Yeniden başlat", "Restart"), None) { f.cx.act(Action::Elevate); },
                    Some(cpu_temp::Reading::Unsupported) => f.note(tr("Bu işlemcinin sıcaklığı okunamıyor.", "The temperature of this processor cannot be read.")),
                    _ => {}
                } }
            }
            f.toggle(tr("Ekran kartı", "Graphics card"), "", &mut s.show_gpu);
            if s.show_gpu { f.toggle(tr("Ekran kartı sıcaklığı", "Graphics card temperature"), "", &mut s.show_gpu_temperature); }
            f.toggle("RAM", "", &mut s.show_ram);
        }
        f.group(tr("Biçim", "Shape"));
        let all = [0.9, 1.0, 1.1, 1.25];
        if let Some(i) = f.choose(tr("Boyut", "Size"), "", &["%90", "%100", "%110", "%125"], index(&all, &s.island_scale)) { s.island_scale = all[i]; }
        let all = [0, 220, 500];
        if let Some(i) = f.choose(tr("İmleç gelince açılma", "Opening under the pointer"), "", &[tr("Hemen", "At once"), tr("Normal", "Normal"), tr("Yavaş", "Slow")], index(&all, &s.hover_delay_ms)) { s.hover_delay_ms = all[i]; }
        let all = [false, true];
        if !s.bar || !s.shell { if let Some(i) = f.choose(tr("Pencerenin üstündeyken", "Over a window"), tr("Üst çubuk açıkken buna gerek kalmaz", "Not needed with the menu bar"), &[tr("Mini çalar", "Mini player"), tr("İnce çizgi", "Thin line")], index(&all, &s.yield_to_top_windows)) { s.yield_to_top_windows = all[i]; } }
        if s.island_position != 0.5 && f.button(tr("Konum", "Position"), tr("Ctrl basılıyken sürükleyerek taşınır", "Move it by dragging with Ctrl held"), tr("Ortala", "Centre"), None) { s.island_position = 0.5; }
        else if s.island_position == 0.5 { f.note(tr("Adayı taşımak için Ctrl basılıyken sürükle.", "Drag the island with Ctrl held to move it.")); }
    }

    fn player(&mut self, f: &mut Form, s: &mut Settings) {
        f.group(tr("Açık ada", "The open island"));
        let all = [0, 5, 10, 15, 30];
        if let Some(i) = f.choose(tr("İleri / geri atlama", "Skip back / ahead"), "", &[tr("Yok", "Off"), "5", "10", "15", "30"], index(&all, &s.skip_seconds)) { s.skip_seconds = all[i]; }
        f.toggle(tr("Zamanlayıcı düğmesi", "Timer button"), "", &mut s.show_timer_button);
        f.toggle(tr("Ses düğmesi", "Sound button"), "", &mut s.show_sound_button);
        f.toggle(tr("Mikrofon düğmesi", "Microphone button"), "", &mut s.show_mic_button);
        f.toggle(tr("Süre dolunca ses çal", "Ring when time is up"), "", &mut s.timer_sound);
        f.group(tr("Ses", "Sound"));
        f.toggle(tr("Tekerlekle ses", "Volume by wheel"), tr("Adanın üzerinde tekerleği çevir", "Turn the wheel over the island"), &mut s.wheel_controls_volume);
        let all = [1, 2, 5];
        if let Some(i) = f.choose(tr("Bir adım", "One step"), "", &["%1", "%2", "%5"], index(&all, &s.wheel_step_percent)) { s.wheel_step_percent = all[i]; }
        f.group("GIF");
        let text = if s.gif_path.is_some() { tr("Açık çalarda, düğmelerin solunda oynar", "Plays in the open player, left of the buttons") } else { tr("Açık çalarda oynayacak bir GIF seç", "Choose a GIF to play in the open player") };
        if f.button(tr("GIF seç", "Choose a GIF"), text, tr("Seç…", "Choose…"), None) { f.cx.pick_gif(); }
        if s.gif_path.is_some() && f.button(tr("GIF'i kaldır", "Remove the GIF"), "", tr("Kaldır", "Remove"), None) && let Some(g) = s.gif_path.take() { crate::app::drop_gif(&f.cx.data.join("gif"), &g); }
        let apps: Vec<String> = { let mut a: Vec<String> = f.cx.services.players.iter().map(|p| p.app.clone()).collect(); a.extend(s.hidden_media_apps.iter().cloned()); a.sort(); a.dedup(); a };
        if !apps.is_empty() {
            f.group(tr("Kaynaklar", "Sources"));
            for a in apps {
                let mut on = !s.hidden_media_apps.contains(&a);
                let name = f.cx.app_name(&a);
                if f.toggle(if name.is_empty() { &a } else { &name }, "", &mut on) { if on { s.hidden_media_apps.retain(|i| *i != a); } else { s.hidden_media_apps.push(a.clone()); } }
            }
        }
    }

    fn search(&mut self, f: &mut Form, s: &mut Settings) {
        f.group(tr("Arama", "Search"));
        f.toggle(tr("Dosyalarda da ara", "Search files too"), "", &mut s.search_files);
        let all = ["https://www.google.com/search?q=", "https://duckduckgo.com/?q=", "https://www.bing.com/search?q=", "https://search.brave.com/search?q="];
        if let Some(i) = f.choose(tr("Web araması", "Web search"), "", &["Google", "Duck", "Bing", "Brave"], all.iter().position(|a| *a == s.search_web).unwrap_or(0)) { s.search_web = all[i].into(); }
        f.group(tr("Pano", "Clipboard"));
        f.toggle(tr("Pano geçmişi", "Clipboard history"), tr("Kopyaladıkların bu bilgisayarda kalır. Parola yöneticilerinin gizli işaretledikleri alınmaz.", "What you copy stays on this PC. What password managers mark as secret is left out."), &mut s.clipboard);
        if s.clipboard {
            f.toggle(tr("Resimleri de tut", "Keep pictures too"), "", &mut s.clipboard_pictures);
            f.toggle(tr("Kopyaladığından anlasın", "Understand what is copied"), tr("Bir fiyat, ölçü ya da randevu kopyalayınca ada karşılığını gösterir ya da takvime eklemeyi önerir", "Copy a price, a measure or an appointment and the island shows what it comes to, or offers to add it to the calendar"), &mut s.clipboard_hints);
            let all = [50, 200, 500];
            if let Some(i) = f.choose(tr("Kaç kopya tutulsun", "How many to keep"), "", &["50", "200", "500"], index(&all, &s.clipboard_keep)) { s.clipboard_keep = all[i]; }
        }
    }

    /// The keys the user pressed for `self.keys`.
    fn pressed(&mut self, cx: &mut Cx, c: Combo) {
        let Some(what) = self.keys.take() else { return };
        self.taken = None;
        let plain = !c.ctrl && !c.alt && !c.shift && !c.win;
        let name = match c.key { 0x1B if plain => return, 0x08 if plain => String::new(), _ if !c.may_be_taken() => { self.taken = Some(tr("Bu tuşlar başka işlere gerekli", "These keys are needed for other things").into()); return; } _ => c.name() };
        if !name.is_empty() && let Some(other) = combos::table(cx).iter().find(|t| t.0 == c && t.1 != what) {
            let other = combos::ALL.iter().find(|e| e.id == other.1).map_or("", |e| e.name());
            self.taken = Some(format!("{}: {other}", tr("Bu tuşlar kullanılıyor", "These keys are in use")));
            return;
        }
        if what == "mic" { if !cx.services.set_mic_key(&name) { self.taken = Some(tr("Bu tuşları başka bir program kullanıyor", "Another program uses these keys").into()); } cx.settings.mic_mute_hotkey = name; }
        else if combos::ALL.iter().any(|e| e.id == what && e.keys == name) { cx.settings.keys.remove(what); } else { cx.settings.keys.insert(what.into(), name); }
        cx.save();
    }

    fn keys(&mut self, f: &mut Form, s: &mut Settings) {
        f.group(tr("Windows tuşu", "The Windows key"));
        f.note(tr("Bu sayfadaki tuşlar, ZeiLand görev çubuğunun yerini aldığında geçerlidir.", "The keys on this page work while ZeiLand stands in for the taskbar."));
        f.toggle(tr("Bir kez: arama ve uygulamalar", "Once: search and apps"), "", &mut s.take_win_key);
        if s.take_win_key { f.toggle(tr("İki kez: bütün pencereler", "Twice: all windows"), "", &mut s.double_win); }
        f.toggle(tr("Basılı tut: tuş listesi", "Held: what the keys do"), "", &mut s.hold_win);
        f.toggle(tr("Basılıyken pencereyi sürükle", "Held: drag windows"), tr("Pencerenin her yerinden tutulur: sol düğme taşır, sağ düğme boyutlandırır. Ekranın kenarında ya da Shift ile yerine oturur.", "Takes a window anywhere: the left button moves, the right one sizes it. At an edge of the screen, or with Shift, it falls into place."), &mut s.win_drag);
        f.toggle(tr("Boşluk: hızlı bakış", "Space: quick look"), tr("Dosya Gezgini'nde ya da masaüstünde seçili dosyanın içini gösterir; oklarla sıradakine geçilir.", "Shows what is in the file chosen in Explorer or on the desktop; the arrows go on to the next one."), &mut s.quick_look);
        f.toggle(tr("Win+1…9: dock'taki uygulamalar", "Win+1…9: apps in the dock"), "", &mut s.take_win_numbers);
        f.toggle(tr("Alt+Tab: pencere geçişi", "Alt+Tab: switching windows"), "", &mut s.take_alt_tab);
        f.toggle(tr("Ses tuşları", "Volume keys"), tr("Ses, Windows'un kutusu yerine adada görünür", "The volume shows on the island instead of in Windows' box"), &mut s.take_volume_keys);

        f.toggle(tr("Tam ekran oyunda da çalışsınlar", "In full-screen games too"), tr("Hile koruması olan oyunlarda açıkken de çalışmazlar: bütün tuşlar oyuna kalır", "Even then not in games with a guard against cheats: every key belongs to those"), &mut s.keys_in_games);

        let line = |this: &mut Self, f: &mut Form, id: &'static str, title: &str, now: String| {
            let mine = this.keys == Some(id);
            let text = if mine { tr("Tuşlara bas…", "Press the keys…").to_owned() } else if now.is_empty() { tr("Yok", "None").into() } else { combos::shown(&now) };
            if f.button(title, if mine { tr("Esc vazgeçer, Backspace kaldırır", "Esc cancels, Backspace removes it") } else { "" }, &text, mine.then_some(accent())) {
                this.keys = if mine { None } else { Some(id) };
                this.taken = None;
                zei_shell::keys::record(!mine);
            }
        };
        for g in 0..3 {
            f.group(combos::group(g));
            for e in combos::ALL.iter().filter(|e| e.group == g) { line(self, f, e.id, e.name(), combos::of(f.cx, e.id).map(|c| c.name()).unwrap_or_default()); }
            if g == 2 { line(self, f, "mic", tr("Mikrofonu aç / kapat", "Microphone on / off"), s.mic_mute_hotkey.clone()); }
        }
        if let Some(t) = &self.taken { f.note(t); }
        if !s.keys.is_empty() && f.button(tr("Tuşları sıfırla", "Reset the keys"), "", tr("Sıfırla", "Reset"), None) { s.keys.clear(); }

        f.group(tr("Ekranın köşeleri", "Corners of the screen"));
        f.note(tr("Fareyi köşeye götürünce ne olsun?", "What happens when the pointer goes into a corner?"));
        for (i, name) in [tr("Sol üst", "Upper left"), tr("Sağ üst", "Upper right"), tr("Sol alt", "Lower left"), tr("Sağ alt", "Lower right")].into_iter().enumerate() {
            let now = s.corners.get(i).cloned().unwrap_or_default();
            let text = combos::ALL.iter().find(|e| e.id == now).map_or_else(|| crate::find::COMMANDS.iter().find(|c| c.0 == now).map_or(tr("Hiçbir şey", "Nothing"), |c| tr(c.3, c.4)), |e| e.name());
            if f.button(name, "", text, None) {
                let mut m = crate::menu::Menu::new(false).check(now.is_empty(), tr("Hiçbir şey", "Nothing"), move |cx| set_corner(cx, i, ""));
                for id in ["overview", "search", "control", "centre", "clipboard"] { if let Some(e) = combos::ALL.iter().find(|e| e.id == id) { m = m.check(now == id, e.name(), move |cx| set_corner(cx, i, id)); } }
                for id in ["desktop", "lock"] { if let Some(c) = crate::find::COMMANDS.iter().find(|c| c.0 == id) { m = m.check(now == id, tr(c.3, c.4), move |cx| set_corner(cx, i, id)); } }
                let p = crate::host::pointer();
                m.open(f.cx, At { screen: f.cx.drawing.0, x: p.x, y: p.y + 10.0 });
            }
        }
    }

    fn cards(&mut self, f: &mut Form, s: &mut Settings) {
        f.group("");
        if f.toggle(tr("Kartları göster", "Show the cards"), tr("Pencerelerin altında, masaüstünde dururlar. Sürükleyerek taşı, sağ tıklayarak boyutunu değiştir.", "They lie on the desktop, under all windows. Drag one to move it, right-click to change its size."), &mut s.show_cards) { f.cx.act(Action::Cards); }
        f.group(tr("Ekle", "Add"));
        for (k, glyph, colour, turkish, english) in crate::cards::KINDS {
            let n = s.cards.iter().filter(|c| c.kind == k).count();
            let there = match n { 0 => String::new(), 1 => tr("Masaüstünde", "On the desktop").into(), n => format!("{n} {}", tr("tane masaüstünde", "on the desktop")) };
            let title = tr(turkish, english);
            if !f.shows(title, &there) { continue; }
            let r = f.line(title, &there);
            f.ui.tile_of(Rect::centered(vec2(r.right() - 108.0, r.cy()), 24.0, 24.0), glyph, rgb(colour));
            if plain_button(f.ui, id(("card less", k as u8)), vec2(r.right() - 62.0, r.cy()), 14.0, icon::MINUS, Face::IconBold).click && let Some(c) = s.cards.iter().rev().find(|c| c.kind == k) { let n = c.id; f.cx.act(Action::Do(Box::new(move |cx| crate::cards::remove(cx, n)))); }
            if plain_button(f.ui, id(("card more", k as u8)), vec2(r.right() - 20.0, r.cy()), 16.0, icon::PLUS_CIRCLE, Face::IconFill).click { f.cx.act(Action::Do(Box::new(move |cx| crate::cards::add(cx, k)))); }
        }
        f.group(tr("Takvim ve bildirimlerin yanında", "Beside calendar and notifications"));
        for k in crate::cards::BESIDE {
            let mut on = crate::cards::is_beside(s, k);
            if f.toggle(crate::cards::name(k), "", &mut on) { crate::cards::put_beside(s, k, on); }
        }
        f.note(tr("Saate tıklayınca açılırlar. Orada sürükleyerek sırala, sağ tıklayarak boyutunu değiştir.", "A click on the clock opens them. Drag one there to sort them, right-click it to change its size."));
    }

    fn windows(&mut self, f: &mut Form, s: &mut Settings) {
        // The program one came for stands first.
        let chosen = f.cx.settings_program.clone();
        let mut apps: Vec<String> = s.programs.keys().cloned().collect();
        apps.sort_by_key(|a| (Some(a) != chosen.as_ref(), f.cx.app_name(a).to_lowercase()));
        let mut away: Option<String> = None;
        for a in apps {
            f.group(&f.cx.app_name(&a));
            let Some(p) = s.programs.get_mut(&a) else { continue };
            let all = [Spot::Same, Spot::Left, Spot::Middle, Spot::Right, Spot::Whole];
            if let Some(n) = f.choose(tr("Açılınca", "Opens"), "", &[tr("Aynı", "As it is"), tr("Sol", "Left"), tr("Orta", "Middle"), tr("Sağ", "Right"), tr("Tam", "Full")], index(&all, &p.place)) { p.place = all[n]; }
            f.toggle(tr("Hep üstte dursun", "Always on top"), "", &mut p.top);
            f.toggle(tr("Bildirimlerini gösterme", "Hide its notifications"), tr("Adada ve simgesinde görünmez", "Neither on the island nor on its icon"), &mut p.quiet);
            f.toggle(tr("Öndeyken gece ışığı kapansın", "No night light while in front"), tr("Renklerin doğru görünmesi gereken programlar için", "For programs that need true colours"), &mut p.no_night);
            f.toggle(tr("Öndeyken ekran kapanmasın", "Screen stays on while in front"), "", &mut p.awake);
            if f.cx.services.mode.is_some() {
                let all = [Pace::Same, Pace::Save, Pace::Fast];
                if let Some(n) = f.choose(tr("Öndeyken güç modu", "Power mode while in front"), "", &[tr("Aynı", "As it is"), tr("Verimli", "Efficient"), tr("Performans", "Performance")], index(&all, &p.pace)) { p.pace = all[n]; }
            }
            let all = [0, 30, 60, 120, 180];
            if let Some(n) = f.choose(tr("Günlük süre", "Time a day"), tr("Dolunca adada haber verir; ekran süresi açık olmalı", "Tells you on the island when it is up; needs screen time"), &[tr("Yok", "Off"), tr("30 dk", "30 min"), tr("1 sa", "1 h"), tr("2 sa", "2 h"), tr("3 sa", "3 h")], index(&all, &p.minutes)) { p.minutes = all[n]; if all[n] > 0 { s.screen_time = true; } }
            if f.button(tr("Bu ayarları sil", "Remove these settings"), "", tr("Sil", "Remove"), None) { away = Some(a); }
        }
        if let Some(a) = away { s.programs.remove(&a); if chosen == Some(a) { f.cx.settings_program = None; } }

        f.group(tr("Programa özel ayar", "Settings for a program"));
        if f.button(tr("Program ekle", "Add a program"), tr("Dock'taki simgesine sağ tıklayarak da açabilirsin", "A right click on its icon in the dock leads here too"), tr("Seç", "Choose"), Some(accent())) { choose_app(f.cx, tr("Hangi program?", "Which program?"), |cx, a| { cx.settings.programs.entry(a.clone()).or_default(); cx.settings_program = Some(a); }); }

        f.group(tr("Çekmece", "Drawer"));
        let key = crate::combos::of(f.cx, "drawer").map(|c| crate::combos::shown(&c.name())).unwrap_or_default();
        let name = crate::keep::drawer_app(f.cx).map(|a| f.cx.app_name(&a)).unwrap_or_default();
        let about = if key.is_empty() { tr("Yukarıdan kayarak gelen program", "The program that slides in from the top").to_owned() } else if crate::english() { format!("{key} slides it in from the top, and out again") } else { format!("{key} ile yukarıdan kayarak gelir, yine onunla gider") };
        if f.button(&name, &about, tr("Değiştir", "Change"), None) { choose_app(f.cx, tr("Çekmecede hangi program dursun?", "Which program for the drawer?"), |cx, a| cx.settings.drawer = Some(a)); }
        f.slide(tr("Yükseklik", "Height"), "", icon::ARROW_LINE_DOWN, (0.25, 1.0), &mut s.drawer_height);
        f.toggle(tr("Başka pencereye geçince gitsin", "Goes when another window is used"), "", &mut s.drawer_leaves);

        f.group(tr("Düzenler", "Sets"));
        let mut away: Option<usize> = None;
        for (i, x) in s.sets.iter().enumerate() {
            let mut names: Vec<String> = vec![];
            for w in &x.windows { let a = f.cx.app_name(&w.app); if !names.contains(&a) { names.push(a); } }
            if !f.shows(&x.name, &names.join(", ")) { continue; }
            let r = f.line(&x.name, &names.join(", "));
            if text_button(f.ui, id(("set open", i)), rect(r.right() - 116.0, r.cy() - 14.0, 74.0, 28.0), tr("Aç", "Open"), None).click { let n = x.name.clone(); f.cx.act(Action::Do(Box::new(move |cx| crate::keep::open_set(cx, &n)))); }
            if plain_button(f.ui, id(("set away", i)), vec2(r.right() - 16.0, r.cy()), 14.0, icon::TRASH, Face::Icon).click { away = Some(i); }
        }
        if let Some(i) = away { s.sets.remove(i); }
        if !f.finding() && self.asked(f, tr("Açık pencereleri bu adla kaydet", "Keep the open windows under this name"), tr("Kaydet", "Keep")) {
            let n = self.add.text().trim().to_owned();
            self.add = Field::default();
            f.cx.act(Action::Do(Box::new(move |cx| crate::keep::keep_set(cx, &n))));
        }
        f.note(tr("Aramaya adını yazınca da açılır. \"düzen kaydet iş\" yazarak da kaydedebilirsin.", "Its name in the search opens it too; \"layout save work\" keeps one."));
        f.group(tr("Yeniden başlatınca", "After a restart"));
        f.toggle(tr("Son açık pencereleri sor", "Ask about the last windows"), tr("Bilgisayar açılınca ada, kapanmadan önceki pencereleri açmayı önerir", "The island offers to open what was open before"), &mut s.reopen_last);
    }

    fn scenes(&mut self, f: &mut Form, s: &mut Settings) {
        f.note(tr("Bir mod birkaç ayarı birlikte değiştirir, bitince hepsini eski hâline getirir. Bu arada elle değiştirdiğine dokunmaz.", "A scene turns several settings at once and puts them all back when it ends. What you change by hand meanwhile is left alone."));
        let place = s.weather_place.is_some();
        for (i, x) in s.scenes.iter_mut().enumerate() {
            f.group(scenes::name(x.kind));
            let mut on = f.cx.scenes.on[i];
            let now = scenes::when(f.cx, i);
            if f.toggle(tr("Şimdi", "Now"), &now, &mut on) { let k = x.kind; f.cx.act(Action::Do(Box::new(move |cx| scenes::toggle(cx, k)))); }
            let (all, names): (Vec<When>, Vec<&str>) = match x.kind {
                SceneKind::Work => (vec![When::Hand, When::Hours], vec![tr("Elle", "By hand"), tr("Saatle", "By the clock")]),
                SceneKind::Game => (vec![When::Hand, When::Game], vec![tr("Elle", "By hand"), tr("Oyun açılınca", "With a game")]),
                SceneKind::Evening => (vec![When::Hand, When::Sun, When::Hours], vec![tr("Elle", "By hand"), tr("Güneşle", "By the sun"), tr("Saatle", "By the clock")]),
            };
            if let Some(n) = f.choose(tr("Ne zaman", "When"), "", &names, index(&all, &x.when)) { x.when = all[n]; }
            if x.when == When::Hours || x.when == When::Sun && !place { f.hours(tr("Saatler", "Hours"), if x.when == When::Sun { tr("Güneşin saati için Takvim ve hava sayfasında şehrini seç", "For the sun's hours choose your city under Calendar and weather") } else { "" }, &mut x.from, &mut x.to); }
            if x.when == When::Hours { f.toggle(tr("Yalnız hafta içi", "Weekdays only"), "", &mut x.weekdays); }
            f.toggle(tr("Rahatsız etme", "Do not disturb"), "", &mut x.quiet);
            f.toggle(tr("Gece ışığı", "Night light"), "", &mut x.night);
            f.toggle(tr("Koyu görünüm", "Dark mode"), "", &mut x.dark);
            f.toggle(tr("Dock ve üst çubuk çekilsin", "Dock and menu bar step aside"), "", &mut x.aside);
            if f.cx.services.mode.is_some() {
                let all = [Pace::Same, Pace::Save, Pace::Fast];
                if let Some(n) = f.choose(tr("Güç modu", "Power mode"), "", &[tr("Aynı", "As it is"), tr("Verimli", "Efficient"), tr("Performans", "Performance")], index(&all, &x.pace)) { x.pace = all[n]; }
            }
        }
    }

    fn page_of(&mut self, page: Page, f: &mut Form, s: &mut Settings) {
        match page {
            Page::General => self.general(f, s), Page::Dock => self.dock(f, s), Page::Bar => self.bar(f, s), Page::Island => self.island(f, s), Page::Player => self.player(f, s),
            Page::Keys => self.keys(f, s), Page::Windows => self.windows(f, s), Page::Cards => self.cards(f, s), Page::Scenes => self.scenes(f, s), Page::Day => self.day(f, s), Page::Usage => self.usage(f, s), Page::Search => self.search(f, s), Page::Shortcuts => self.shortcuts(f, s), Page::Display => self.display(f, s), Page::About => self.about(f, s),
        }
    }

    /// A line to type in, with a button at its end. True when it is to be taken.
    fn asked(&mut self, f: &mut Form, hint: &str, button: &str) -> bool {
        let l = f.r.cut_top(44.0);
        let c = f.ui.fill_soft();
        f.ui.round(l.inset_xy(0.0, 2.0), 20.0, c);
        let ink = f.ui.ink();
        self.add.draw(f.ui, f.cx, id("add"), rect(l.x + 18.0, l.y, l.w - 120.0, l.h), &TextStyle::new(13.5, 500).color(ink), hint, true);
        let go = !self.add.is_empty() && text_button(f.ui, id("take"), rect(l.right() - 90.0, l.y + 6.0, 84.0, l.h - 12.0), button, Some(accent())).click;
        go || std::mem::take(&mut self.enter) && !self.add.is_empty()
    }

    fn usage(&mut self, f: &mut Form, s: &mut Settings) {
        use crate::{plans, usage};
        let today = crate::agenda::now().date;
        f.group(tr("Ekran süresi", "Screen time"));
        if let Some(n) = f.choose(tr("Mola hatırlat", "Remind of a break"), tr("Bu kadar süre hiç kalkmazsan ada haber verir; oyun ve filmde susar", "The island says so after that long without a rest; not in games and films"), &[tr("Kapalı", "Off"), "30", "45", "60", "90"], index(&[0, 30, 45, 60, 90], &s.break_after)) { s.break_after = [0, 30, 45, 60, 90][n]; }
        f.toggle(tr("Ekran süresini say", "Count screen time"), tr("Hangi program ne kadar önde kaldı. Yalnızca bu bilgisayarda durur.", "How long each program was in front. Kept on this PC only."), &mut s.screen_time);
        if s.screen_time || f.cx.services.stage {
            usage::read(f.cx);
            let programs = f.cx.usage.all.programs(today, today);
            if !f.finding() && !f.cx.usage.all.days.is_empty() {
                let l = f.r.cut_top(132.0);
                let c = f.ui.fill_soft().fade(0.55);
                f.ui.round(l.inset_xy(0.0, 1.0), 13.0, c);
                let (ink, soft) = (f.ui.ink(), f.ui.soft());
                f.ui.text(tr("Bugün", "Today"), rect(l.x + 14.0, l.y + 14.0, 200.0, 16.0), &TextStyle::new(12.0, 560).color(soft));
                f.ui.text(&usage::length(f.cx.usage.all.total(today)), rect(l.x + 14.0, l.y + 32.0, 200.0, 32.0), &TextStyle::new(29.0, 700).own().color(ink));
                let days = (0..7i64).filter(|d| f.cx.usage.all.total(today.plus(-d)) > 0).count().max(1) as u32;
                let sum: u32 = (0..7).map(|d| f.cx.usage.all.total(today.plus(-d))).sum();
                f.ui.text(&format!("{} {}", tr("Günde ortalama", "On average"), usage::length(sum / days)), rect(l.x + 14.0, l.y + 68.0, 220.0, 16.0), &TextStyle::new(12.0, 500).color(soft));
                crate::cards::week(f.ui, f.cx, rect(l.x + 250.0, l.y + 14.0, l.w - 270.0, l.h - 26.0));
            }
            let most = programs.first().map_or(1, |p| p.1).max(1) as f32;
            for (app, n) in programs.into_iter().take(8) {
                let name = f.cx.app_name(&app);
                if !f.shows(&name, "") { continue; }
                let r = f.line("", "");
                let l = rect(r.right() - f.r.w + 28.0, r.y, f.r.w - 28.0, r.h);
                if let Some(img) = f.cx.icon(&app) { f.ui.image(&img, Rect::centered(vec2(l.x + 14.0, l.cy()), 26.0, 26.0), 1.0, 0.0); }
                let (ink, soft, back) = (f.ui.ink(), f.ui.soft(), f.ui.fill_soft());
                f.ui.text(&name, rect(l.x + 36.0, l.y, 180.0, l.h), &TextStyle::new(13.5, 540).color(ink));
                let bar = rect(l.x + 226.0, l.cy() - 3.0, l.w - 226.0 - 84.0, 6.0);
                f.ui.round(bar, 3.0, back);
                f.ui.round(rect(bar.x, bar.y, (bar.w * n as f32 / most).max(6.0), 6.0), 3.0, accent());
                f.ui.text(&usage::length(n), rect(l.right() - 80.0, l.y, 80.0, l.h), &TextStyle::new(12.5, 580).tabular().color(soft).right());
            }
            if !f.cx.usage.all.days.is_empty() && f.button(tr("Sayılanları sil", "Forget what was counted"), "", tr("Sil", "Remove"), None) { usage::forget(f.cx); }
        }

        f.group(tr("Yapay zekâ kullanımı", "AI usage"));
        // Looked for in the background, once while the page is open.
        if !std::mem::replace(&mut self.asked_agents, true) && !f.cx.services.stage { ask_agents(f.cx, None, None); }
        let agents = f.cx.services.agents.unwrap_or_default();
        if agents.there || f.cx.services.stage {
            let mut on = agents.limits;
            if f.toggle("Claude Code", tr("5 saatlik ve haftalık sınırı bu bilgisayardaki claude komutuna sorar; bu bir şey harcamaz. Token'ları kayıtlardan sayar, yazılanlara bakmaz. Ayar dosyasına bir satır ekler, kapatınca geri alır.", "Asks the claude command on this PC for the 5-hour and the weekly limit, which costs nothing. Counts tokens from what is kept, and reads no words. Puts one line into its settings, taken out again when off."), &mut on) { ask_agents(f.cx, Some(on), None); }
        }
        f.toggle("Codex", tr("Codex'in bu bilgisayarda tuttuğu oturumlardan yalnızca sınır satırını okur", "Reads only the line about limits from the sessions Codex keeps on this PC"), &mut s.plans_codex);
        let mut away: Option<String> = None;
        for u in &s.plans_from {
            let name = u.rsplit(['/', '\\']).next().unwrap_or(u).to_owned();
            if f.button(&name, u, tr("Kaldır", "Remove"), None) { away = Some(u.clone()); }
        }
        if let Some(u) = away { s.plans_from.retain(|x| *x != u); }
        f.toggle(tr("Üst çubukta göster", "Show on the menu bar"), tr("Her biri için küçük bir halka", "A small ring for each"), &mut s.bar_limits);
        f.toggle(tr("Azalınca haber ver", "Tell when little is left"), tr("Yüzde onun altına inince, bir kez", "Once, below ten percent"), &mut s.plans_warn);
        if !f.finding() {
            let now = crate::said::unix();
            plans::want(f.cx);
            if let Some(s) = f.cx.services.plans.spent.filter(|_| !plans::claude_told(f.cx)) {
                let n = plans::amount;
                f.note(&if crate::english() { format!("Claude: {} tokens today · {} in the last 5 hours · {} in 7 days", n(s.today()), n(s.five_hours), n(s.week())) } else { format!("Claude: bugün {} token · son 5 saatte {} · 7 günde {}", n(s.today()), n(s.five_hours), n(s.week())) });
            }
            for p in f.cx.services.plans.list.clone().iter() {
                let text = p.limits.iter().map(|l| format!("{} {}", plans::name(l), percent(l.left(now) * 100.0))).collect::<Vec<_>>().join(" · ");
                f.note(&format!("{}: {text} {}", p.name, tr("kaldı", "left")));
            }
        }

        f.group(tr("Ada üzerinden haber", "Word on the island"));
        f.toggle(tr("Programlar konuşabilsin", "Programs may speak"), "ZeiLand.exe --say \"…\" --text \"…\" --kind done", &mut s.programs_speak);
        if (agents.there || f.cx.services.stage) && s.programs_speak {
            let mut on = agents.words;
            if f.toggle(tr("Claude Code bitince ya da sorunca", "When Claude Code is done or asks"), tr("Ayar dosyasına iki satır ekler, kapatınca geri alır", "Puts two lines into its settings, and takes them out again"), &mut on) { ask_agents(f.cx, None, Some(on)); }
        }

        if !s.github.is_empty() {
            f.group("GitHub");
            let failed = f.cx.services.work.failed;
            crate::github::want(f.cx);
            if f.button(&s.github, if failed { tr("Bu adla bir sayfa bulunamadı", "No page found for this name") } else { tr("Herkese açık çalışma sayfası okunur", "The public activity page is read") }, tr("Kaldır", "Remove"), None) { s.github.clear(); }
            f.toggle(tr("Bugünkü sayı üst çubukta", "Today's number on the menu bar"), "", &mut s.bar_github);
        }
        if !f.finding() {
            f.group(tr("Ekle", "Add"));
            let text = self.add.text().trim().trim_matches('"').to_owned();
            if self.asked(f, tr("GitHub adın, ya da sınırları yazan bir dosya / https adresi", "Your GitHub name, or a file / https address with limits"), tr("Ekle", "Add")) {
                let source = text.starts_with("https://") || text.contains(['\\', '/']);
                if source { if !s.plans_from.contains(&text) && s.plans_from.len() < 6 { s.plans_from.push(text); } self.add = Field::default(); }
                else if zei_brain::github::is_name(&text) { s.github = text; self.add = Field::default(); }
            }
            f.note(tr("Dosya ya da adres şunu vermeli: {\"name\": \"…\", \"windows\": [{\"label\": \"Ay\", \"used\": 40, \"of\": 100, \"resets_at\": \"2027-01-01\"}]}", "The file or address has to give: {\"name\": \"…\", \"windows\": [{\"label\": \"Month\", \"used\": 40, \"of\": 100, \"resets_at\": \"2027-01-01\"}]}"));
        }
    }

    fn add_day(&mut self, f: &mut Form, s: &mut Settings) {
        f.group(tr("Ekle", "Add"));
        let text = self.add.text().trim().to_owned();
        let link = ["http://", "https://", "webcal://"].iter().any(|p| text.to_lowercase().starts_with(p));
        if self.asked(f, tr("Şehir adı ya da takvim adresi (iCal)", "City name or calendar address (iCal)"), if link { tr("Ekle", "Add") } else { tr("Ara", "Search") }) {
            if link { if !s.calendars.contains(&text) && s.calendars.len() < 12 { s.calendars.push(text.clone()); } self.add = Field::default(); } else { f.cx.agenda.find_town(&text); }
        }
        if !text.is_empty() && f.cx.agenda.towns_for == text {
            let towns = f.cx.agenda.towns.clone();
            if towns.is_empty() { f.note(tr("Böyle bir yer bulunamadı.", "No such place found.")); }
            for (i, t) in towns.iter().enumerate().take(6) {
                let l = f.r.cut_top(40.0);
                let k = row(f.ui, id(("town", i)), l.inset_xy(0.0, 1.0), false);
                let (ink, soft) = (f.ui.ink(), f.ui.soft());
                f.ui.icon(icon::MAP_PIN, vec2(l.x + 26.0, l.cy()), 18.0, f.ui.mark(), Face::IconFill);
                f.ui.text(&t.name, rect(l.x + 50.0, l.y, 220.0, l.h), &TextStyle::new(13.5, 560).color(ink));
                let around = [t.region.as_str(), t.country.as_str()].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(", ");
                f.ui.text(&around, rect(l.x + 270.0, l.y, l.w - 284.0, l.h), &TextStyle::new(12.0, 480).color(soft).right());
                if k.click { s.weather_place = Some(Place { name: t.name.clone(), latitude: t.latitude, longitude: t.longitude }); self.add = Field::default(); }
            }
        }
    }

    fn day(&mut self, f: &mut Form, s: &mut Settings) {
        // One field for both: an address is a calendar, everything else a town.
        if !f.finding() { self.add_day(f, s); }
        f.group(tr("Hava durumu", "Weather"));
        match s.weather_place.clone() {
            Some(p) => if f.button(&p.name, tr("open-meteo.com; yalnızca şehrin yaklaşık yeri sorulur", "open-meteo.com; only the city's rough place is asked for"), tr("Kaldır", "Remove"), None) { s.weather_place = None; },
            None => f.note(tr("Yukarıya şehrinin adını yaz. Yerin kendiliğinden bulunmaz, sormadan hiçbir yere gitmez.", "Type your city above. Your place is never looked up by itself.")),
        }
        f.group(tr("Takvimler", "Calendars"));
        for url in s.calendars.clone() {
            let (name, ok) = f.cx.agenda.calendar(&url).unwrap_or((String::new(), true));
            let host = url.split("://").nth(1).unwrap_or(&url).split('/').next().unwrap_or_default().to_owned();
            let sub = if ok { host.clone() } else { tr("Okunamadı, yeniden denenecek", "Could not be read, will try again").into() };
            if f.button(if name.is_empty() { &host } else { &name }, &sub, tr("Kaldır", "Remove"), None) { s.calendars.retain(|c| *c != url); }
        }
        f.note(tr("Google, Outlook ve iCloud takvimlerinin gizli iCal adresini yukarıya yapıştır. Adres yalnızca bu bilgisayarda durur; takvimler salt okunur.", "Paste the secret iCal address of a Google, Outlook or iCloud calendar above. It stays on this PC; calendars are read only."));
        let all = [None, Some(0), Some(5), Some(10), Some(30)];
        if let Some(i) = f.choose(tr("Etkinlikten önce haber ver", "Tell before an event"), "", &[tr("Yok", "Off"), tr("Anında", "At start"), "5", "10", "30"], index(&all, &s.remind_minutes)) { s.remind_minutes = all[i]; }
    }

    fn shortcuts(&mut self, f: &mut Form, s: &mut Settings) {
        if f.finding() { return; }
        f.group(tr("Adadaki kısayollar", "Shortcuts on the island"));
        let n = s.shortcuts.len();
        let mut change: Option<(usize, i32)> = None;
        for (i, x) in s.shortcuts.clone().iter().enumerate() {
            let l = f.r.cut_top(46.0);
            let c = f.ui.fill_soft().fade(0.55);
            f.ui.round(l.inset_xy(0.0, 1.0), 13.0, c);
            let img = match x.kind { ShortcutKind::App => f.cx.icon(&x.target), ShortcutKind::Website => None, _ => f.cx.file_icon(&x.target) };
            let at = vec2(l.x + 28.0, l.cy());
            match img { Some(p) => f.ui.image(&p, Rect::centered(at, 28.0, 28.0), 1.0, 0.0), None => { f.ui.squircle(Rect::centered(at, 28.0, 28.0), 7.0, accent()); f.ui.icon(icon::GLOBE, at, 17.0, ink_on(accent()), Face::IconFill); } }
            let ink = f.ui.ink();
            f.ui.text(&x.name, rect(l.x + 54.0, l.y, l.w - 180.0, l.h), &TextStyle::new(13.5, 540).color(ink));
            for (j, (g, d)) in [(icon::X, 0), (icon::CARET_DOWN, 1), (icon::CARET_UP, -1)].into_iter().enumerate() {
                if d == -1 && i == 0 || d == 1 && i + 1 == n { continue; }
                if plain_button(f.ui, id(("order", i, j)), vec2(l.right() - 24.0 - j as f32 * 32.0, l.cy()), 14.0, g, Face::IconBold).click { change = Some((i, d)); }
            }
        }
        match change { Some((i, 0)) => { s.shortcuts.remove(i); } Some((i, d)) => s.shortcuts.swap(i, (i as i32 + d) as usize), None => {} }
        if n == 0 { f.note(tr("Henüz kısayol yok.", "No shortcuts yet.")); }
        if n >= 8 { f.note(tr("En çok sekiz kısayol sığar.", "There is room for eight.")); return; }
        f.group(tr("Ekle", "Add"));
        let l = f.r.cut_top(44.0);
        let c = f.ui.fill_soft();
        f.ui.round(l.inset_xy(0.0, 2.0), 20.0, c);
        let ink = f.ui.ink();
        self.adding = true;
        self.add.draw(f.ui, f.cx, id("add"), l.inset_xy(18.0, 0.0), &TextStyle::new(13.5, 500).color(ink), tr("Uygulama adı, klasör yolu ya da site adresi", "App name, folder path or web address"), true);
        let q = self.add.text();
        let q = q.trim();
        if q.is_empty() { return; }
        let mut found: Vec<(Shortcut, String)> = vec![];
        // (A path on another computer is taken as it is: asking for it could take long.)
        let path = std::path::Path::new(q);
        if q.contains(['\\', '/']) && path.is_absolute() && (q.starts_with(r"\\") || path.exists()) {
            let name = path.file_stem().map_or(q.into(), |n| n.to_string_lossy().into_owned());
            found.push((Shortcut { kind: if if q.starts_with(r"\\") { path.extension().is_none() } else { path.is_dir() } { ShortcutKind::Folder } else { ShortcutKind::File }, target: q.into(), name }, tr("Dosya", "File").into()));
        } else if q.contains('.') && !q.contains(' ') {
            let bare = q.trim_start_matches("https://").trim_start_matches("http://").trim_start_matches("www.");
            found.push((Shortcut { kind: ShortcutKind::Website, target: if q.contains("://") { q.into() } else { format!("https://{q}") }, name: bare.split('/').next().unwrap_or(bare).into() }, tr("Site", "Website").into()));
        }
        let mut apps: Vec<(f32, Shortcut)> = f.cx.apps.list.iter().filter_map(|a| zei_core::text::score(q, &a.name).map(|v| (v, Shortcut { kind: ShortcutKind::App, target: a.id.clone(), name: a.name.clone() }))).collect();
        apps.sort_by(|a, b| b.0.total_cmp(&a.0));
        found.extend(apps.into_iter().take(6).map(|a| (a.1, tr("Uygulama", "App").to_owned())));
        for (x, what) in found {
            let l = f.r.cut_top(42.0);
            let t = row(f.ui, id(("found", &x.target)), l.inset_xy(0.0, 1.0), false);
            let img = match x.kind { ShortcutKind::App => f.cx.icon(&x.target), ShortcutKind::Website => None, _ => f.cx.file_icon(&x.target) };
            let at = vec2(l.x + 28.0, l.cy());
            match img { Some(p) => f.ui.image(&p, Rect::centered(at, 26.0, 26.0), 1.0, 0.0), None => f.ui.icon(icon::GLOBE, at, 20.0, f.ui.mark(), Face::IconFill) }
            let soft = f.ui.soft();
            f.ui.text(&x.name, rect(l.x + 54.0, l.y, l.w - 180.0, l.h), &TextStyle::new(13.5, 540).color(ink));
            f.ui.text(&what, rect(l.right() - 120.0, l.y, 106.0, l.h), &TextStyle::new(12.0, 480).color(soft).right());
            if t.click { s.shortcuts.push(x); self.add = Field::default(); break; }
        }
    }

    fn display(&mut self, f: &mut Form, s: &mut Settings) {
        f.group(tr("Her zaman açık ekran", "Always on display"));
        f.toggle(tr("Her zaman açık ekran", "Always on display"), tr("Karartılmış tam ekranda büyük bir saat", "A large clock on a dimmed full screen"), &mut s.aod_enabled);
        if f.button(tr("Dene", "Try it"), tr("Fare oynayınca kapanır", "Closes when the mouse moves"), tr("Göster", "Show"), None) { f.cx.show_aod = true; }
        if s.aod_enabled {
            let all = [AodTrigger::Idle, AodTrigger::Always];
            if let Some(i) = f.choose(tr("Ne zaman", "When"), "", &[tr("Boştayken", "When idle"), tr("Her zaman", "Always")], index(&all, &s.aod_trigger)) { s.aod_trigger = all[i]; }
            if s.aod_trigger == AodTrigger::Idle {
                let all = [1, 2, 5, 10];
                if let Some(i) = f.choose(tr("Kaç dakika sonra", "After minutes"), "", &["1", "2", "5", "10"], index(&all, &s.aod_idle_minutes)) { s.aod_idle_minutes = all[i]; }
            }
            if f.cx.screens.len() > 1 {
                let mut all: Vec<Option<String>> = vec![None, Some("*".into())];
                all.extend(f.cx.screens.iter().map(|x| Some(x.info.device.clone())));
                let names: Vec<String> = [tr("Adanınki", "The island's").to_owned(), tr("Hepsi", "All").into()].into_iter().chain((1..=f.cx.screens.len()).map(|n| n.to_string())).collect();
                let names: Vec<&str> = names.iter().map(String::as_str).collect();
                if let Some(i) = f.choose(tr("Ekran", "Screen"), "", &names, index(&all, &s.aod_screen)) { s.aod_screen = all[i].clone(); }
            }
        }
        f.group(tr("Gösterilenler", "What it shows"));
        for (name, v) in [(tr("Saat", "Clock"), &mut s.aod_clock), (tr("Tarih", "Date"), &mut s.aod_date), (tr("Çalan müzik", "Music playing"), &mut s.aod_media), (tr("Zamanlayıcı", "Timer"), &mut s.aod_timer), (tr("Pil", "Battery"), &mut s.aod_battery), (tr("Mikrofon ve kamera ışığı", "Microphone and camera lights"), &mut s.aod_privacy)] { f.toggle(name, "", v); }
    }

    fn sign(f: &mut Form) {
        f.r.cut_top(8.0);
        let l = f.r.cut_top(120.0);
        let at = Rect::centered(vec2(l.cx(), l.y + 40.0), 72.0, 72.0);
        f.ui.sign(at, false);
        let (ink, soft) = (f.ui.ink(), f.ui.soft());
        f.ui.text(&format!("ZeiLand {}", env!("CARGO_PKG_VERSION")), rect(l.x, l.y + 82.0, l.w, 22.0), &TextStyle::new(22.0, 700).own().color(ink).center());
        f.ui.text("ZEIGARN", rect(l.x, l.y + 104.0, l.w, 16.0), &TextStyle::new(11.5, 560).color(soft).center());
    }

    fn about(&mut self, f: &mut Form, s: &mut Settings) {
        if !f.finding() { Self::sign(f); }
        f.group(tr("Güncelleme", "Updates"));
        let status = f.cx.services.updater.as_ref().map(|u| u.status());
        let text = match status.as_ref().map(|s| (s.state, s.latest.clone().unwrap_or_default(), s.error)) {
            Some((update::State::Checking, ..)) => tr("Bakılıyor…", "Checking…").to_owned(),
            Some((update::State::Downloading, v, _)) => format!("{v} {}", tr("indiriliyor…", "is being downloaded…")),
            Some((update::State::Ready, v, _)) => format!("{v} {}", tr("hazır, uygun bir anda kurulacak", "is ready and will be installed at a good moment")),
            Some((update::State::Installing, v, _)) => format!("{v} {}", tr("kuruluyor…", "is being installed…")),
            Some((update::State::UpToDate, ..)) => tr("Sürüm güncel", "Up to date").into(),
            Some((update::State::Failed, _, e)) => match e { Some(update::Failure::Damaged) => tr("İndirilen dosya bozuktu, atıldı", "The download was damaged and thrown away"), Some(update::Failure::Denied) => tr("Kuruluma izin verilmedi", "The setup was not allowed to run"), _ => tr("GitHub'a ulaşılamadı", "GitHub could not be reached") }.into(),
            _ => String::new(),
        };
        if f.button(tr("Yeni sürüm", "New version"), &text, tr("Şimdi bak", "Check now"), None) && let Some(u) = &f.cx.services.updater { u.check(true); }
        f.toggle(tr("Kendiliğinden güncelle", "Update by itself"), tr("GitHub'daki sürümlere bakar, başka hiçbir yere bir şey göndermez.", "Looks at the releases on GitHub and sends nothing anywhere else."), &mut s.auto_update);
        f.group("");
        if f.button(tr("Kaynak kodu", "Source code"), tr("github.com/zeigarn/ZeiLand · ücretsiz; satılamaz, ZEIGARN adı geçmeden paylaşılamaz", "github.com/zeigarn/ZeiLand · free; not to be sold, nor passed on without the name ZEIGARN"), tr("Aç", "Open"), None) { f.cx.act(Action::Open("https://github.com/zeigarn/ZeiLand".into())); }
        let fresh = self.reported.is_some_and(|t| t.elapsed().as_secs() < 3);
        if fresh { f.cx.redraw_in(500); }
        if f.button(tr("Sorun raporu", "Problem report"), tr("Bir şey görünmüyor ya da çalışmıyorsa: sürüm, ekran ve son hatalar panoya kopyalanır, hiçbir yere gönderilmez", "If something is missing or does not work: version, screens and last faults are copied, nothing is sent anywhere"), if fresh { tr("Kopyalandı", "Copied") } else { tr("Kopyala", "Copy") }, None) {
            crate::clip_text::set(&crate::start::report(f.cx));
            self.reported = Some(std::time::Instant::now());
        }
        if f.button(tr("Tanıtım", "Welcome guide"), "", tr("Göster", "Show"), None) { s.welcome_shown = false; f.cx.show_welcome = true; }
        if f.button(tr("Ayarları sıfırla", "Reset settings"), tr("Kısayollar, dock ve GIF kalır", "Shortcuts, dock and GIF stay"), if self.sure { tr("Emin misin?", "Are you sure?") } else { tr("Sıfırla", "Reset") }, self.sure.then_some(RED)) {
            if self.sure {
                let old = std::mem::take(s);
                *s = Settings { shortcuts: old.shortcuts, gif_path: old.gif_path, dock_pins: old.dock_pins, launches: old.launches, tray_pinned: old.tray_pinned, language: old.language, shell: old.shell, welcome_shown: true, last_run_version: old.last_run_version, other: old.other, ..Settings::default() };
            }
            self.sure = !self.sure;
        }
    }
}

impl View for SettingsView {
    fn area(&mut self, _: &mut Cx, screen: &Screen, _: At) -> Rect {
        let k = screen.scale;
        let (w, h) = (((W + SIDE * 2.0) * k).round(), ((H.min(screen.area.h / k - 120.0) + SIDE * 2.0) * k).round());
        let at = vec2(screen.area.cx() - w / 2.0 + self.moved.x, screen.area.cy() - h / 2.0 + self.moved.y);
        rect(at.x.round(), at.y.round(), w, h)
    }
    fn opened(&mut self, _: &mut Cx) { self.add = Field::default(); self.find = Field::default(); self.seeking = false; (self.keys, self.taken, self.sure, self.asked) = (None, None, false, false); }
    fn stays(&self) -> bool { true }

    fn typed(&mut self, c: char, _: &mut Cx) {
        if self.types() { self.add.typed(c); return; }
        // The first letter alone would hide the page for nothing.
        self.seeking = true;
        self.find.typed(c);
    }
    fn key(&mut self, k: KeyPress, cx: &mut Cx) -> bool {
        // Without the hook (ZeiLand stands beside the taskbar) the keys arrive here.
        if self.keys.is_some() {
            if !(0x10..=0x12).contains(&k.code) && !matches!(k.code, 0x5B | 0x5C) {
                cx.recorded = Some(Combo { ctrl: k.ctrl, alt: k.alt, shift: k.shift, win: unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x5B) } < 0, key: k.code });
            }
            return true;
        }
        if k.code == 0x1B && (self.seeking || !self.find.is_empty()) { (self.find, self.seeking) = (Field::default(), false); return true; }
        if k.ctrl && k.code == 0x46 { self.seeking = true; return true; }
        if self.seeking { return self.find.key(k); }
        if matches!(self.page, Page::Day | Page::Usage | Page::Windows) && k.code == 0x0D { self.enter = true; return true; }
        self.types() && self.add.key(k)
    }

    fn draw(&mut self, ui: &mut Ui, cx: &mut Cx, room: Room) -> Option<Rect> {
        if let Some(p) = cx.settings_page.take() { self.page = p; (self.find, self.seeking) = (Field::default(), false); }
        if let Some(q) = cx.settings_find.take() { self.find.set(&q); self.seeking = true; }
        if let Some(c) = cx.recorded.take() { self.pressed(cx, c); }
        let all = room.all().inset(SIDE);
        ui.zoom(all.center(), 0.94 + 0.06 * room.open);
        let mut g = panel_glass(ui, cx, all, 28.0);
        g.tint = g.tint.alpha((g.tint.a + 0.16).min(0.94));
        ui.glass(&g);
        ui.back(id("sheet"), all);

        // ---- The pages, on a piece of glass of their own ----
        let side = rect(all.x + 10.0, all.y + 10.0, LEFT, all.h - 20.0);
        let dark = ui.dark;
        ui.glass(&Glass { shadow: 0.10, ..Glass::tile(Shape::new(side, 20.0), dark) });
        ui.call(id("close"), tr("Kapat", "Close"));
        if round_button(ui, id("close"), vec2(side.x + 24.0, side.y + 24.0), 8.0, ' ', Face::IconBold, Some(RED)).click { cx.act(Action::Hide(crate::cx::Panel::Settings)); }
        // What is typed anywhere looks for a setting.
        let look = rect(side.x + 10.0, side.y + 44.0, side.w - 20.0, 32.0);
        if ui.touch(id("find"), look).click { self.seeking = true; }
        let (c, soft, ink) = (ui.fill_soft(), ui.soft(), ui.ink());
        // It answers to the click at once, not only to the first letter.
        let on = ui.spring(id("find on"), self.seeking as u8 as f32, Feel::new(0.26, 0.72));
        ui.round(look, 16.0, c);
        if on > 0.004 {
            let (k, mark) = (on.clamp(0.0, 1.0), ui.mark());
            ui.round(look, 16.0, c.fade(k));
            ui.round_line(look.inset(-1.0 - 2.4 * on), 17.0 + 2.4 * on, 3.0, mark.alpha(0.22 * k));
            ui.round_line(look.inset(-0.2), 16.2, 1.5, mark.alpha(0.95 * k));
        }
        ui.icon(icon::MAGNIFYING_GLASS, vec2(look.x + 17.0, look.cy()), 14.0 + 2.0 * on, soft.mix(ui.mark(), on.clamp(0.0, 1.0)), Face::IconBold);
        // The text in it takes the click for itself.
        let t = self.find.draw(ui, cx, id("find field"), rect(look.x + 32.0, look.y, look.w - 62.0, look.h), &TextStyle::new(13.0, 500).color(ink), tr("Ayar ara", "Find a setting"), self.seeking);
        if t.held || t.click { self.seeking = true; }
        let press = ui.pressed_at();
        if std::mem::replace(&mut self.press, press) != press && self.find.is_empty() && !look.contains(press) { self.seeking = false; }
        if !self.find.is_empty() && plain_button(ui, id("find end"), vec2(look.right() - 16.0, look.cy()), 12.0, icon::X, Face::IconBold).click { (self.find, self.seeking) = (Field::default(), false); }
        let words: Vec<String> = zei_core::text::folded(self.find.text().trim()).split_whitespace().map(Into::into).collect();
        let finding = !words.is_empty();
        let mut y = side.y + 84.0;
        let step = ((side.bottom() - 6.0 - y) / PAGES.len() as f32).min(41.0);
        for (page, glyph, color, turkish, english) in PAGES {
            let r = rect(side.x + 8.0, y, side.w - 16.0, step - 3.0);
            let t = row(ui, id(("page", page)), r, page == self.page && !finding);
            let i = Rect::centered(vec2(r.x + 22.0, r.cy()), 25.0, 25.0);
            ui.tile_of(i, glyph, rgb(color));
            let ink = ui.ink();
            ui.text(tr(turkish, english), rect(r.x + 44.0, r.y, r.w - 50.0, r.h), &TextStyle::new(13.5, 560).color(ink));
            if t.click { (self.find, self.seeking) = (Field::default(), false); self.page = page; self.content = 0.0; self.keys = None; self.taken = None; zei_shell::keys::record(false); self.sure = false; self.add = Field::default(); ui.s.scrolls.remove(&id(("settings", page))); }
            y += step;
        }

        // ---- The page ----
        let body = rect(side.right() + 18.0, all.y + 4.0, all.right() - side.right() - 30.0, all.h - 8.0);
        let title = if finding { tr("Bulunan ayarlar", "Settings found") } else { PAGES.iter().find(|p| p.0 == self.page).map_or("", |p| tr(p.3, p.4)) };
        let ink = ui.ink();
        let head = rect(body.x, body.y, body.w, 50.0);
        ui.text(title, rect(head.x + 14.0, head.y + 4.0, head.w, head.h), &TextStyle::new(23.0, 700).own().color(ink));
        let view = rect(body.x, body.y + 52.0, body.w, body.h - 56.0);
        let key = if finding { id("settings found") } else { id(("settings", self.page)) };
        let scroll = scroll_begin(ui, key, view, self.content);
        let arrive = ui.spring_from(id(("arrive", self.page, finding)), 0.0, 1.0, Feel::new(0.3, 1.0));
        ui.save();
        ui.fade(arrive);
        let top = view.y - scroll + 14.0 * (1.0 - arrive);
        let before = cx.settings.clone();
        let mut s = before.clone();
        let mut f = Form { ui, cx, r: rect(view.x, top, view.w - 10.0, 20000.0), card: None, find: words, page: 0, told: None, title: String::new(), nth: 0 };
        self.adding = false;
        let page = self.page;
        for (i, p) in PAGES.iter().enumerate().filter(|p| finding || p.1.0 == page) { (f.page, f.nth) = (i, 0); self.page_of(p.0, &mut f, &mut s); }
        if finding && f.told.is_none() { f.find.clear(); f.note(tr("Böyle bir ayar yok.", "There is no such setting.")); }
        f.end();
        let content = f.r.y - top + 10.0;
        ui.restore();
        scroll_end(ui);
        if (content - self.content).abs() > 0.5 { self.content = content; ui.moving = true; }

        if s != before { cx.settings = s; cx.changed(&before); }

        // Taken by its head it moves.
        let t = ui.touch(id("head"), rect(head.x, head.y, head.w, head.h));
        if t.held {
            let p = crate::host::pointer();
            let from = *self.from.get_or_insert(p - self.moved);
            if p - from != self.moved { self.moved = p - from; cx.act(Action::Show(crate::cx::Panel::Settings, At { screen: room.screen, x: 0.0, y: 0.0 })); }
        } else { self.from = None; }
        Some(room.all())
    }
}
