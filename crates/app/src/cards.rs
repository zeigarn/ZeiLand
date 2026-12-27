// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Cards on the desktop: the time, the weather, the day, what is to be done, how the PC does, a note, a picture.
//! They lie under every window and are taken along by the pointer; whoever wants none has none.
use std::time::Instant;

use zei_audio::PlayerCommand;
use zei_brain::{tasks::Order, weather, when};
use zei_core::{motion::Feel, settings::{Card, CardKind, CardSize, Settings}, *};
use zei_gfx::{Face, TextStyle, icon};

use crate::{agenda, cx::{Action, At, Cx, Panel, Room, View}, host::KeyPress, menu::Menu, services as sv, time, tr, ui::{Ui, id}, widgets::*};

/// Room for the shadow around a card.
pub const SIDE: f32 = 24.0;
/// The side of a small card, and the space between two.
pub const U: f32 = 164.0;
pub const GAP: f32 = 16.0;

pub fn size(s: CardSize) -> Vec2 { match s { CardSize::Small => vec2(U, U), CardSize::Wide => vec2(U * 2.0 + GAP, U), CardSize::Large => vec2(U * 2.0 + GAP, U * 2.0 + GAP) } }

pub const KINDS: [(CardKind, char, u32, &str, &str); 13] = [
    (CardKind::Clock, icon::CLOCK, 0x3A3A3C, "Saat", "Clock"), (CardKind::Weather, icon::CLOUD_SUN, 0x32ADE6, "Hava durumu", "Weather"), (CardKind::Month, icon::CALENDAR_DOTS, 0xFF453A, "Takvim", "Calendar"),
    (CardKind::Tasks, icon::LIST_CHECKS, 0xFF9F0A, "Görevler", "Tasks"), (CardKind::System, icon::GAUGE, 0x30D158, "Bilgisayarın durumu", "How the PC does"), (CardKind::Batteries, icon::BATTERY_CHARGING, 0x34C759, "Piller", "Batteries"),
    (CardKind::Player, icon::MUSIC_NOTES, 0xFF375F, "Çalan", "Now playing"), (CardKind::Note, icon::NOTE, 0xFFCC00, "Not", "Note"), (CardKind::Photo, icon::IMAGE, 0x5E5CE6, "Fotoğraf", "Photo"), (CardKind::Search, icon::MAGNIFYING_GLASS, 0x0A84FF, "Arama", "Search"),
    (CardKind::ScreenTime, icon::HOURGLASS, 0x5E5CE6, "Ekran süresi", "Screen time"), (CardKind::Limits, icon::ROBOT, 0xD97757, "Yapay zekâ kullanımı", "AI usage"), (CardKind::GitHub, icon::GITHUB_LOGO, 0x24292F, "GitHub çalışması", "GitHub activity"),
];
pub fn name(k: CardKind) -> &'static str { KINDS.iter().find(|x| x.0 == k).map_or("", |x| tr(x.3, x.4)) }
fn sizes(k: CardKind) -> &'static [CardSize] {
    use CardSize::*;
    match k { CardKind::System | CardKind::Batteries | CardKind::Player | CardKind::Limits | CardKind::ScreenTime | CardKind::GitHub => &[Small, Wide], CardKind::Tasks => &[Wide, Large], CardKind::Search => &[Wide], _ => &[Small, Wide, Large] }
}

/// What may stand beside the notifications as well: neither what that sheet shows already nor what is written on.
pub const BESIDE: [CardKind; 7] = [CardKind::Limits, CardKind::GitHub, CardKind::ScreenTime, CardKind::System, CardKind::Batteries, CardKind::Player, CardKind::Clock];
pub fn is_beside(s: &Settings, k: CardKind) -> bool { s.centre_cards.iter().any(|c| c.kind == k) }
pub fn put_beside(s: &mut Settings, k: CardKind, on: bool) {
    if on == is_beside(s, k) { return; }
    if !on { return s.centre_cards.retain(|c| c.kind != k); }
    let id = s.centre_cards.iter().map(|c| c.id).max().unwrap_or(0) + 1;
    s.centre_cards.push(Card { id, kind: k, size: CardSize::Wide, ..Card::default() });
    if k == CardKind::ScreenTime { s.screen_time = true; }
}
/// The same out of a menu: the sheet makes room for it at once.
fn beside(cx: &mut Cx, change: impl FnOnce(&mut Settings)) {
    let before = cx.settings.clone();
    change(&mut cx.settings);
    cx.changed(&before);
    if cx.open.contains(&Panel::Centre) { cx.act(Action::Show(Panel::Centre, cx.corner_of(cx.drawing.0))); }
}
pub fn choose_beside(cx: &mut Cx, at: At) {
    let mut m = Menu::new(false).head(tr("Widget'lar", "Widgets"));
    for k in BESIDE { let on = is_beside(&cx.settings, k); m = m.check(on, name(k), move |cx| beside(cx, |s| put_beside(s, k, !on))); }
    m.rule().item(icon::SQUARES_FOUR, tr("Masaüstüne kart ekle…", "Add a card to the desktop…"), |cx| crate::settings_ui::open_at(cx, crate::settings_ui::Page::Cards)).open(cx, at);
}
pub fn menu_beside(cx: &mut Cx, c: &Card, at: At) {
    let (kind, mut m) = (c.kind, Menu::new(false).head(name(c.kind)));
    for s in sizes(kind).iter().copied() {
        m = m.check(c.size == s, if s == CardSize::Small { tr("Küçük", "Small") } else if s == CardSize::Wide { tr("Geniş", "Wide") } else { tr("Büyük", "Large") }, move |cx| beside(cx, |all| if let Some(c) = all.centre_cards.iter_mut().find(|c| c.kind == kind) { c.size = s; }));
    }
    m.rule().item(icon::PLUS, tr("Widget ekle…", "Add a widget…"), move |cx| choose_beside(cx, at)).danger(icon::TRASH, tr("Kaldır", "Remove"), move |cx| beside(cx, |s| put_beside(s, kind, false))).open(cx, at);
}

/// The first place free of other cards: from the upper right corner downwards, then further left.
pub fn free_place(cards: &[Card], screen: u32, all: Vec2, top: f32, want: Vec2) -> Vec2 {
    let taken: Vec<Rect> = cards.iter().filter(|c| c.screen == screen).map(|c| { let s = size(c.size); rect(c.x as f32, c.y as f32, s.x, s.y) }).collect();
    let step = U + GAP;
    let mut x = all.x - GAP - want.x;
    while x >= GAP {
        let mut y = top + GAP;
        while y + want.y <= all.y - 90.0 {
            let r = rect(x, y, want.x, want.y).inset(-GAP / 2.0 + 0.5);
            if !taken.iter().any(|t| t.inset(-GAP / 2.0 + 0.5).intersects(&r)) { return vec2(x, y); }
            y += step;
        }
        x -= step;
    }
    vec2(all.x - GAP - want.x, top + GAP)
}

/// Falls into line with the edges of the screen and the other cards when it comes near them.
fn snapped(me: &Card, at: Vec2, cards: &[Card], all: Vec2, top: f32) -> Vec2 {
    const NEAR: f32 = 11.0;
    let s = size(me.size);
    let (mut xs, mut ys) = (vec![GAP, all.x - GAP - s.x], vec![top + GAP, all.y - GAP - s.y]);
    for o in cards.iter().filter(|c| c.id != me.id && c.screen == me.screen) {
        let (o, z) = (vec2(o.x as f32, o.y as f32), size(o.size));
        xs.extend([o.x, o.x + z.x - s.x, o.x + z.x + GAP, o.x - GAP - s.x]);
        ys.extend([o.y, o.y + z.y - s.y, o.y + z.y + GAP, o.y - GAP - s.y]);
    }
    let near = |v: f32, all: &[f32]| all.iter().copied().filter(|x| (x - v).abs() <= NEAR).min_by(|a, b| (a - v).abs().total_cmp(&(b - v).abs())).unwrap_or(v);
    vec2(near(at.x, &xs).clamp(0.0, (all.x - s.x).max(0.0)), near(at.y, &ys).clamp(0.0, (all.y - s.y).max(0.0)))
}

/// Where a card's window stands, in pixels of the desktop.
pub fn area(c: &Card, screen: Rect, scale: f32) -> Rect {
    let s = size(c.size);
    // A smaller screen than it was put on: it stays in sight.
    let (x, y) = ((c.x as f32).min(screen.w / scale - s.x).max(0.0), (c.y as f32).min(screen.h / scale - s.y).max(0.0));
    rect((screen.x + (x - SIDE) * scale).round(), (screen.y + (y - SIDE) * scale).round(), ((s.x + SIDE * 2.0) * scale).round(), ((s.y + SIDE * 2.0) * scale).round())
}

fn top(cx: &Cx) -> f32 { if cx.settings.bar { crate::bar::HEIGHT } else { 0.0 } }

pub fn add(cx: &mut Cx, kind: CardKind) {
    let screen = cx.screen_in_use();
    let Some(all) = cx.screens.get(screen).map(|s| vec2(s.info.area.w / s.info.scale, s.info.area.h / s.info.scale)) else { return };
    let size_of = match kind { CardKind::Clock | CardKind::System | CardKind::Batteries | CardKind::Photo | CardKind::Note => CardSize::Small, _ => CardSize::Wide };
    let at = free_place(&cx.settings.cards, screen as u32, all, top(cx), size(size_of));
    let number = cx.settings.cards.iter().map(|c| c.id).max().unwrap_or(0) + 1;
    cx.settings.cards.push(Card { id: number, kind, size: size_of, screen: screen as u32, x: at.x as i32, y: at.y as i32, text: String::new() });
    cx.settings.show_cards = true;
    cx.save();
    cx.act(Action::Cards);
    if kind == CardKind::Photo { choose_photo(cx, number); }
    // Whoever puts the card there wants it counted.
    if kind == CardKind::ScreenTime { cx.settings.screen_time = true; cx.save(); }
}
/// Another size where it stands; if it would lie over a neighbour or over the edge it moves to a free place.
pub fn resize(cx: &mut Cx, number: u32, s: CardSize) {
    let Some(c) = cx.settings.cards.iter().find(|c| c.id == number).cloned() else { return };
    let Some(all) = cx.screens.get(c.screen as usize).map(|s| vec2(s.info.area.w / s.info.scale, s.info.area.h / s.info.scale)) else { return };
    let want = size(s);
    let (x, y) = ((c.x as f32).min(all.x - GAP - want.x), (c.y as f32).min(all.y - GAP - want.y));
    let others: Vec<Card> = cx.settings.cards.iter().filter(|o| o.id != number).cloned().collect();
    let fits = !others.iter().filter(|o| o.screen == c.screen).any(|o| { let z = size(o.size); rect(o.x as f32, o.y as f32, z.x, z.y).intersects(&rect(x, y, want.x, want.y)) });
    let at = if fits { vec2(x, y) } else { free_place(&others, c.screen, all, top(cx), want) };
    if let Some(c) = cx.settings.cards.iter_mut().find(|c| c.id == number) { (c.size, c.x, c.y) = (s, at.x as i32, at.y as i32); }
    cx.save();
    cx.act(Action::Cards);
}
pub fn remove(cx: &mut Cx, number: u32) { cx.settings.cards.retain(|c| c.id != number); cx.save(); cx.act(Action::Cards); }
fn choose_photo(cx: &mut Cx, number: u32) {
    if crate::host::on_stage() { return; }
    let post = cx.poster();
    crate::pick::open_picture(tr("Fotoğraf seç", "Choose a photo"), move |p| if let Some(p) = p { post(crate::cx::Event::CardPhoto(number, p.to_string_lossy().into_owned())) });
}

pub struct CardView { id: u32, from: Option<(Vec2, Rect)>, moved: bool, text: Field, read: bool, changed: Option<Instant> }
impl CardView { pub fn new(id: u32) -> CardView { CardView { id, from: None, moved: false, text: Field::many(), read: false, changed: None } } }

impl CardView {
    fn keep(&mut self, cx: &mut Cx) {
        self.changed = None;
        let text = self.text.text();
        if let Some(c) = cx.settings.cards.iter_mut().find(|c| c.id == self.id) && c.text != text { c.text = text; cx.save(); }
    }
    fn menu(&self, cx: &mut Cx, c: &Card, at: At) {
        let number = c.id;
        let mut m = Menu::new(false).head(name(c.kind));
        if sizes(c.kind).len() > 1 {
            for s in sizes(c.kind).iter().copied() {
                let word = match s { CardSize::Small => tr("Küçük", "Small"), CardSize::Wide => tr("Geniş", "Wide"), CardSize::Large => tr("Büyük", "Large") };
                m = m.check(c.size == s, word, move |cx| resize(cx, number, s));
            }
            m = m.rule();
        }
        if c.kind == CardKind::Photo { m = m.item(icon::IMAGE, tr("Fotoğraf seç…", "Choose a photo…"), move |cx| choose_photo(cx, number)); }
        m.item(icon::PLUS, tr("Kart ekle…", "Add a card…"), |cx| crate::settings_ui::open_at(cx, crate::settings_ui::Page::Cards))
            .danger(icon::TRASH, tr("Kaldır", "Remove"), move |cx| remove(cx, number)).open(cx, at);
    }
}

impl View for CardView {
    fn live(&self, _: &Cx) -> bool { false }

    fn key(&mut self, k: KeyPress, cx: &mut Cx) -> bool {
        if !cx.settings.cards.iter().any(|c| c.id == self.id && c.kind == CardKind::Note) { return false; }
        if self.text.key(k) { self.changed = Some(Instant::now()); }
        true
    }
    fn typed(&mut self, c: char, cx: &mut Cx) { if cx.settings.cards.iter().any(|x| x.id == self.id && x.kind == CardKind::Note) && self.text.typed(c) { self.changed = Some(Instant::now()); } }

    fn draw(&mut self, ui: &mut Ui, cx: &mut Cx, room: Room) -> Option<Rect> {
        let c = cx.settings.cards.iter().find(|c| c.id == self.id).cloned()?;
        let r = room.all().inset(SIDE);
        let held = self.from.is_some() && self.moved;
        let lift = ui.spring(id("lift"), held as u8 as f32, Feel::new(0.22, 0.8));
        ui.zoom(r.center(), 1.0 + 0.025 * lift);
        let mut g = panel_glass(ui, cx, r, 26.0);
        // As wide as the room around the card, or it would end in a straight edge.
        (g.shadow_soft, g.shadow_down) = (SIDE - 6.0, 4.0);
        g.shadow *= 0.75 + 0.5 * lift.clamp(0.0, 1.0);
        if c.kind == CardKind::Note { g.tint = if ui.dark { rgb(0x50300F).alpha(0.94) } else { rgb(0xFFF0A8).alpha(0.78) }; }
        ui.glass(&g);

        // ---- Taken along ----
        let whole = ui.touch(id("card"), r);
        if whole.held && whole.drag.is_some() {
            let p = crate::host::pointer();
            let (from, area) = *self.from.get_or_insert((p, room.area));
            self.moved = true;
            let Some(s) = cx.screens.get(room.screen).map(|s| s.info.area) else { return Some(room.all()) };
            let k = room.scale;
            let want = vec2((area.x + p.x - from.x - s.x) / k + SIDE, (area.y + p.y - from.y - s.y) / k + SIDE);
            let to = snapped(&c, want, &cx.settings.cards, vec2(s.w / k, s.h / k), top(cx));
            if let Some(c) = cx.settings.cards.iter_mut().find(|c| c.id == self.id) && (c.x, c.y) != (to.x.round() as i32, to.y.round() as i32) { (c.x, c.y) = (to.x.round() as i32, to.y.round() as i32); cx.act(Action::Cards); }
            ui.moving = true;
        } else if self.from.take().is_some() && std::mem::take(&mut self.moved) { cx.save(); ui.moving = true; }
        if whole.right { self.menu(cx, &c, at_pointer(ui, &room)); }

        match c.kind {
            CardKind::Note => {
                let inner = r.inset(15.0);
                if !self.read { self.read = true; self.text.set(&c.text); }
                let on = crate::host::has_keys(room.hwnd);
                let style = TextStyle::new(if c.size == CardSize::Small { 14.0 } else { 15.0 }, 520).color(ui.ink()).lines(40);
                // Its upper edge is to take it by; the rest is to write on.
                let near = ui.glow_of(id("note grip"), ui.inside() && r.contains(ui.mouse()));
                if near > 0.01 { let c = ui.faint(); ui.round(Rect::centered(vec2(r.cx(), r.y + 10.0), 34.0, 4.0), 2.0, c.fade(near)); }
                let inner = rect(inner.x, inner.y + 5.0, inner.w, inner.h - 5.0);
                let on_text = self.text.draw_many(ui, cx, id("note"), inner, &style, tr("Bir not yaz…", "Write a note…"), on);
                if on_text.right { self.menu(cx, &c, at_pointer(ui, &room)); }
                if self.changed.is_some_and(|t| t.elapsed().as_millis() > 900) || !on && self.changed.is_some() { self.keep(cx); } else if self.changed.is_some() { cx.redraw_in(950); }
            }
            _ => face(ui, cx, &c, r, whole.click, room.screen),
        }
        Some(r.inset(-SIDE))
    }
}

/// What a card shows, on the desktop as well as beside the notifications.
pub fn face(ui: &mut Ui, cx: &mut Cx, c: &Card, r: Rect, click: bool, screen: usize) {
    let inner = r.inset(15.0);
    match c.kind {
        CardKind::Clock => clock(ui, cx, inner, c.size),
        CardKind::Weather => sky(ui, cx, inner, c.size, click),
        CardKind::Month => month(ui, cx, inner, c.size, click, screen),
        CardKind::Tasks => tasks(ui, cx, inner, c.size),
        CardKind::System => system(ui, cx, inner, c.size, click),
        CardKind::Batteries => batteries(ui, cx, inner, c.size),
        CardKind::Player => player(ui, cx, r, c.size),
        CardKind::Photo => photo(ui, cx, r, c, click),
        CardKind::Search => search(ui, cx, r, click),
        CardKind::Limits => limits(ui, cx, inner, c.size, click),
        CardKind::ScreenTime => screen_time(ui, cx, inner, c.size, click),
        CardKind::GitHub => github(ui, cx, inner, c.size, click),
        CardKind::Note => {}
    }
}

fn at_pointer(ui: &Ui, room: &Room) -> At { room.desktop(ui.mouse()) }

fn clock(ui: &mut Ui, cx: &mut Cx, r: Rect, size: CardSize) {
    let now = time::now();
    let (ink, soft) = (ui.ink(), ui.soft());
    if size == CardSize::Wide {
        cx.redraw_in(now.ms_to_next(false));
        ui.rolling(id("card clock"), &now.clock(false), rect(r.x, r.y + 6.0, r.w, 80.0), &TextStyle::new(82.0, 300).own().tabular().center().color(ink));
        ui.text(&now.date_long(), rect(r.x, r.y + 96.0, r.w, 22.0), &TextStyle::new(15.0, 560).center().color(soft));
        return;
    }
    cx.redraw_in(now.ms_to_next(true));
    let (at, big) = (r.center(), r.w / 2.0);
    let k = big / 67.0;
    for i in 0..60 {
        let (s, c) = (i as f32 / 60.0 * std::f32::consts::TAU).sin_cos();
        let five = i % 5 == 0;
        let (a, z) = (big - 1.0, big - if five { 9.0 * k } else { 4.5 * k });
        ui.line(vec2(at.x + s * a, at.y - c * a), vec2(at.x + s * z, at.y - c * z), if five { 2.2 * k } else { 1.0 * k }, if five { ink.alpha(0.9) } else { soft.fade(0.7) });
    }
    for (n, s) in [(12, "12"), (3, "3"), (6, "6"), (9, "9")] {
        let (x, y) = (n as f32 / 12.0 * std::f32::consts::TAU).sin_cos();
        ui.text(s, Rect::centered(vec2(at.x + x * (big - 20.0 * k), at.y - y * (big - 20.0 * k)), 30.0 * k, 20.0 * k), &TextStyle::new(14.0 * k, 640).center().color(ink));
    }
    let hand = |ui: &mut Ui, turn: f32, back: f32, long: f32, wide: f32, c: Color| { let (s, z) = (turn * std::f32::consts::TAU).sin_cos(); ui.line(vec2(at.x - s * back, at.y + z * back), vec2(at.x + s * long, at.y - z * long), wide, c); };
    let (h, m, s) = (now.hour as f32, now.minute as f32, now.second as f32);
    hand(ui, (h % 12.0 + m / 60.0) / 12.0, 0.0, big * 0.48, 4.6 * k, ink);
    hand(ui, (m + s / 60.0) / 60.0, 0.0, big * 0.74, 3.4 * k, ink);
    hand(ui, s / 60.0, 11.0 * k, big * 0.80, 1.4 * k, ORANGE);
    ui.circle(at, 3.6 * k, ORANGE);
    if size == CardSize::Large { ui.text(&now.date_short(), Rect::centered(vec2(at.x, at.y + big * 0.36), 160.0, 22.0), &TextStyle::new(15.0, 600).center().color(soft)); }
}

fn sky(ui: &mut Ui, cx: &mut Cx, r: Rect, size: CardSize, click: bool) {
    let (dark, ink, soft) = (ui.dark, ui.ink(), ui.soft());
    let empty = |ui: &mut Ui, text: &str| { ui.icon(icon::CLOUD_SUN, vec2(r.x + 18.0, r.y + 18.0), 32.0, rgb(0xFFD84D), Face::IconFill); ui.text(text, rect(r.x, r.y + 46.0, r.w, 54.0), &TextStyle::new(13.0, 560).lines(3).color(soft)); };
    let Some(place) = cx.settings.weather_place.clone() else {
        empty(ui, tr("Şehrini seçmek için tıkla", "Click to choose your city"));
        if click { crate::settings_ui::open_at(cx, crate::settings_ui::Page::Day); }
        return;
    };
    let Some(f) = cx.agenda.forecast.clone() else { return empty(ui, tr("Hava durumu alınıyor", "Getting the weather")) };
    let turkish = !crate::english();
    let w = if size == CardSize::Small { r.w } else { 134.0 };
    ui.text(&place.name, rect(r.x, r.y, w, 18.0), &TextStyle::new(14.0, 660).color(ink));
    ui.text(&format!("{:.0}°", f.now.temperature), rect(r.x, r.y + 17.0, w, 48.0), &TextStyle::new(46.0, 300).own().color(ink));
    ui.icon(agenda::sky(f.now.code, f.now.day), vec2(r.x + 11.0, r.y + 81.0), 22.0, agenda::sky_colour(f.now.code, f.now.day, dark), Face::IconFill);
    ui.text(weather::words(f.now.code, turkish), rect(r.x, r.y + 97.0, w, 17.0), &TextStyle::new(12.5, 580).color(ink));
    if let Some(d) = f.days.first() { ui.text(&format!("↑ {:.0}°  ↓ {:.0}°", d.max, d.min), rect(r.x, r.y + 115.0, w, 17.0), &TextStyle::new(12.0, 560).tabular().color(soft)); }
    if size == CardSize::Small { return; }
    // The next hours beside it.
    let line = rect(r.x + 128.0, r.y + 14.0, r.w - 128.0, 106.0);
    let cell = line.w / 5.0;
    for (i, h) in f.hours.iter().step_by(2).skip(1).take(5).enumerate() {
        let x = line.x + (i as f32 + 0.5) * cell;
        ui.text(&format!("{:02}", h.time.hour()), Rect::centered(vec2(x, line.y + 14.0), cell, 16.0), &TextStyle::new(12.0, 580).center().color(soft));
        ui.icon(agenda::sky(h.code, h.day), vec2(x, line.y + 48.0), 23.0, agenda::sky_colour(h.code, h.day, dark), Face::IconFill);
        if h.rain >= 30.0 { ui.text(&percent(h.rain), Rect::centered(vec2(x, line.y + 67.0), cell, 13.0), &TextStyle::new(10.0, 680).center().color(agenda::sky_colour(63, true, dark))); }
        ui.text(&format!("{:.0}°", h.temperature), Rect::centered(vec2(x, line.y + 87.0), cell, 17.0), &TextStyle::new(14.0, 640).center().tabular().color(ink));
    }
    if size != CardSize::Large { return; }
    let list = rect(r.x, r.y + 148.0, r.w, r.h - 148.0);
    let c = ui.line_soft();
    ui.fill(rect(list.x, list.y - 7.0, list.w, 1.0), c);
    let (low, high) = f.days.iter().fold((f32::MAX, f32::MIN), |a, d| (a.0.min(d.min as f32), a.1.max(d.max as f32)));
    let h = list.h / 6.0;
    for (i, d) in f.days.iter().take(6).enumerate() {
        let y = list.y + i as f32 * h;
        let day = if i == 0 { tr("Bugün", "Today") } else { when::day_short(d.date.weekday(), turkish) };
        ui.text(day, rect(list.x, y, 60.0, h), &TextStyle::new(13.5, 620).color(ink));
        ui.icon(agenda::sky(d.code, true), vec2(list.x + 84.0, y + h / 2.0), 19.0, agenda::sky_colour(d.code, true, dark), Face::IconFill);
        let st = TextStyle::new(13.0, 600).tabular();
        ui.text(&format!("{:.0}°", d.min), rect(list.x + 104.0, y, 34.0, h), &st.color(soft).right());
        ui.text(&format!("{:.0}°", d.max), rect(list.right() - 34.0, y, 34.0, h), &st.color(ink).right());
        let bar = rect(list.x + 148.0, y + h / 2.0 - 2.5, list.w - 190.0, 5.0);
        let at = |v: f64| bar.x + bar.w * ((v as f32 - low) / (high - low).max(1.0));
        let c = ui.fill_soft();
        ui.round(bar, 2.5, c);
        ui.round(rect(at(d.min.into()), bar.y, (at(d.max.into()) - at(d.min.into())).max(5.0), bar.h), 2.5, rgb(0xFFB340));
    }
}

/// What comes next in the calendar, today or in the coming days.
fn coming(cx: &mut Cx, most: usize) -> Vec<agenda::Entry> {
    let now = agenda::now();
    let mut all: Vec<agenda::Entry> = cx.agenda.between(now.date, now.date.plus(14)).iter().filter(|e| e.end > now || e.all_day && e.start.date >= now.date).cloned().collect();
    all.sort_by_key(|e| (e.start.date, !e.all_day, e.start.seconds()));
    all.truncate(most);
    all
}
fn events(ui: &mut Ui, r: Rect, list: &[agenda::Entry]) {
    let (ink, soft, now) = (ui.ink(), ui.soft(), agenda::now());
    let turkish = !crate::english();
    if list.is_empty() { return ui.text(tr("Yakında etkinlik yok", "Nothing planned"), rect(r.x, r.y, r.w, 18.0), &TextStyle::new(12.5, 520).color(soft)); }
    for (i, e) in list.iter().enumerate() {
        let l = rect(r.x, r.y + i as f32 * 34.0, r.w, 30.0);
        ui.round(rect(l.x, l.y + 1.0, 3.5, l.h - 2.0), 1.75, agenda::colour(e.from));
        ui.text(&e.title, rect(l.x + 11.0, l.y - 1.0, l.w - 11.0, 16.0), &TextStyle::new(12.5, 600).color(ink));
        let day = if e.start.date <= now.date { String::new() } else { format!("{} ", e.start.date.near(now.date, turkish)) };
        let when = if e.all_day { if day.is_empty() { tr("gün boyu", "all day").into() } else { day } } else { if e.end <= e.start { format!("{day}{}", e.start.clock(true)) } else { format!("{day}{} – {}", e.start.clock(true), e.end.clock(true)) } };
        ui.text(&when, rect(l.x + 11.0, l.y + 15.0, l.w - 11.0, 15.0), &TextStyle::new(11.0, 520).tabular().color(soft));
    }
}

fn month(ui: &mut Ui, cx: &mut Cx, r: Rect, size: CardSize, click: bool, screen: usize) {
    let (ink, soft, faint) = (ui.ink(), ui.soft(), ui.faint());
    let (today, wall, turkish) = (agenda::now().date, time::now(), !crate::english());
    cx.redraw_in(60_000);
    if click { cx.act(Action::Toggle(Panel::Centre, cx.corner_of(screen))); }
    if size != CardSize::Large {
        ui.text(time::day(wall.weekday), rect(r.x, r.y - 1.0, 134.0, 18.0), &TextStyle::new(13.0, 700).color(ui.mark()));
        ui.text(&wall.day.to_string(), rect(r.x - 1.0, r.y + 14.0, 134.0, 54.0), &TextStyle::new(56.0, 300).own().color(ink));
        if size == CardSize::Small { let next = coming(cx, 2); return events(ui, rect(r.x, r.y + 74.0, r.w, 64.0), &next); }
        ui.text(&format!("{} {}", time::month(wall.month), wall.year), rect(r.x, r.y + 72.0, 130.0, 18.0), &TextStyle::new(13.0, 560).color(soft));
        let next = coming(cx, 4);
        return events(ui, rect(r.x + 144.0, r.y, r.w - 144.0, r.h), &next);
    }
    let first = crate::centre::first_day();
    let month = today.first_of_month();
    let start = month.plus(-(((month.weekday() + 7 - first) % 7) as i64));
    let rows = ((month.days() - start.days()) as u32 + when::month_len(month.year(), month.month())).div_ceil(7);
    ui.text(&format!("{} {}", when::month_name(month.month(), turkish), month.year()), rect(r.x + 4.0, r.y - 2.0, r.w, 24.0), &TextStyle::new(18.0, 700).own().color(ink));
    let cell = vec2(r.w / 7.0, (r.h - 50.0) / rows as f32);
    for i in 0..7 { ui.text(when::day_short((first + i) % 7, turkish), rect(r.x + i as f32 * cell.x, r.y + 28.0, cell.x, 18.0), &TextStyle::new(11.0, 640).color(faint).center()); }
    let all = cx.agenda.between(start, start.plus(41));
    for i in 0..rows * 7 {
        let d = start.plus(i as i64);
        let at = vec2(r.x + ((i % 7) as f32 + 0.5) * cell.x, r.y + 50.0 + ((i / 7) as f32 + 0.5) * cell.y);
        if d == today { ui.circle(at, 15.0, accent()); }
        let c = if d == today { ink_on(accent()) } else if d.month() != month.month() { faint.fade(0.6) } else if d.weekday() > 4 { soft } else { ink };
        ui.text(&d.day().to_string(), Rect::centered(at, cell.x, 20.0), &TextStyle::new(14.0, if d == today { 720 } else { 560 }).color(c).center());
        if d.month() == month.month() && let Some(e) = agenda::on(&all, d).next() { ui.circle(vec2(at.x, at.y + 12.0), 1.9, if d == today { ink_on(accent()) } else { agenda::colour(e.from) }); }
    }
}

fn tasks(ui: &mut Ui, cx: &mut Cx, r: Rect, size: CardSize) {
    let (ink, soft, faint) = (ui.ink(), ui.soft(), ui.faint());
    let now = agenda::now();
    let list: Vec<_> = cx.agenda.book.listed(Order::Date).into_iter().filter(|t| !t.done).cloned().collect();
    ui.text(tr("Görevler", "Tasks"), rect(r.x + 2.0, r.y - 2.0, 160.0, 20.0), &TextStyle::new(14.0, 700).color(ui.mark()));
    ui.text(&list.len().to_string(), rect(r.right() - 60.0, r.y - 2.0, 58.0, 20.0), &TextStyle::new(14.0, 700).tabular().right().color(ink));
    if list.is_empty() { return ui.text(tr("Yapılacak bir şey yok", "Nothing to do"), rect(r.x + 2.0, r.y + 26.0, r.w, 20.0), &TextStyle::new(13.0, 520).color(soft)); }
    let most = if size == CardSize::Large { 9 } else { 4 };
    for (i, t) in list.iter().take(most).enumerate() {
        let l = rect(r.x, r.y + 24.0 + i as f32 * 28.0, r.w, 28.0);
        let at = vec2(l.x + 10.0, l.cy());
        let k = ui.touch(id(("card task", t.id)), rect(l.x, l.y, 28.0, l.h));
        let hot = ui.glow_of(id(("card task", t.id)), k.hot || k.held);
        ui.ring(at, 8.0, 1.6, faint.mix(ORANGE, hot));
        if hot > 0.02 { ui.circle(at, 4.6 * hot, ORANGE.alpha(hot)); }
        let mut w = l.w - 30.0;
        if let Some(d) = t.due {
            let late = if t.all_day { d.date < now.date } else { d < now };
            let text = if d.date == now.date && !t.all_day { d.clock(true) } else { d.date.near(now.date, !crate::english()) };
            let st = TextStyle::new(11.5, 580).color(if late { RED } else { soft });
            let tw = ui.measure(&text, &st).x + 4.0;
            ui.text(&text, rect(l.right() - tw, l.y, tw, l.h), &st.right());
            w -= tw + 6.0;
        }
        ui.text(&t.title, rect(l.x + 28.0, l.y, w, l.h), &TextStyle::new(13.5, 540).color(ink));
        if k.click { cx.agenda.book.toggle(t.id, now); cx.agenda.save(); }
    }
}

fn dial(ui: &mut Ui, at: Vec2, big: f32, v: f32, c: Color) {
    let back = ui.fill_soft();
    ui.arc(at, big, big * 0.2, 0.0, 1.0, back);
    if v > 0.004 { ui.arc(at, big, big * 0.2, 0.0, v.min(1.0), c); }
}
/// Four in a square, or in a row.
fn cells(r: Rect, size: CardSize) -> [Rect; 4] {
    let g = 8.0;
    if size == CardSize::Small { let (w, h) = ((r.w - g) / 2.0, (r.h - g) / 2.0); std::array::from_fn(|i| rect(r.x + (i % 2) as f32 * (w + g), r.y + (i / 2) as f32 * (h + g), w, h)) }
    else { let w = (r.w - g * 3.0) / 4.0; std::array::from_fn(|i| rect(r.x + i as f32 * (w + g), r.y, w, r.h)) }
}

fn system(ui: &mut Ui, cx: &mut Cx, r: Rect, size: CardSize, click: bool) {
    cx.services.want_stats();
    if click { cx.act(Action::Open("taskmgr.exe".into())); }
    let st = cx.services.stats;
    let (ink, soft) = (ui.ink(), ui.soft());
    let disk = st.and_then(|s| s.disk).map(|d| 1.0 - d.free as f32 / d.total.max(1) as f32);
    let degrees = |v: Option<f32>| v.map_or(String::new(), |v| format!("{v:.0}°"));
    let all = [("CPU", st.map(|s| s.cpu), degrees(st.and_then(|s| s.cpu_temperature).and_then(|r| r.value()))), ("GPU", st.and_then(|s| s.gpu), degrees(st.and_then(|s| s.gpu_temperature))),
        ("RAM", st.map(|s| s.memory.share()), st.map_or(String::new(), |s| format!("{:.0} GB", s.memory.used_gb()))), (tr("DİSK", "DISK"), disk, String::new())];
    for ((name, v, more), c) in all.into_iter().zip(cells(r, size)) {
        let small = size == CardSize::Small;
        let big = if small { c.w.min(c.h) / 2.0 - 5.0 } else { c.w / 2.0 - 5.0 };
        let at = if small { c.center() } else { vec2(c.cx(), c.y + big + 6.0) };
        let shown = ui.spring(id(("dial", name)), v.unwrap_or(0.0), Feel::new(0.6, 1.0));
        dial(ui, at, big, shown, if shown > 0.9 { RED } else if shown > 0.7 { ORANGE } else { GREEN });
        let value = v.map_or("–".to_owned(), |v| format!("{:.0}", v * 100.0));
        if small {
            ui.text(&value, Rect::centered(vec2(at.x, at.y - 4.0), 50.0, 18.0), &TextStyle::new(16.0, 700).own().tabular().center().color(ink));
            ui.text(name, Rect::centered(vec2(at.x, at.y + 9.0), 50.0, 11.0), &TextStyle::new(8.5, 700).center().color(soft));
        } else {
            ui.text(&value, Rect::centered(at, 60.0, 22.0), &TextStyle::new(19.0, 700).own().tabular().center().color(ink));
            ui.text(name, rect(c.x, at.y + big + 9.0, c.w, 16.0), &TextStyle::new(12.0, 680).center().color(ink));
            ui.text(&more, rect(c.x, at.y + big + 26.0, c.w, 15.0), &TextStyle::new(11.5, 560).tabular().center().color(soft));
        }
    }
}

fn hint(ui: &mut Ui, r: Rect, glyph: char, c: Color, text: &str) {
    let soft = ui.soft();
    ui.icon(glyph, vec2(r.x + 16.0, r.y + 16.0), 28.0, c, Face::IconFill);
    ui.text(text, rect(r.x, r.y + 42.0, r.w, r.h - 42.0), &TextStyle::new(12.5, 520).lines(4).color(soft));
}

/// The scarcest four, as far as they are still there.
fn limits(ui: &mut Ui, cx: &mut Cx, r: Rect, size: CardSize, click: bool) {
    use crate::plans;
    plans::want(cx);
    let plans_all = cx.services.plans.list.clone();
    let told = cx.services.plans.spent.filter(|_| !plans::claude_told(cx));
    if click { if plans_all.is_empty() && told.is_none() { crate::settings_ui::open_at(cx, crate::settings_ui::Page::Usage); } else { let at = cx.corner_of(cx.screen_in_use()); cx.control_page = crate::control::Page::Limits; cx.act(Action::Toggle(Panel::Control, at)); } }
    // Claude Code does not say what is left: then what was used, and beside it what others say.
    if let Some(s) = told && (plans_all.is_empty() || size != CardSize::Small) {
        let left = rect(r.x, r.y, if size == CardSize::Small { r.w } else { r.w * 0.44 }, r.h);
        spent(ui, left, &s);
        let right = rect(left.right() + 22.0, r.y, r.right() - left.right() - 22.0, r.h);
        if size == CardSize::Small { return; }
        if plans_all.is_empty() { return columns(ui, right, s.days.map(|d| d as f32), 1.0); }
        let (ink, soft, now) = (ui.ink(), ui.soft(), crate::said::unix());
        for (i, (p, l)) in plans_all.iter().flat_map(|p| p.limits.iter().map(move |l| (p, l))).take(2).enumerate() {
            let (w, left) = ((right.w - 8.0) / 2.0, l.left(now));
            let (big, x) = (w / 2.0 - 5.0, right.x + i as f32 * (w + 8.0) + w / 2.0);
            let at = vec2(x, right.y + big + 6.0);
            let shown = ui.spring(id(("limit", i)), left, Feel::new(0.6, 1.0));
            dial(ui, at, big, shown, plans::colour(left));
            ui.text(&format!("{:.0}", left * 100.0), Rect::centered(at, 60.0, 22.0), &TextStyle::new(19.0, 700).own().tabular().center().color(ink));
            ui.text(&p.name, Rect::centered(vec2(x, at.y + big + 17.0), w, 16.0), &TextStyle::new(12.0, 680).center().color(ink));
            ui.text(&plans::name(l), Rect::centered(vec2(x, at.y + big + 33.0), w, 15.0), &TextStyle::new(11.5, 560).center().color(soft));
        }
        return;
    }
    if plans_all.is_empty() && !cx.services.plans.looked && !cx.services.stage { return hint(ui, r, icon::ROBOT, rgb(0xD97757), tr("Kayıtlar okunuyor…", "Reading what is kept…")); }
    if plans_all.is_empty() { return hint(ui, r, icon::ROBOT, rgb(0xD97757), tr("Claude Code'u ya da Codex'i bağlamak için tıkla", "Click to connect Claude Code or Codex")); }
    // One plan alone has room for its words, and beside them for what was used.
    if let [p] = &plans_all[..] {
        let mut r = r;
        if size != CardSize::Small && let Some(s) = cx.services.plans.spent.filter(|_| p.name == "Claude") {
            let left = r.cut_left(r.w * 0.36);
            spent(ui, left, &s);
            r.cut_left(24.0);
        }
        return plan(ui, r, p, size != CardSize::Small);
    }
    let (ink, soft, now) = (ui.ink(), ui.soft(), crate::said::unix());
    let all: Vec<_> = plans_all.iter().flat_map(|p| p.limits.iter().map(move |l| (p, l))).collect();
    let small = size == CardSize::Small;
    for (i, c) in cells(r, size).into_iter().enumerate() {
        let big = if small { c.w.min(c.h) / 2.0 - 5.0 } else { c.w / 2.0 - 5.0 };
        let at = if small { c.center() } else { vec2(c.cx(), c.y + big + 6.0) };
        let Some((p, l)) = all.get(i) else { continue };
        let left = l.left(now);
        let shown = ui.spring(id(("limit", i)), left, Feel::new(0.6, 1.0));
        dial(ui, at, big, shown, plans::colour(left));
        let value = format!("{:.0}", left * 100.0);
        if small {
            ui.text(&value, Rect::centered(vec2(at.x, at.y - 4.0), 50.0, 18.0), &TextStyle::new(16.0, 700).own().tabular().center().color(ink));
            ui.text(&p.name, Rect::centered(vec2(at.x, at.y + 9.0), 44.0, 11.0), &TextStyle::new(8.5, 700).center().color(soft));
        } else {
            ui.text(&value, Rect::centered(at, 60.0, 22.0), &TextStyle::new(19.0, 700).own().tabular().center().color(ink));
            ui.text(&p.name, rect(c.x, at.y + big + 9.0, c.w, 16.0), &TextStyle::new(12.0, 680).center().color(ink));
            ui.text(&plans::name(l), rect(c.x, at.y + big + 26.0, c.w, 15.0), &TextStyle::new(11.5, 560).center().color(soft));
        }
    }
}

/// The first two limits of a plan, each with a bar and the time until it starts over.
fn plan(ui: &mut Ui, r: Rect, p: &zei_brain::limits::Plan, roomy: bool) {
    use crate::plans;
    let (ink, soft, back, now) = (ui.ink(), ui.soft(), ui.fill_soft(), crate::said::unix());
    let h = r.h / 2.0;
    for (i, l) in p.limits.iter().take(2).enumerate() {
        let (c, left) = (rect(r.x, r.y + i as f32 * h + if i == 0 { -2.0 } else { 6.0 }, r.w, h), l.left(now));
        let head = rect(c.x, c.y, c.w, 18.0);
        ui.text(&if roomy { format!("{} · {}", p.name, plans::name(l)) } else { plans::name(l) }, head, &TextStyle::new(12.5, 620).color(ink));
        ui.text(&format!("{} {}", percent(left * 100.0), tr("kaldı", "left")), head, &TextStyle::new(12.5, 680).tabular().color(ink).right());
        let bar = rect(c.x, c.y + 22.0, c.w, 7.0);
        ui.round(bar, 3.5, back);
        let v = ui.spring(id(("limit", i)), left, Feel::new(0.6, 1.0)).clamp(0.0, 1.0);
        if v > 0.003 { ui.round(rect(bar.x, bar.y, (bar.w * v).max(7.0), 7.0), 3.5, plans::colour(left)); }
        if let Some(t) = if roomy { plans::again(l, now) } else { plans::soon(l, now) } { ui.text(&t, rect(c.x, c.y + 32.0, c.w, 16.0), &TextStyle::new(11.5, 520).tabular().color(soft)); }
    }
}

/// Tokens of today, of the last five hours and of the week.
fn spent(ui: &mut Ui, r: Rect, s: &zei_brain::spent::Sums) {
    let (ink, soft) = (ui.ink(), ui.soft());
    ui.text(tr("Claude · bugün", "Claude · today"), rect(r.x, r.y - 2.0, r.w, 16.0), &TextStyle::new(12.0, 600).color(soft));
    ui.text(&crate::plans::amount(s.today()), rect(r.x, r.y + 13.0, r.w, 28.0), &TextStyle::new(23.0, 700).own().color(ink));
    ui.text(tr("token", "tokens"), rect(r.x, r.y + 41.0, r.w, 15.0), &TextStyle::new(11.5, 540).color(soft));
    for (i, (name, n)) in [(tr("5 saat", "5 hours"), s.five_hours), (tr("7 gün", "7 days"), s.week())].into_iter().enumerate() {
        let l = rect(r.x, r.bottom() - (2 - i) as f32 * 22.0 + 2.0, r.w, 22.0);
        ui.text(name, l, &TextStyle::new(12.0, 540).color(soft));
        ui.text(&crate::plans::amount(n), l, &TextStyle::new(12.0, 640).tabular().color(ink).right());
    }
}

/// The last seven days as columns, today at the right.
pub fn week(ui: &mut Ui, cx: &Cx, r: Rect) {
    let today = agenda::now().date;
    columns(ui, r, std::array::from_fn(|i| cx.usage.all.total(today.plus(i as i64 - 6)) as f32), 3600.0);
}
/// `least`: what a full column stands for at least.
pub fn columns(ui: &mut Ui, r: Rect, all: [f32; 7], least: f32) {
    let today = agenda::now().date;
    let most = all.iter().copied().fold(least, f32::max);
    let (soft, back, quiet) = (ui.soft(), ui.fill_soft(), ui.faint().fade(0.75));
    let w = r.w / 7.0;
    let tall = r.h - 18.0;
    for (i, s) in all.iter().enumerate() {
        let day = today.plus(i as i64 - 6);
        let h = (tall * *s / most).max(3.0);
        let bar = rect(r.x + (i as f32 + 0.5) * w - 7.0, r.y + tall - h, 14.0, h);
        ui.round(bar, 4.0f32.min(h / 2.0), if *s == 0.0 { back } else if i == 6 { accent() } else { quiet });
        let name = if crate::english() { ["M", "T", "W", "T", "F", "S", "S"] } else { ["P", "S", "Ç", "P", "C", "C", "P"] }[day.weekday() as usize];
        ui.text(name, rect(r.x + i as f32 * w, r.bottom() - 14.0, w, 14.0), &TextStyle::new(10.5, 600).center().color(soft));
    }
}

fn screen_time(ui: &mut Ui, cx: &mut Cx, r: Rect, size: CardSize, click: bool) {
    if click { crate::settings_ui::open_at(cx, crate::settings_ui::Page::Usage); }
    if !cx.settings.screen_time && !cx.services.stage { return hint(ui, r, icon::HOURGLASS, rgb(0x5E5CE6), tr("Ekran süresi kapalı; açmak için tıkla", "Screen time is off; click to turn it on")); }
    crate::usage::read(cx);
    let (ink, soft) = (ui.ink(), ui.soft());
    let today = agenda::now().date;
    let left = rect(r.x, r.y, if size == CardSize::Small { r.w } else { r.w * 0.46 }, r.h);
    ui.text(tr("Bugün", "Today"), rect(left.x, left.y - 2.0, left.w, 16.0), &TextStyle::new(12.0, 600).color(soft));
    ui.text(&crate::usage::length(cx.usage.all.total(today)), rect(left.x, left.y + 13.0, left.w, 28.0), &TextStyle::new(23.0, 700).own().color(ink));
    let (n, line) = (3, 27.0);
    for (i, (app, s)) in cx.usage.all.programs(today, today).into_iter().take(n).enumerate() {
        let l = rect(left.x, left.bottom() - (n - i) as f32 * line + 2.0, left.w, line);
        if let Some(img) = cx.icon(&app) { ui.image(&img, Rect::centered(vec2(l.x + 10.0, l.cy()), 21.0, 21.0), 1.0, 0.0); }
        let time = crate::usage::length(s);
        let st = TextStyle::new(11.5, 600).tabular().color(soft);
        let w = ui.measure(&time, &st).x + 3.0;
        ui.text(&time, l, &st.right());
        ui.text(&cx.app_name(&app), rect(l.x + 26.0, l.y, l.w - w - 30.0, l.h), &TextStyle::new(12.0, 540).color(ink));
    }
    if size != CardSize::Small { week(ui, cx, rect(left.right() + 22.0, r.y, r.right() - left.right() - 22.0, r.h)); }
}

fn github(ui: &mut Ui, cx: &mut Cx, r: Rect, size: CardSize, click: bool) {
    crate::github::want(cx);
    let days = cx.services.work.days.clone();
    let named = !cx.settings.github.is_empty();
    if click { if named { cx.act(Action::Open(format!("https://github.com/{}", cx.settings.github))); } else { crate::settings_ui::open_at(cx, crate::settings_ui::Page::Usage); } }
    let Some(last) = days.last() else { return hint(ui, r, icon::GITHUB_LOGO, ui.ink(), if !named { tr("GitHub adını yazmak için tıkla", "Click to give your GitHub name") } else if cx.services.work.failed { tr("Bu adla bir sayfa bulunamadı", "No page found for this name") } else { tr("Bakılıyor…", "Looking…") }) };
    let (ink, soft, none) = (ui.ink(), ui.soft(), ui.fill_soft());
    let run = zei_brain::github::streak(&days, agenda::now().date);
    let head = if crate::english() { format!("{} today", last.count) } else { format!("Bugün {}", last.count) };
    ui.text(&head, rect(r.x, r.y - 3.0, r.w, 18.0), &TextStyle::new(13.0, 660).tabular().color(ink));
    if run > 1 { ui.text(&if size == CardSize::Small { format!("{run} {}", tr("gün", "days")) } else { format!("{run} {}", tr("gün üst üste", "days in a row")) }, rect(r.x, r.y - 3.0, r.w, 18.0), &TextStyle::new(11.5, 560).tabular().color(soft).right()); }
    let (g, top) = (3.0, r.y + 22.0);
    let cell = (r.bottom() - top - g * 6.0) / 7.0;
    let weeks = ((r.w + g) / (cell + g)) as i64;
    let monday = last.date.monday();
    // The grid ends with this week at the right edge.
    let x0 = r.right() - weeks as f32 * (cell + g) + g;
    for d in days.iter().rev().take(weeks as usize * 7) {
        let w = (monday.days() - d.date.monday().days()) / 7;
        if w >= weeks { continue; }
        let at = rect(x0 + (weeks - 1 - w) as f32 * (cell + g), top + d.date.weekday() as f32 * (cell + g), cell, cell);
        ui.round(at, cell * 0.24, if d.level == 0 { none } else { GREEN.alpha([0.0, 0.32, 0.55, 0.78, 1.0][d.level.min(4) as usize]) });
    }
}

fn batteries(ui: &mut Ui, cx: &mut Cx, r: Rect, size: CardSize) {
    let (ink, soft) = (ui.ink(), ui.soft());
    let mut all: Vec<(char, String, u8, bool)> = vec![];
    let p = cx.services.power;
    if p.battery { all.push((icon::LAPTOP, tr("Bilgisayar", "This PC").into(), p.percent, p.mains)); }
    for d in cx.services.outputs.iter() { if let Some(b) = d.battery { all.push((icon::HEADPHONES, d.name.clone(), b, false)); } }
    for d in cx.services.blue.devices.iter().filter(|d| d.connected) { if let Some(b) = d.battery && !all.iter().any(|a| a.1 == d.name) { all.push((sv::blue_icon(d.kind), d.name.clone(), b, false)); } }
    for d in cx.services.air.iter().filter(|d| d.connected && !cx.settings.hidden_wireless_devices.contains(&d.id)) { if let Some(b) = d.battery { all.push((sv::air_icon(d.kind), if d.name.is_empty() { sv::air_name(d.kind).into() } else { d.name.clone() }, b, d.charging)); } }
    if all.is_empty() { ui.icon(icon::BATTERY_CHARGING, vec2(r.x + 16.0, r.y + 16.0), 28.0, GREEN, Face::IconFill); return ui.text(tr("Pili olan bağlı aygıt yok", "No device with a battery"), rect(r.x, r.y + 42.0, r.w, 54.0), &TextStyle::new(13.0, 560).lines(3).color(soft)); }
    let small = size == CardSize::Small;
    for (i, c) in cells(r, size).into_iter().enumerate() {
        let big = if small { c.w.min(c.h) / 2.0 - 5.0 } else { c.w / 2.0 - 5.0 };
        let at = if small { c.center() } else { vec2(c.cx(), c.y + big + 6.0) };
        let Some((glyph, name, b, charging)) = all.get(i) else { let f = ui.fill_soft(); ui.arc(at, big, big * 0.2, 0.0, 1.0, f.fade(0.6)); continue };
        dial(ui, at, big, *b as f32 / 100.0, if *charging { GREEN } else if *b <= 10 { RED } else if *b <= 20 { ORANGE } else { GREEN });
        ui.icon(*glyph, at, big * 0.86, ink, Face::IconFill);
        if small { continue; }
        ui.text(&percent(*b), rect(c.x, at.y + big + 8.0, c.w, 18.0), &TextStyle::new(16.0, 700).own().tabular().center().color(ink));
        ui.text(name, rect(c.x - 3.0, at.y + big + 26.0, c.w + 6.0, 15.0), &TextStyle::new(11.0, 540).center().color(soft));
    }
}

fn player(ui: &mut Ui, cx: &mut Cx, r: Rect, size: CardSize) {
    let (ink, soft) = (ui.ink(), ui.soft());
    let Some(p) = cx.services.player.clone() else {
        ui.icon(icon::MUSIC_NOTES, vec2(r.cx(), r.cy() - 12.0), 34.0, soft, Face::IconFill);
        return ui.text(tr("Çalan bir şey yok", "Nothing playing"), rect(r.x, r.cy() + 14.0, r.w, 18.0), &TextStyle::new(12.5, 540).center().color(soft));
    };
    let art = crate::island::cover(cx, &p);
    if size == CardSize::Small {
        // The cover is the card.
        if let Some((img, _)) = &art { ui.image_cover(img, r, 1.0, 26.0); }
        ui.gradient(r, 26.0, BLACK.alpha(0.0), BLACK.alpha(0.78));
        ui.text(&p.title, rect(r.x + 14.0, r.bottom() - 48.0, r.w - 58.0, 18.0), &TextStyle::new(13.5, 680).color(CREAM));
        ui.text(&p.artist, rect(r.x + 14.0, r.bottom() - 30.0, r.w - 58.0, 16.0), &TextStyle::new(11.5, 540).color(CREAM.alpha(0.75)));
        let dark = std::mem::replace(&mut ui.dark, true);
        if round_button(ui, id("card play"), vec2(r.right() - 27.0, r.bottom() - 27.0), 16.0, if p.playing { icon::PAUSE } else { icon::PLAY }, Face::IconFill, None).click { cx.services.play(PlayerCommand::PlayPause); }
        ui.dark = dark;
        return;
    }
    let a = rect(r.x + 14.0, r.y + 14.0, r.h - 28.0, r.h - 28.0);
    match &art { Some((img, _)) => ui.image_cover(img, a, 1.0, 15.0), None => { let c = ui.fill_soft(); ui.round(a, 15.0, c); ui.icon(icon::MUSIC_NOTE, a.center(), 40.0, soft, Face::IconFill); } }
    let t = rect(a.right() + 16.0, a.y, r.right() - a.right() - 32.0, a.h);
    ui.text(&p.title, rect(t.x, t.y + 4.0, t.w, 20.0), &TextStyle::new(15.0, 680).color(ink));
    ui.text(&p.artist, rect(t.x, t.y + 25.0, t.w, 18.0), &TextStyle::new(12.5, 520).color(soft));
    if let Some((now, all)) = p.position() && all.as_secs() > 0 {
        let line = rect(t.x, t.y + 60.0, t.w, 4.0);
        let c = ui.fill_soft();
        ui.round(line, 2.0, c);
        ui.round(rect(line.x, line.y, line.w * (now.as_secs_f32() / all.as_secs_f32()).min(1.0), line.h), 2.0, ink.alpha(0.85));
        if p.playing { cx.redraw_in(1000); }
    }
    for (i, (glyph, size, command, can)) in [(icon::SKIP_BACK, 21.0, PlayerCommand::Previous, p.can_previous), (if p.playing { icon::PAUSE } else { icon::PLAY }, 28.0, PlayerCommand::PlayPause, true), (icon::SKIP_FORWARD, 21.0, PlayerCommand::Next, p.can_next)].into_iter().enumerate() {
        ui.save();
        if !can { ui.fade(0.35); }
        if plain_button(ui, id(("card media", i)), vec2(t.cx() + (i as f32 - 1.0) * 50.0, t.bottom() - 24.0), size, glyph, Face::IconFill).click && can { cx.services.play(command); }
        ui.restore();
    }
}

fn photo(ui: &mut Ui, cx: &mut Cx, r: Rect, c: &Card, click: bool) {
    if c.text.is_empty() {
        let soft = ui.soft();
        ui.icon(icon::IMAGE, vec2(r.cx(), r.cy() - 12.0), 34.0, soft, Face::IconFill);
        ui.text(tr("Fotoğraf seçmek için tıkla", "Click to choose a photo"), rect(r.x + 12.0, r.cy() + 12.0, r.w - 24.0, 34.0), &TextStyle::new(12.5, 540).lines(2).center().color(soft));
        if click { choose_photo(cx, c.id); }
        return;
    }
    if let Some(img) = cx.picture_file(&c.text, 900) { ui.image_cover(&img, r, 1.0, 26.0); }
    ui.round_line(r.inset(0.5), 25.5, 1.0, CREAM.alpha(0.18));
}

fn search(ui: &mut Ui, cx: &mut Cx, r: Rect, click: bool) {
    let (ink, soft) = (ui.ink(), ui.soft());
    let line = rect(r.x + 14.0, r.y + 14.0, r.w - 28.0, 46.0);
    let t = ui.touch(id("card search"), line);
    let hot = ui.glow_of(id("card search"), t.hot);
    let c = ui.fill_soft();
    ui.round(line, 23.0, c.fade(1.0 + 0.4 * hot));
    ui.icon(icon::MAGNIFYING_GLASS, vec2(line.x + 24.0, line.cy()), 19.0, soft, Face::IconBold);
    ui.text(tr("Ara", "Search"), rect(line.x + 44.0, line.y, line.w - 60.0, line.h), &TextStyle::new(15.0, 540).color(soft));
    if t.click || click { cx.act(Action::Show(Panel::Launcher, cx.middle_of(cx.screen_in_use()))); }
    // What is started most often, under it.
    let mut most: Vec<(u32, String)> = cx.settings.launches.iter().map(|l| (*l.1, l.0.clone())).filter(|l| cx.apps.by_id(&l.1).is_some()).collect();
    most.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    for a in cx.settings.dock_pins.iter().flatten() { if most.len() < 5 && !most.iter().any(|m| m.1 == *a) && cx.apps.by_id(a).is_some() { most.push((0, a.clone())); } }
    let w = line.w / 5.0;
    for (i, (_, a)) in most.iter().take(5).enumerate() {
        let c = rect(line.x + i as f32 * w, line.bottom() + 12.0, w, 66.0);
        let t = ui.touch(id(("card app", a)), c);
        let k = ui.glow_of(id(("card app", a)), t.hot || t.held);
        if let Some(img) = cx.icon(a) { ui.image(&img, Rect::centered(vec2(c.cx(), c.y + 24.0), 42.0, 42.0).scaled(1.0 + 0.07 * k), 1.0, 0.0); }
        ui.text(&cx.app_name(a), rect(c.x + 2.0, c.y + 49.0, c.w - 4.0, 15.0), &TextStyle::new(11.0, 540).center().color(ink));
        if t.click { cx.launch(a); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(id: u32, x: f32, y: f32, size: CardSize) -> Card { Card { id, x: x as i32, y: y as i32, size, ..Default::default() } }

    #[test]
    fn each_new_card_finds_a_place_of_its_own() {
        let all = vec2(1920.0, 1080.0);
        let mut cards: Vec<Card> = vec![];
        for i in 0..14 {
            let s = [CardSize::Small, CardSize::Wide, CardSize::Large][i % 3];
            let p = free_place(&cards, 0, all, 32.0, size(s));
            let r = rect(p.x, p.y, size(s).x, size(s).y);
            assert!(r.x >= 0.0 && r.y >= 32.0 && r.right() <= all.x && r.bottom() <= all.y, "{r:?}");
            for c in &cards { let z = size(c.size); assert!(!rect(c.x as f32, c.y as f32, z.x, z.y).intersects(&r), "{i}: {r:?} on {c:?}"); }
            cards.push(card(i as u32, p.x, p.y, s));
        }
    }

    #[test]
    fn falls_into_line() {
        let all = vec2(1920.0, 1080.0);
        let cards = [card(1, 500.0, 300.0, CardSize::Small), card(2, 0.0, 0.0, CardSize::Small)];
        assert_eq!(snapped(&cards[1], vec2(500.0 + U + GAP + 7.0, 296.0), &cards, all, 32.0), vec2(500.0 + U + GAP, 300.0));
        assert_eq!(snapped(&cards[1], vec2(900.0, 700.0), &cards, all, 32.0), vec2(900.0, 700.0));
        assert_eq!(snapped(&cards[1], vec2(9000.0, -50.0), &cards, all, 32.0).x, 1920.0 - U);
    }
}
