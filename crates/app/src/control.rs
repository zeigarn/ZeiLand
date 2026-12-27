// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The control centre: tiles of glass floating over the desktop. A tile with more to show grows into a page.
use zei_audio::PlayerCommand;
use zei_core::{motion::Feel, *};
use zei_devices::{bluetooth, wifi};
use zei_gfx::{Face, Glass, Shape, TextStyle, icon};
use zei_machine::power::Mode;
use zei_shell::Screen;

use crate::{bar, cx::{Action, At, Cx, Room, View}, host::KeyPress, scenes, services as sv, tr, ui::{Id, Ui, id}, widgets::*};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum Page { #[default] None, Network, Bluetooth, Sound, Display, Power, Timer, Scenes, Limits }

const SIDE: f32 = 40.0;
const U: f32 = 72.0;
const G: f32 = 12.0;
const WIDE: f32 = U * 4.0 + G * 3.0;
const fn span(n: usize) -> f32 { U * n as f32 + G * (n as f32 - 1.0) }

#[derive(Default)]
pub struct Control { page: Page, last: Page, from: Rect, field: Field, joined: String, content: f32 }

impl Control {
    /// All tiles have the same corners, half of a small one, so that circles, bars and boxes are of one kind.
    fn tile(&self, ui: &mut Ui, cx: &Cx, r: Rect) { let g = tile_glass(ui, cx, r, U / 2.0); ui.glass(&g); }

    /// A wide button: its round part switches, the rest opens the page behind it.
    fn wide(&mut self, ui: &mut Ui, cx: &mut Cx, r: Rect, page: Page, glyph: char, on: bool, title: &str, sub: &str) -> bool {
        self.tile(ui, cx, r);
        let key = id(("wide", title.len(), page));
        let whole = ui.touch(key, r);
        let hot = ui.glow_of(key, whole.hot);
        if hot > 0.01 { let c = ui.fill_soft(); ui.round(r, r.h / 2.0, c.fade(hot * 0.5)); }
        let at = vec2(r.x + r.h / 2.0, r.cy());
        let t = round_button(ui, key ^ 2, at, r.h / 2.0 - 13.0, glyph, Face::IconFill, on.then_some(accent()));
        ui.call(key ^ 2, title);
        if page != Page::None { ui.is_on(key ^ 2, on); }
        let (ink, soft) = (ui.ink(), ui.soft());
        let text = rect(r.x + r.h - 4.0, r.y, r.w - r.h - 10.0, r.h);
        ui.text(title, rect(text.x, r.cy() - 17.0, text.w, 18.0), &TextStyle::new(13.5, 640).color(ink));
        ui.text(sub, rect(text.x, r.cy() + 1.0, text.w, 16.0), &TextStyle::new(11.5, 480).color(soft));
        if whole.click && page != Page::None { self.open(page, r); }
        t.click || (whole.click && page == Page::None)
    }

    fn small(&mut self, ui: &mut Ui, cx: &mut Cx, r: Rect, name: &str, glyph: char, on: Option<Color>, room: Room) -> bool {
        self.tile(ui, cx, r);
        let key = id(("small", name));
        let t = ui.touch(key, r);
        ui.call(key, name);
        let hot = ui.glow_of(key, t.hot || t.held);
        let lit = ui.spring(key, on.is_some() as u8 as f32, Feel::new(0.2, 1.0));
        let press = ui.spring(key ^ 1, t.held as u8 as f32, Feel::QUICK);
        if lit > 0.01 { let c = on.unwrap_or(accent()); ui.circle(r.center(), r.w / 2.0, c.alpha(0.96 * lit)); }
        if hot > 0.01 { let c = ui.fill_soft(); ui.circle(r.center(), r.w / 2.0, c.fade(hot * 0.6)); }
        let ink = ui.ink().mix(ink_on(on.unwrap_or(accent())), lit);
        ui.icon(glyph, r.center(), 27.0 * (1.0 - 0.1 * press), ink, Face::IconFill);
        if t.hot { cx.tip(name, room.desktop(vec2(r.cx(), r.bottom() + 6.0))); }
        t.click
    }

    fn open(&mut self, page: Page, from: Rect) { self.page = page; self.last = page; self.from = from; self.field = Field::default(); }

    /// A slider with a title on its own glass; the button at its end opens the page.
    #[allow(clippy::too_many_arguments)]
    fn level(&mut self, ui: &mut Ui, cx: &mut Cx, r: Rect, title: &str, glyph: char, v: f32, more: Option<(char, Page)>) -> Option<f32> {
        self.tile(ui, cx, r);
        let c = ui.soft();
        ui.text(title, rect(r.x + 22.0, r.y + 10.0, r.w - 60.0, 16.0), &TextStyle::new(12.0, 600).color(c));
        let bar = rect(r.x + 14.0, r.y + 32.0, r.w - 28.0 - if more.is_some() { 44.0 } else { 0.0 }, 30.0);
        let new = slider(ui, cx, id(("level", title)), bar, v, glyph, false);
        ui.call(id(("level", title)), title);
        if ui.is_heard() { ui.call(id(("more", title)), format!("{title}: {}", tr("ayrıntılar", "details"))); }
        if let Some((g, page)) = more && round_button(ui, id(("more", title)), vec2(r.right() - 32.0, bar.cy()), 16.0, g, Face::IconFill, None).click { self.open(page, r); }
        new
    }

    fn media(&mut self, ui: &mut Ui, cx: &mut Cx, r: Rect) {
        self.tile(ui, cx, r);
        let (ink, soft) = (ui.ink(), ui.soft());
        let Some(p) = cx.services.player.clone() else {
            let faint = ui.faint();
            ui.icon(icon::MUSIC_NOTES, vec2(r.cx(), r.cy() - 12.0), 30.0, faint, Face::IconFill);
            ui.text(tr("Çalan bir şey yok", "Nothing playing"), rect(r.x, r.cy() + 14.0, r.w, 18.0), &TextStyle::new(12.0, 520).color(soft).center());
            return;
        };
        let art = rect(r.x + 16.0, r.y + 16.0, 46.0, 46.0);
        match crate::island::cover(cx, &p) { Some((img, _)) => ui.image_cover(&img, art, 1.0, 14.0), None => { let c = ui.fill_soft(); ui.round(art, 14.0, c); ui.icon(icon::MUSIC_NOTE, art.center(), 22.0, soft, Face::IconFill); } }
        ui.text(&p.title, rect(art.right() + 10.0, r.y + 20.0, r.right() - art.right() - 24.0, 18.0), &TextStyle::new(13.0, 640).color(ink));
        ui.text(&p.artist, rect(art.right() + 10.0, r.y + 38.0, r.right() - art.right() - 24.0, 16.0), &TextStyle::new(11.5, 480).color(soft));
        if let Some((now, all)) = p.position() && all.as_secs() > 0 {
            let line = rect(r.x + 20.0, r.y + 78.0, r.w - 40.0, 4.0);
            let c = ui.fill_soft();
            ui.round(line, 2.0, c);
            ui.round(rect(line.x, line.y, line.w * (now.as_secs_f32() / all.as_secs_f32()).min(1.0), line.h), 2.0, ink.alpha(0.8));
            if p.playing { cx.redraw_in(1000); }
        }
        let y = r.bottom() - 32.0;
        for (i, (glyph, size, command, can)) in [(icon::SKIP_BACK, 20.0, PlayerCommand::Previous, p.can_previous), (if p.playing { icon::PAUSE } else { icon::PLAY }, 27.0, PlayerCommand::PlayPause, true), (icon::SKIP_FORWARD, 20.0, PlayerCommand::Next, p.can_next)].into_iter().enumerate() {
            ui.save();
            if !can { ui.fade(0.35); }
            ui.call(id(("media", i)), [tr("Önceki", "Previous"), if p.playing { tr("Duraklat", "Pause") } else { tr("Çal", "Play") }, tr("Sonraki", "Next")][i]);
            if plain_button(ui, id(("media", i)), vec2(r.cx() + (i as f32 - 1.0) * 46.0, y), size, glyph, Face::IconFill).click && can { cx.services.play(command); }
            ui.restore();
        }
    }

    fn main(&mut self, ui: &mut Ui, cx: &mut Cx, o: Vec2, room: Room) -> f32 {
        let col = |n: usize| o.x + (U + G) * n as f32;
        // Each comes in its turn; the brackets belong to `arrive`.
        macro_rules! comes { ($n:expr, $r:expr, $what:expr) => {{ ui.arrive($n, $r, room.open); let hit = $what; ui.restore(); hit }} }
        let mut y = o.y;

        let (glyph, name, on) = sv::network(cx);
        let wired = cx.services.net.wired.as_ref().is_some_and(|w| w.connected);
        if comes!(0, rect(col(0), y, span(2), U), self.wide(ui, cx, rect(col(0), y, span(2), U), Page::Network, glyph, on, if wired { tr("Ağ", "Network") } else { "Wi-Fi" }, &name)) && !wired { cx.services.set_wifi(!on); }
        let power = cx.services.blue.power;
        let with: Vec<&str> = cx.services.blue.devices.iter().filter(|d| d.connected).map(|d| d.name.as_str()).collect();
        let sub = match (power, with.as_slice()) { (bluetooth::Power::On, []) => tr("Açık", "On").into(), (bluetooth::Power::On, [one]) => one.to_string(), (bluetooth::Power::On, many) => format!("{} {}", many.len(), tr("aygıt", "devices")), (bluetooth::Power::Absent, _) => tr("Yok", "Not available").to_owned(), _ => tr("Kapalı", "Off").into() };
        if comes!(1, rect(col(0), y + U + G, span(2), U), self.wide(ui, cx, rect(col(0), y + U + G, span(2), U), Page::Bluetooth, icon::BLUETOOTH, power == bluetooth::Power::On, "Bluetooth", &sub)) { cx.services.set_bluetooth(power != bluetooth::Power::On); }
        comes!(1, rect(col(2), y, span(2), span(2)), self.media(ui, cx, rect(col(2), y, span(2), span(2))));
        y += span(2) + G;

        let quiet = cx.services.quiet;
        let scene = scenes::active(cx).map(|s| s.kind);
        let (glyph, sub) = match scene { Some(k) => (scenes::glyph(k), scenes::name(k)), None => (icon::MOON, if quiet == Some(true) { tr("Rahatsız etme", "Do not disturb") } else { tr("Kapalı", "Off") }) };
        if comes!(2, rect(col(0), y, span(2), U), self.wide(ui, cx, rect(col(0), y, span(2), U), Page::Scenes, glyph, quiet == Some(true) || scene.is_some(), tr("Odak", "Focus"), sub)) { match scene { Some(k) => scenes::toggle(cx, k), None => sv::toggle_quiet(cx) } }
        let dark = cx.dark;
        if comes!(3, rect(col(2), y, U, U), self.small(ui, cx, rect(col(2), y, U, U), tr("Koyu görünüm", "Dark mode"), icon::CIRCLE_HALF, dark.then_some(CREAM), room)) { sv::toggle_dark(cx); }
        let night = cx.services.night == Some(true);
        if comes!(3, rect(col(3), y, U, U), self.small(ui, cx, rect(col(3), y, U, U), tr("Gece ışığı", "Night light"), icon::SUN_HORIZON, night.then_some(ORANGE), room)) { sv::toggle_night(cx); }
        y += U + G;

        if let Some(m) = cx.services.monitors.first().cloned() {
            let more = (cx.services.monitors.len() > 1).then_some((icon::MONITOR, Page::Display));
            if let Some(v) = comes!(4, rect(o.x, y, WIDE, 76.0), self.level(ui, cx, rect(o.x, y, WIDE, 76.0), tr("Ekran parlaklığı", "Display"), icon::SUN, m.percent as f32 / 100.0, more)) { cx.services.set_brightness(&m.id, (v * 100.0).round() as u8); }
            y += 76.0 + G;
        }
        let v = cx.services.volume;
        let phones = cx.services.output().is_some_and(|d| d.headphones);
        if let Some(n) = comes!(5, rect(o.x, y, WIDE, 76.0), self.level(ui, cx, rect(o.x, y, WIDE, 76.0), tr("Ses", "Sound"), sv::sound_icon(v.level, v.muted), if v.muted { 0.0 } else { v.level }, Some((if phones { icon::HEADPHONES } else { icon::SPEAKER_HIGH }, Page::Sound)))) { cx.services.set_volume(n); }
        y += 76.0 + G;

        let off = cx.services.mic.muted;
        if comes!(6, rect(col(0), y, U, U), self.small(ui, cx, rect(col(0), y, U, U), if off { tr("Mikrofonu aç", "Unmute microphone") } else { tr("Mikrofonu kapat", "Mute microphone") }, if off { icon::MICROPHONE_SLASH } else { icon::MICROPHONE }, off.then_some(RED), room)) { cx.services.toggle_mic(); }
        if comes!(6, rect(col(1), y, U, U), self.small(ui, cx, rect(col(1), y, U, U), tr("Ekran görüntüsü", "Screenshot"), icon::CAMERA, None, room)) { cx.act(Action::HideAll); sv::command(cx, "screenshot"); }
        let running = cx.services.timer.is_some();
        if comes!(7, rect(col(2), y, U, U), self.small(ui, cx, rect(col(2), y, U, U), tr("Zamanlayıcı", "Timer"), icon::TIMER, running.then_some(ORANGE), room)) { self.open(Page::Timer, rect(col(2), y, U, U)); }
        if comes!(7, rect(col(3), y, U, U), self.small(ui, cx, rect(col(3), y, U, U), tr("Güç", "Power"), icon::POWER, None, room)) { self.open(Page::Power, rect(col(3), y, U, U)); }
        y += U;
        y - o.y
    }

    /// The head of a page with the way back. Returns whether its switch was pressed.
    fn head(&mut self, ui: &mut Ui, r: &mut Rect, title: &str, on: Option<bool>) -> bool {
        let line = r.cut_top(44.0);
        if plain_button(ui, id("back"), vec2(line.x + 18.0, line.cy()), 17.0, icon::CARET_LEFT, Face::IconBold).click { self.page = Page::None; }
        let ink = ui.ink();
        ui.text(title, rect(line.x + 38.0, line.y, line.w - 100.0, line.h), &TextStyle::new(17.0, 700).own().color(ink));
        on.is_some_and(|on| switch(ui, id(("page switch", title)), vec2(line.right() - 34.0, line.cy()), on))
    }

    #[allow(clippy::too_many_arguments)]
    fn entry(&self, ui: &mut Ui, r: &mut Rect, key: Id, glyph: char, on: bool, title: &str, sub: &str, end: &[(char, f32)]) -> crate::ui::Touch {
        let line = r.cut_top(46.0).inset_xy(6.0, 1.0);
        let t = row(ui, key, line, false);
        let at = vec2(line.x + 24.0, line.cy());
        let back = if on { accent() } else { ui.fill_soft() };
        ui.circle(at, 15.0, back);
        let ink = ui.ink();
        ui.icon(glyph, at, 16.5, if on { ink_on(accent()) } else { ink }, Face::IconFill);
        let mut w = line.w - 60.0;
        let mut x = line.right() - 18.0;
        for (g, size) in end { let c = ui.soft(); ui.icon(*g, vec2(x, line.cy()), *size, c, Face::IconFill); x -= 20.0; w -= 20.0; }
        if sub.is_empty() { ui.text(title, rect(line.x + 48.0, line.y, w, line.h), &TextStyle::new(13.5, 540).color(ink)); }
        else {
            let soft = ui.soft();
            ui.text(title, rect(line.x + 48.0, line.cy() - 17.0, w, 18.0), &TextStyle::new(13.5, 560).color(ink));
            ui.text(sub, rect(line.x + 48.0, line.cy() + 1.0, w, 16.0), &TextStyle::new(11.5, 480).color(soft));
        }
        t
    }
    fn rule(&self, ui: &mut Ui, r: &mut Rect) { let l = r.cut_top(13.0); let c = ui.line_soft(); ui.fill(rect(l.x + 16.0, l.cy(), l.w - 32.0, 1.0), c); }
    fn label(&self, ui: &mut Ui, r: &mut Rect, text: &str) { let l = r.cut_top(26.0); heading(ui, text, l.inset_xy(16.0, 0.0)); }
    fn link(&self, ui: &mut Ui, cx: &mut Cx, r: &mut Rect, text: &str, page: &str) {
        let l = r.cut_top(38.0).inset_xy(6.0, 2.0);
        let t = row(ui, id(("link", page)), l, false);
        let c = ui.ink();
        ui.text(text, l.inset_xy(12.0, 0.0), &TextStyle::new(13.0, 540).color(c));
        if t.click { cx.act(Action::HideAll); cx.act(Action::Open(format!("ms-settings:{page}"))); }
    }

    fn network(&mut self, ui: &mut Ui, cx: &mut Cx, r: &mut Rect) {
        let net = cx.services.net.clone();
        let on = net.power == wifi::Power::On;
        if self.head(ui, r, if net.adapter.is_some() { "Wi-Fi" } else { tr("Ağ", "Network") }, net.adapter.is_some().then_some(on)) { cx.services.set_wifi(!on); }
        if let Some(w) = &net.wired {
            let sub = if !w.connected { tr("Kablo takılı değil", "Cable unplugged") } else if w.internet { tr("İnternete bağlı", "Connected") } else { tr("İnternet yok", "No internet") };
            self.entry(ui, r, id("wired"), icon::NETWORK, w.connected, if w.name.is_empty() { tr("Kablolu ağ", "Ethernet") } else { &w.name }, sub, &[]);
        }
        if on {
            if net.wired.is_some() { self.rule(ui, r); }
            cx.services.scan_wifi();
            cx.redraw_in(15_000);
            match net.access {
                wifi::Access::Denied => { self.link(ui, cx, r, tr("Ağ listesi için konum izni gerekli…", "The list needs the location permission…"), "privacy-location"); }
                _ if net.networks.is_empty() => { let l = r.cut_top(40.0); let c = ui.soft(); ui.text(if net.scanning { tr("Ağlar aranıyor…", "Looking for networks…") } else { tr("Ağ bulunamadı", "No networks found") }, l.inset_xy(16.0, 0.0), &TextStyle::new(12.5, 500).color(c)); }
                _ => for n in net.networks.iter().take(9) {
                    let sub = if n.connected { tr("Bağlı", "Connected") } else if net.joining.as_ref() == Some(&n.ssid) { tr("Bağlanıyor…", "Joining…") } else { "" };
                    let end: &[(char, f32)] = if n.lock == wifi::Lock::Open { &[] } else { &[(icon::LOCK_SIMPLE, 13.0)] };
                    let t = self.entry(ui, r, id(("net", &n.ssid)), sv::wave_icon(n.signal), n.connected, &n.ssid, sub, end);
                    if t.click { cx.services.join(n); }
                    if let Some((name, wrong)) = cx.services.password.clone() && name == n.ssid {
                        if self.joined != name { self.joined = name.clone(); self.field = Field::default(); }
                        let l = r.cut_top(44.0).inset_xy(16.0, 5.0);
                        let c = ui.fill_soft();
                        ui.round(l, l.h / 2.0, c);
                        let ink = ui.ink();
                        self.field.draw(ui, cx, id("password"), rect(l.x + 14.0, l.y, l.w - 96.0, l.h), &TextStyle::new(13.5, 500).color(ink), if wrong { tr("Parola yanlış, yeniden dene", "Wrong password, try again") } else { tr("Parola", "Password") }, true);
                        if text_button(ui, id("join"), rect(l.right() - 78.0, l.y + 3.0, 75.0, l.h - 6.0), tr("Bağlan", "Join"), Some(accent())).click { self.join(cx); }
                    }
                },
            }
        }
        self.rule(ui, r);
        self.link(ui, cx, r, tr("Ağ ayarları…", "Network settings…"), "network");
    }
    fn join(&mut self, cx: &mut Cx) { if !self.field.is_empty() { cx.services.join_with(&self.joined, &self.field.text()); } }

    fn bluetooth(&mut self, ui: &mut Ui, cx: &mut Cx, r: &mut Rect) {
        let on = cx.services.blue.power == bluetooth::Power::On;
        if self.head(ui, r, "Bluetooth", Some(on)) { cx.services.set_bluetooth(!on); }
        if on {
            for d in cx.services.blue.devices.clone().iter().take(10) {
                let failed = cx.services.failed.as_ref().is_some_and(|f| f.0 == d.id && f.1.elapsed().as_secs() < 6);
                let sub = match (d.connected, d.battery) { (true, Some(b)) => format!("{} · {}", tr("Bağlı", "Connected"), percent(b)), (true, None) => tr("Bağlı", "Connected").into(), _ if failed => tr("Bağlanılamadı", "Could not connect").into(), _ => tr("Bağlı değil", "Not connected").into() };
                if self.entry(ui, r, id(("blue", &d.id)), sv::blue_icon(d.kind), d.connected, &d.name, &sub, &[]).click && d.switchable() { cx.services.connect(&d.id, !d.connected); }
            }
        }
        self.rule(ui, r);
        self.link(ui, cx, r, tr("Bluetooth ayarları…", "Bluetooth settings…"), "bluetooth");
    }

    fn sound(&mut self, ui: &mut Ui, cx: &mut Cx, r: &mut Rect) {
        self.head(ui, r, tr("Ses", "Sound"), None);
        let v = cx.services.volume;
        let l = r.cut_top(42.0).inset_xy(16.0, 5.0);
        if let Some(n) = slider(ui, cx, id("page volume"), l, if v.muted { 0.0 } else { v.level }, sv::sound_icon(v.level, v.muted), false) { cx.services.set_volume(n); }
        for (name, list) in [(tr("Çıkış", "Output"), cx.services.outputs.clone()), (tr("Giriş", "Input"), cx.services.inputs.clone())] {
            if list.is_empty() { continue; }
            self.label(ui, r, name);
            let input = name == tr("Giriş", "Input");
            for d in list.iter().take(6) {
                let glyph = if input { icon::MICROPHONE } else if d.headphones { icon::HEADPHONES } else { icon::SPEAKER_HIGH };
                let sub = match d.battery { Some(b) => format!("{} · {}", d.description, percent(b)), None => d.description.clone() };
                if self.entry(ui, r, id(("device", &d.id)), glyph, d.default, &d.name, &sub, &[]).click { cx.services.use_device(&d.id); }
            }
        }
        let apps: Vec<_> = cx.services.mixer.iter().filter(|a| !a.system).cloned().collect();
        if !apps.is_empty() {
            self.label(ui, r, tr("Uygulamalar", "Apps"));
            for a in apps.iter().take(8) {
                let l = r.cut_top(40.0).inset_xy(16.0, 5.0);
                if let Some(i) = cx.file_icon(&a.path) { ui.image(&i, Rect::centered(vec2(l.x + 13.0, l.cy()), 24.0, 24.0), if a.muted { 0.4 } else { 1.0 }, 0.0); }
                let t = ui.touch(id(("app mute", &a.id)), rect(l.x, l.y, 28.0, l.h));
                ui.call(id(("app mute", &a.id)), &a.name);
                ui.is_on(id(("app mute", &a.id)), !a.muted);
                ui.call(id(("app volume", &a.id)), &a.name);
                if t.click { cx.services.set_app_muted(&a.id, !a.muted); }
                if t.hot { cx.tip(&a.name, room_at(ui, cx, vec2(l.x + 13.0, l.bottom()))); }
                if let Some(n) = slider(ui, cx, id(("app volume", &a.id)), rect(l.x + 36.0, l.y + 2.0, l.w - 36.0, l.h - 4.0), if a.muted { 0.0 } else { a.level }, sv::sound_icon(a.level, a.muted), false) { cx.services.set_app_volume(&a.id, n); }
            }
        }
        self.rule(ui, r);
        self.link(ui, cx, r, tr("Ses ayarları…", "Sound settings…"), "sound");
    }

    fn display(&mut self, ui: &mut Ui, cx: &mut Cx, r: &mut Rect) {
        self.head(ui, r, tr("Ekranlar", "Displays"), None);
        for m in cx.services.monitors.clone() {
            self.label(ui, r, if m.name.is_empty() { tr("Dahili ekran", "Built-in display") } else { &m.name });
            let l = r.cut_top(40.0).inset_xy(16.0, 4.0);
            if let Some(v) = slider(ui, cx, id(("light", &m.id)), l, m.percent as f32 / 100.0, icon::SUN, false) { cx.services.set_brightness(&m.id, (v * 100.0).round() as u8); }
        }
        self.rule(ui, r);
        self.link(ui, cx, r, tr("Ekran ayarları…", "Display settings…"), "display");
    }

    fn power(&mut self, ui: &mut Ui, cx: &mut Cx, r: &mut Rect) {
        self.head(ui, r, tr("Güç", "Power"), None);
        if let Some(now) = cx.services.mode {
            self.label(ui, r, tr("Güç modu", "Power mode"));
            for (m, g, name) in [(Mode::Efficiency, icon::LEAF, tr("Verimli", "Efficient")), (Mode::Balanced, icon::CIRCLE_HALF, tr("Dengeli", "Balanced")), (Mode::Performance, icon::ROCKET_LAUNCH, tr("En iyi performans", "Best performance"))] {
                if self.entry(ui, r, id(("mode", g)), g, m == now, name, "", &[]).click { sv::set_mode(cx, m); }
            }
            self.rule(ui, r);
        }
        self.label(ui, r, tr("Sonra kapat", "Shut down later"));
        if let Some(p) = cx.services.planned.clone() {
            let left = p.at.saturating_duration_since(std::time::Instant::now()).as_secs();
            cx.redraw_in(1000);
            if self.entry(ui, r, id("planned"), icon::CLOCK_COUNTDOWN, true, sv::planned_name(p.what), &format!("{} · {}", sv::span(left), tr("vazgeçmek için tıkla", "click to cancel")), &[(icon::X, 13.0)]).click { cx.services.planned = None; }
        } else {
            let l = r.cut_top(40.0).inset_xy(12.0, 5.0);
            let w = (l.w - 18.0) / 4.0;
            for (i, (m, name)) in [(15u64, tr("15 dk", "15 min")), (30, tr("30 dk", "30 min")), (60, tr("1 saat", "1 hour")), (120, tr("2 saat", "2 hours"))].into_iter().enumerate() {
                if text_button(ui, id(("later", m)), rect(l.x + i as f32 * (w + 6.0), l.y, w, l.h), name, None).click { sv::plan(cx, "off", m * 60); }
            }
        }
        self.rule(ui, r);
        for (what, g, name) in [("lock", icon::LOCK, tr("Kilitle", "Lock")), ("sleep", icon::MOON, tr("Uyut", "Sleep")), ("restart", icon::ARROW_CLOCKWISE, tr("Yeniden başlat", "Restart")), ("off", icon::POWER, tr("Bilgisayarı kapat", "Shut down")), ("sign-out", icon::SIGN_OUT, tr("Oturumu kapat", "Sign out"))] {
            if self.entry(ui, r, id(("power", what)), g, false, name, "", &[]).click {
                cx.act(Action::HideAll);
                if matches!(what, "lock" | "sleep") { sv::power(what); } else { cx.act(Action::Do(Box::new(move |cx| bar::confirm_power(cx, what)))); }
            }
        }
    }

    /// What is left of each limit, when it starts over, and whether it lasts.
    fn limits(&mut self, ui: &mut Ui, cx: &mut Cx, r: &mut Rect) {
        use crate::plans;
        plans::want_closely(cx);
        cx.redraw_in(30_000);
        let top = *r;
        let told = !cx.services.plans.list.is_empty();
        self.head(ui, r, if told { tr("Kalan kullanım", "What is left") } else { tr("Yapay zekâ kullanımı", "AI usage") }, None);
        if plain_button(ui, id("limits settings"), vec2(top.right() - 26.0, top.y + 22.0), 16.0, icon::GEAR_SIX, Face::IconFill).click { cx.act(Action::HideAll); crate::settings_ui::open_at(cx, crate::settings_ui::Page::Usage); }
        let (ink, soft, back) = (ui.ink(), ui.soft(), ui.fill_soft());
        let now = crate::said::unix();
        let all = cx.services.plans.list.clone();
        let spent = cx.services.plans.spent.filter(|_| !plans::claude_told(cx));
        if all.is_empty() && spent.is_none() { let l = r.cut_top(60.0); ui.text(tr("Henüz bilgi yok. Ayarlardan Claude Code'u bağlayabilir ya da Codex'i açabilirsin.", "Nothing yet. Connect Claude Code or turn on Codex in the settings."), l.inset_xy(18.0, 6.0), &TextStyle::new(12.5, 500).lines(3).color(soft)); }
        if let Some(s) = spent {
            let l = r.cut_top(28.0).inset_xy(18.0, 0.0);
            ui.text("Claude", l, &TextStyle::new(14.0, 660).color(ink));
            ui.text(tr("kullanılan token", "tokens used"), l, &TextStyle::new(11.5, 500).color(soft).right());
            for (name, n) in [(tr("Son 5 saat", "Last 5 hours"), s.five_hours), (tr("Bugün", "Today"), s.today()), (tr("Son 7 gün", "Last 7 days"), s.week())] {
                let l = r.cut_top(24.0).inset_xy(18.0, 0.0);
                ui.text(name, l, &TextStyle::new(12.5, 540).color(ink));
                ui.text(&plans::amount(n), l, &TextStyle::new(12.5, 640).tabular().color(ink).right());
            }
            let l = r.cut_top(66.0).inset_xy(18.0, 0.0);
            crate::cards::columns(ui, rect(l.x, l.y + 8.0, l.w, l.h - 8.0), s.days.map(|d| d as f32), 1.0);
            let l = r.cut_top(44.0).inset_xy(18.0, 4.0);
            ui.text(tr("Kalan yüzde için claude komutu bu bilgisayarda kurulu ve hesabına bağlı olmalı.", "For what is left, the claude command has to be on this PC and signed in."), l, &TextStyle::new(11.5, 480).lines(2).color(soft));
        }
        for (i, p) in all.iter().enumerate() {
            if i > 0 || spent.is_some() { self.rule(ui, r); }
            let l = r.cut_top(28.0).inset_xy(18.0, 0.0);
            ui.text(&p.name, l, &TextStyle::new(14.0, 660).color(ink));
            // Old numbers say how old they are.
            if now - p.at > 15 * 60 { ui.text(&crate::clipboard::ago(std::time::UNIX_EPOCH + std::time::Duration::from_secs(p.at as u64)), l, &TextStyle::new(11.5, 500).color(soft).right()); }
            for (j, x) in p.limits.iter().enumerate() {
                let l = r.cut_top(54.0).inset_xy(18.0, 0.0);
                let left = x.left(now);
                ui.text(&plans::name(x), rect(l.x, l.y + 2.0, l.w, 18.0), &TextStyle::new(12.5, 560).color(ink));
                ui.text(&format!("{} {}", percent(left * 100.0), tr("kaldı", "left")), rect(l.x, l.y + 2.0, l.w, 18.0), &TextStyle::new(12.5, 640).tabular().color(ink).right());
                let bar = rect(l.x, l.y + 23.0, l.w, 7.0);
                ui.round(bar, 3.5, back);
                let v = ui.spring(id(("limit", i, j)), left, Feel::new(0.5, 1.0)).clamp(0.0, 1.0);
                if v > 0.003 { ui.round(rect(bar.x, bar.y, (bar.w * v).max(7.0), 7.0), 3.5, plans::colour(left)); }
                let look = plans::outlook(p, x, now);
                let text = [plans::again(x, now), look.as_ref().map(|o| o.0.clone())].into_iter().flatten().collect::<Vec<_>>().join(" · ");
                ui.text(&text, rect(l.x, l.y + 33.0, l.w, 16.0), &TextStyle::new(11.5, 480).color(if look.is_some_and(|o| !o.1) { if ui.dark { ORANGE } else { RED.mix(INK, 0.3) } } else { soft }));
            }
            if p.name == "Claude" && let Some(s) = cx.services.plans.spent.filter(|s| s.week() > 0) {
                let l = r.cut_top(24.0).inset_xy(18.0, 0.0);
                ui.text(tr("Token · bugün / 7 gün", "Tokens · today / 7 days"), l, &TextStyle::new(12.0, 540).color(soft));
                ui.text(&format!("{} / {}", plans::amount(s.today()), plans::amount(s.week())), l, &TextStyle::new(12.0, 600).tabular().color(ink).right());
            }
        }
    }

    fn scenes(&mut self, ui: &mut Ui, cx: &mut Cx, r: &mut Rect) {
        self.head(ui, r, tr("Odak", "Focus"), None);
        let quiet = cx.services.quiet == Some(true);
        if self.entry(ui, r, id("quiet"), icon::MOON, quiet, tr("Rahatsız etme", "Do not disturb"), "", &[]).click { sv::toggle_quiet(cx); }
        self.rule(ui, r);
        for (i, s) in cx.settings.scenes.clone().iter().enumerate() {
            if self.entry(ui, r, id(("scene", i)), scenes::glyph(s.kind), cx.scenes.on[i], scenes::name(s.kind), &scenes::when(cx, i), &[]).click { scenes::toggle(cx, s.kind); }
        }
        self.rule(ui, r);
        let l = r.cut_top(38.0).inset_xy(6.0, 2.0);
        let t = row(ui, id("change scenes"), l, false);
        let c = ui.ink();
        ui.text(tr("Modları düzenle…", "Change the scenes…"), l.inset_xy(12.0, 0.0), &TextStyle::new(13.0, 540).color(c));
        if t.click { cx.act(Action::HideAll); crate::settings_ui::open_at(cx, crate::settings_ui::Page::Scenes); }
    }

    fn timer(&mut self, ui: &mut Ui, cx: &mut Cx, r: &mut Rect) {
        self.head(ui, r, tr("Zamanlayıcı", "Timer"), None);
        if let Some(t) = cx.services.timer {
            let l = r.cut_top(76.0);
            let ink = ui.ink();
            ui.rolling(id("timer page"), &t.text(), rect(l.x + 18.0, l.y, 170.0, l.h), &TextStyle::new(42.0, 300).own().tabular().color(ink));
            if round_button(ui, id("timer pause"), vec2(l.right() - 86.0, l.cy()), 21.0, if t.paused { icon::PLAY } else { icon::PAUSE }, Face::IconFill, Some(ORANGE)).click && let Some(t) = &mut cx.services.timer { t.pause(); }
            if round_button(ui, id("timer stop"), vec2(l.right() - 36.0, l.cy()), 21.0, icon::X, Face::IconBold, None).click { cx.services.timer = None; }
            if !t.paused { cx.redraw_in(200); }
            self.rule(ui, r);
        }
        let l = r.cut_top(U * 2.0 + G * 2.0 + 8.0);
        for (i, m) in [1u64, 3, 5, 10, 15, 25, 45, 60].into_iter().enumerate() {
            let c = Rect::centered(vec2(l.x + l.w * (0.14 + 0.24 * (i % 4) as f32), l.y + 38.0 + (i / 4) as f32 * 76.0), 62.0, 62.0);
            let key = id(("minutes", m));
            let t = ui.touch(key, c);
            let hot = ui.glow_of(key, t.hot);
            let back = ui.fill_soft();
            ui.circle(c.center(), 31.0, back.fade(1.0 + hot));
            let (ink, soft) = (ui.ink(), ui.soft());
            ui.text(&m.to_string(), rect(c.x, c.y + 12.0, c.w, 24.0), &TextStyle::new(21.0, 700).own().color(ink).center());
            ui.text(tr("dk", "min"), rect(c.x, c.y + 35.0, c.w, 14.0), &TextStyle::new(10.5, 520).color(soft).center());
            if t.click { sv::start_timer(cx, m * 60); }
        }
        if self.entry(ui, r, id("stopwatch"), icon::TIMER, false, tr("Kronometre", "Stopwatch"), "", &[]).click { sv::start_timer(cx, 0); }
    }
}

/// A point of the view being drawn as a place on the desktop, when only the drawing is at hand.
fn room_at(ui: &Ui, cx: &Cx, p: Vec2) -> At {
    let px = ui.to_px(rect(p.x, p.y, 0.0, 0.0));
    At { screen: cx.drawing.0, x: cx.drawing.1.x + px.x, y: cx.drawing.1.y + px.y }
}

impl View for Control {
    fn area(&mut self, cx: &mut Cx, screen: &Screen, at: At) -> Rect {
        let k = screen.scale;
        let (w, h) = ((WIDE + SIDE * 2.0) * k, (720.0f32.min(screen.area.h / k - 60.0) + SIDE * 2.0) * k);
        let x = within(at.x - w + (SIDE + 6.0) * k, screen.area.x, screen.area.right() - w + (SIDE - 10.0) * k);
        let y = screen.area.y + (if cx.has_bar() { bar::HEIGHT } else { 0.0 } + 10.0 - SIDE) * k;
        rect(x.round(), y.round(), w.round(), h.round())
    }

    fn opened(&mut self, cx: &mut Cx) {
        let page = std::mem::take(&mut cx.control_page);
        (self.page, self.last) = (page, page);
        self.from = rect(SIDE, SIDE, WIDE, U);
        cx.services.read_brightness();
        // A password typed last time is not kept.
        (self.field, self.joined, cx.services.password) = (Field::default(), String::new(), None);
    }

    fn typed(&mut self, c: char, _: &mut Cx) { self.field.typed(c); }
    fn key(&mut self, k: KeyPress, cx: &mut Cx) -> bool {
        if k.code == 0x1B && self.page != Page::None { self.page = Page::None; return true; }
        if k.code == 0x0D && cx.services.password.is_some() { self.join(cx); return true; }
        self.field.key(k)
    }

    fn draw(&mut self, ui: &mut Ui, cx: &mut Cx, room: Room) -> Option<Rect> {
        let o = vec2(SIDE, SIDE);
        ui.zoom(vec2(room.w - SIDE, SIDE), 0.9 + 0.1 * room.open);
        let grow = ui.spring(id("grow"), (self.page != Page::None) as u8 as f32, Feel::new(0.34, 0.86));
        let mut h = span(3);
        if grow < 0.98 {
            ui.save();
            ui.fade(1.0 - grow.clamp(0.0, 1.0) * 1.6);
            ui.zoom(vec2(SIDE + WIDE / 2.0, SIDE + 200.0), 1.0 - 0.05 * grow);
            h = self.main(ui, cx, o, room);
            ui.restore();
        }
        if grow > 0.01 {
            let most = room.h - SIDE * 2.0;
            let tall = ui.spring(id(("page", self.last)), within(self.content, 120.0, most), Feel::new(0.3, 0.95));
            let to = rect(o.x, o.y, WIDE, tall);
            let k = grow.clamp(0.0, 1.06);
            let f = self.from;
            let r = rect(lerp(f.x, to.x, k), lerp(f.y, to.y, k), lerp(f.w, to.w, k), lerp(f.h, to.h, k));
            let radius = lerp(f.h.min(f.w).min(U) / 2.0, U / 2.0, k.min(1.0));
            let g = Glass { shapes: vec![Shape::new(r, radius)], ..panel_glass(ui, cx, r, radius) };
            ui.glass(&g);
            ui.save();
            ui.fade((grow - 0.35) / 0.65);
            // What lies under the page must not answer the pointer.
            ui.back(id("page back"), r);
            let y = scroll_begin(ui, id(("page scroll", self.last)), r, self.content);
            let mut inner = rect(to.x, r.y - y + 8.0, WIDE, 4000.0);
            let top = inner.y;
            match self.last {
                Page::Network => self.network(ui, cx, &mut inner), Page::Bluetooth => self.bluetooth(ui, cx, &mut inner), Page::Sound => self.sound(ui, cx, &mut inner),
                Page::Display => self.display(ui, cx, &mut inner), Page::Power => self.power(ui, cx, &mut inner), Page::Timer => self.timer(ui, cx, &mut inner), Page::Scenes => self.scenes(ui, cx, &mut inner), Page::Limits => self.limits(ui, cx, &mut inner), Page::None => {}
            }
            let content = inner.y - top + 16.0;
            if (content - self.content).abs() > 0.5 { self.content = content; ui.moving = true; }
            scroll_end(ui);
            ui.restore();
            h = h.max(r.h) * (1.0 - k.min(1.0)) + r.h * k.min(1.0);
        }
        Some(rect(0.0, 0.0, room.w, h + SIDE * 1.8))
    }
}
