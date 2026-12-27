// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Start and search in one: a drop of glass to type in, all programs under it, and what is found in their place.
use zei_core::{motion::Feel, *};
use zei_gfx::{Face, Shape, TextStyle, icon};
use zei_shell::Screen;

use crate::{bar, cx::{Action, At, Cx, Panel, Room, View}, find::{self, Hit, Mode}, host::KeyPress, tr, ui::{Ui, id}, widgets::*};

const SIDE: f32 = 60.0;
const WIDE: f32 = 700.0;
const FIELD: f32 = 58.0;
const COLUMNS: usize = 7;
const CELL: Vec2 = vec2(96.0, 98.0);
/// Emoji to a row, and how large the place of one is.
const SIGNS: usize = 13;
const SIGN: f32 = 52.0;

#[derive(Default)]
pub struct Launcher { field: Field, hits: Vec<Hit>, chosen: usize, mode: Mode, asked: String, show: bool, listed: usize, signs: Vec<&'static zei_brain::symbols::Symbol> }

impl Launcher {
    fn look(&mut self, cx: &mut Cx) {
        let q = self.field.text();
        if self.mode == Mode::Symbols {
            let all = zei_brain::symbols::all();
            self.signs = if q.trim().is_empty() {
                // Those used last come first, then all of them.
                let used = cx.settings.symbols.iter().filter_map(|u| all.iter().find(|s| s.text == u));
                used.chain(all).collect()
            } else { zei_brain::symbols::find(&q, !crate::english(), 400).into_iter().map(|f| f.1).collect() };
            if q != self.asked { self.chosen = 0; self.asked = q; }
            self.chosen = self.chosen.min(self.signs.len().saturating_sub(1));
            return;
        }
        // Files are found a moment later and come in between: the line that was chosen stays chosen.
        let kept = (q == self.asked && self.chosen > 0).then(|| self.hits.get(self.chosen).map(|h| (h.group, h.title.clone(), h.sub.clone()))).flatten();
        self.hits = find::search(cx, &q, self.mode);
        if q != self.asked { self.chosen = 0; self.asked = q; }
        else if let Some(k) = kept && let Some(i) = self.hits.iter().position(|h| h.group == k.0 && h.title == k.1 && h.sub == k.2) { self.chosen = i; }
        self.chosen = self.chosen.min(self.hits.len().saturating_sub(1));
    }
    fn take(&self, cx: &mut Cx, s: &'static zei_brain::symbols::Symbol, copy: bool) {
        cx.act(Action::Hide(Panel::Launcher));
        cx.act(Action::Do(Box::new(move |cx| find::write(cx, s.text, copy))));
    }
    fn go(&mut self, cx: &mut Cx, i: usize, other: bool) {
        if let Some(h) = self.hits.get(i) { let run = h.run.clone(); cx.act(Action::Hide(Panel::Launcher)); cx.act(Action::Do(Box::new(move |cx| find::run(cx, &run, other)))); }
    }

    /// First what is used most (or stands in the dock), then everything by name.
    fn programs(cx: &Cx) -> (Vec<String>, usize) {
        let mut top: Vec<(&String, u32)> = cx.settings.launches.iter().filter(|(k, _)| cx.apps.by_id(k).is_some()).map(|(k, n)| (k, *n)).collect();
        top.sort_by_key(|t| std::cmp::Reverse(t.1));
        let mut ids: Vec<String> = top.into_iter().map(|t| t.0.clone()).collect();
        for p in cx.settings.dock_pins.iter().flatten() { if !ids.contains(p) && cx.apps.by_id(p).is_some() { ids.push(p.clone()); } }
        // What the user put there stands first, in as many rows as it takes.
        let pins: Vec<String> = cx.settings.start_pins.iter().filter(|p| cx.apps.by_id(p).is_some()).cloned().collect();
        ids.retain(|i| !pins.contains(i));
        ids.truncate(COLUMNS - pins.len() % COLUMNS);
        ids.splice(0..0, pins);
        let n = ids.len();
        ids.extend(cx.apps.list.iter().map(|a| a.id.clone()));
        (ids, n)
    }
}

impl View for Launcher {
    fn area(&mut self, _: &mut Cx, screen: &Screen, _: At) -> Rect {
        let k = screen.scale;
        let h = (screen.area.h / k * 0.66).clamp(420.0, 760.0);
        let (w, h) = (((WIDE + SIDE * 2.0) * k).round(), ((h + SIDE * 2.0) * k).round());
        rect((screen.area.cx() - w / 2.0).round(), (screen.area.y + (screen.area.h - h) * 0.42).round(), w, h)
    }

    fn opened(&mut self, cx: &mut Cx) {
        self.field = Field::default();
        self.hits.clear();
        self.chosen = 0;
        self.mode = Mode::All;
        self.asked.clear();
        self.show = false;
        crate::services::search_opened(cx);
        if let Some(q) = cx.search_for.take() { if q == ":" { self.mode = Mode::Symbols; } else { self.field.set(&q); } self.look(cx); }
    }

    fn typed(&mut self, c: char, cx: &mut Cx) {
        // A colon first asks for an emoji, as it does in most chats.
        if c == ':' && self.field.is_empty() && self.mode == Mode::All { self.mode = Mode::Symbols; self.look(cx); return; }
        if self.field.typed(c) { self.look(cx); self.show = true; }
    }

    fn key(&mut self, k: KeyPress, cx: &mut Cx) -> bool {
        let typing = !self.field.is_empty() || self.mode != Mode::All;
        let (n, step) = if self.mode == Mode::Symbols { (self.signs.len(), SIGNS) } else if typing { (self.hits.len(), 1) } else { (self.listed, COLUMNS) };
        self.show = true;
        match k.code {
            0x1B | 0x08 if self.mode != Mode::All && self.field.is_empty() => { self.mode = Mode::All; self.look(cx); self.chosen = 0; }
            0x1B if typing => { self.field.set(""); self.mode = Mode::All; self.look(cx); self.chosen = 0; }
            0x28 if n > 0 => self.chosen = if self.chosen + step < n { self.chosen + step } else if typing { 0 } else { self.chosen },
            0x26 if n > 0 => self.chosen = if self.chosen >= step { self.chosen - step } else if typing { n - 1 } else { self.chosen },
            0x27 if (!typing || self.mode == Mode::Symbols) && n > 0 => self.chosen = (self.chosen + 1).min(n - 1),
            0x25 if (!typing || self.mode == Mode::Symbols) && n > 0 => self.chosen = self.chosen.saturating_sub(1),
            0x09 => { self.mode = match self.mode { Mode::All => Mode::Apps, Mode::Apps => Mode::Files, Mode::Files => Mode::Actions, Mode::Actions => Mode::Symbols, Mode::Symbols => Mode::All }; self.look(cx); }
            0x0D if self.mode == Mode::Symbols => if let Some(s) = self.signs.get(self.chosen) { self.take(cx, s, k.ctrl); },
            0x0D if typing => self.go(cx, self.chosen, k.ctrl),
            0x0D => if let Some(a) = Self::programs(cx).0.get(self.chosen) { cx.launch(a); cx.act(Action::Hide(Panel::Launcher)); },
            _ => { let used = self.field.key(k); if used { self.look(cx); } return used; }
        }
        true
    }

    fn draw(&mut self, ui: &mut Ui, cx: &mut Cx, room: Room) -> Option<Rect> {
        if crate::services::found_more(cx) { self.look(cx); }
        let typing = !self.field.is_empty() || self.mode != Mode::All;
        let open = room.open;
        let all = room.all().inset(SIDE);

        // ---- The field, and four drops that come out of it when there is nothing to type yet ----
        let apart = ui.spring_from(id("drops"), 0.0, if typing { 0.0 } else { 1.0 }, Feel::new(0.5, 0.74));
        let drop = FIELD;
        let gap = 14.0;
        let field_w = lerp(all.w, all.w - (drop + gap) * 4.0, apart.clamp(0.0, 1.1));
        ui.zoom(vec2(all.cx(), all.y + FIELD / 2.0), 0.92 + 0.08 * open);
        let field = rect(all.x, all.y, field_w, FIELD);
        let mut g = panel_glass(ui, cx, field, FIELD / 2.0);
        g.blend = lerp(26.0, 12.0, apart.clamp(0.0, 1.0));
        let modes = [(Mode::Apps, icon::SQUARES_FOUR, tr("Uygulamalar", "Apps")), (Mode::Files, icon::FOLDER_SIMPLE, tr("Dosyalar", "Files")), (Mode::Actions, icon::LIGHTNING, tr("Eylemler", "Actions")), (Mode::Symbols, icon::SMILEY, tr("Emoji ve simgeler", "Emoji and symbols"))];
        let places: Vec<Rect> = (0..4).map(|i| {
            let k = ((apart - i as f32 * 0.04) / (1.0 - i as f32 * 0.04)).max(0.0);
            rect(lerp(all.right() - drop, all.right() - (drop + gap) * (4 - i) as f32 + gap, k), all.y, drop, drop)
        }).collect();
        if apart > 0.02 { for p in &places { g.shapes.push(Shape::capsule(*p)); } }
        ui.glass(&g);
        for ((mode, glyph, name), p) in modes.iter().zip(&places) {
            if apart < 0.3 { break; }
            ui.save();
            ui.fade((apart - 0.3) / 0.7);
            let key = id(("mode", *glyph));
            let t = ui.touch(key, *p);
            ui.call(key, *name);
            let hot = ui.glow_of(key, t.hot);
            if hot > 0.01 { let c = ui.fill_soft(); ui.circle(p.center(), drop / 2.0 - 4.0, c.fade(hot)); }
            let c = ui.soft().mix(ui.ink(), hot);
            ui.icon(*glyph, p.center(), 22.0, c, Face::IconBold);
            if t.hot { cx.tip(name, room.desktop(vec2(p.cx(), p.bottom() + 6.0))); }
            if t.click { self.mode = *mode; self.look(cx); }
            ui.restore();
        }
        let soft = ui.soft();
        ui.icon(icon::MAGNIFYING_GLASS, vec2(field.x + 30.0, field.cy()), 22.0, soft, Face::IconBold);
        let mut inner = rect(field.x + 54.0, field.y, field.w - 74.0, field.h);
        if self.mode != Mode::All {
            let name = modes.iter().find(|m| m.0 == self.mode).map_or("", |m| m.2);
            let st = TextStyle::new(13.0, 600).color(ink_on(accent())).center();
            let w = ui.measure(name, &st).x + 20.0;
            let chip = rect(inner.x, field.cy() - 13.0, w, 26.0);
            ui.round(chip, 13.0, accent());
            ui.text(name, chip, &st);
            inner.cut_left(w + 10.0);
        }
        let ink = ui.ink();
        let style = TextStyle::new(21.0, 480).color(ink);
        self.field.draw(ui, cx, id("search"), inner, &style, tr("Ara", "Search"), true);

        // ---- Below: the programs, or what was found ----
        let below = rect(all.x, all.y + FIELD + 12.0, all.w, all.h - FIELD - 12.0);
        let wanted = if self.mode == Mode::Symbols { below.h.min(self.signs.len().div_ceil(SIGNS).max(1) as f32 * SIGN + 52.0) } else if typing { self.results_height().min(below.h) } else { below.h };
        let h = ui.spring_from(id("below"), below.h * 0.9, wanted, Feel::SMOOTH).max(0.0);
        let body = rect(below.x, below.y, below.w, h);
        if h > 24.0 {
            let g = panel_glass(ui, cx, body, 26.0);
            ui.glass(&g);
            if self.mode == Mode::Symbols { self.symbols(ui, cx, body); } else if typing { self.results(ui, cx, body, room); } else { self.grid(ui, cx, body, room); }
        }
        self.show = false;
        Some(room.all())
    }
}

impl Launcher {
    fn symbols(&mut self, ui: &mut Ui, cx: &mut Cx, body: Rect) {
        let (ink, soft) = (ui.ink(), ui.soft());
        if self.signs.is_empty() { return ui.text(tr("Sonuç yok", "Nothing found"), body, &TextStyle::new(14.0, 500).color(soft).center()); }
        let foot = 34.0;
        let view = rect(body.x, body.y + 1.0, body.w, body.h - foot);
        let key = id("signs");
        if self.show { scroll_to(ui, key, view.h, (self.chosen / SIGNS) as f32 * SIGN, SIGN + 14.0); }
        let y0 = view.y + 7.0 - scroll_begin(ui, key, view, self.signs.len().div_ceil(SIGNS) as f32 * SIGN + 14.0);
        let left = body.x + (body.w - SIGNS as f32 * SIGN) / 2.0;
        let (mut near, mut taken) = (None, None);
        let first = ((view.y - y0) / SIGN).max(0.0) as usize * SIGNS;
        for (i, s) in self.signs.iter().enumerate().skip(first).take(((view.h / SIGN) as usize + 2) * SIGNS) {
            let r = rect(left + (i % SIGNS) as f32 * SIGN, y0 + (i / SIGNS) as f32 * SIGN, SIGN, SIGN);
            let t = ui.touch(id(("sign", i)), r);
            let hot = ui.glow_of(id(("sign", i)), t.hot);
            if i == self.chosen { let c = ui.fill_soft(); ui.round(r.inset(2.0), 12.0, c.fade(1.9)); } else if hot > 0.01 { let c = ui.fill_soft(); ui.round(r.inset(2.0), 12.0, c.fade(hot)); }
            ui.text(s.text, r, &TextStyle::new(27.0, 480).color(ink).center());
            if t.hot { near = Some(*s); }
            if t.click || t.right { taken = Some((*s, t.right)); }
        }
        scroll_end(ui);
        // The name of what is under the pointer, or chosen.
        if let Some(s) = near.or(self.signs.get(self.chosen).copied()) {
            let line = rect(body.x + 20.0, body.bottom() - foot, body.w - 40.0, foot - 4.0);
            ui.text(s.name(!crate::english()), rect(line.x, line.y, line.w - 230.0, line.h), &TextStyle::new(13.0, 580).color(ink));
            ui.text(tr("Enter yazar  ·  Ctrl+Enter kopyalar", "Enter types  ·  Ctrl+Enter copies"), line, &TextStyle::new(11.5, 480).color(soft).right());
        }
        if let Some((s, copy)) = taken { self.take(cx, s, copy); }
    }

    fn grid(&mut self, ui: &mut Ui, cx: &mut Cx, body: Rect, room: Room) {
        let (ids, top) = Self::programs(cx);
        self.listed = ids.len();
        let view = body.inset_xy(0.0, 1.0);
        let left = body.x + (body.w - CELL.x * COLUMNS as f32) / 2.0;
        let rows = |n: usize| n.div_ceil(COLUMNS);
        let head = 34.0;
        let first = if top > 0 { head + rows(top) as f32 * CELL.y } else { 0.0 };
        let content = first + head + rows(ids.len() - top) as f32 * CELL.y + 16.0;
        let place = |i: usize| {
            let (n, y) = if i < top { (i, head) } else { (i - top, first + head) };
            rect(left + (n % COLUMNS) as f32 * CELL.x, y + (n / COLUMNS) as f32 * CELL.y, CELL.x, CELL.y)
        };
        let key = id("grid");
        if self.show && self.chosen < ids.len() { let r = place(self.chosen); scroll_to(ui, key, view.h, r.y - 34.0, r.h + 46.0); }
        let y0 = view.y - scroll_begin(ui, key, view, content);
        if top > 0 { heading(ui, tr("Sık kullanılan", "Used most"), rect(left + 12.0, y0 + 10.0, 300.0, 22.0)); }
        heading(ui, tr("Tüm uygulamalar", "All apps"), rect(left + 12.0, y0 + first + 10.0, 300.0, 22.0));
        for (i, app) in ids.iter().enumerate() {
            let r = place(i).offset(0.0, y0);
            if r.bottom() < view.y || r.y > view.bottom() { continue; }
            let key = id(("grid", i));
            let t = row(ui, key, r.inset(3.0), self.chosen == i && self.show_choice(ui));
            let press = ui.spring(key ^ 9, t.held as u8 as f32, Feel::QUICK);
            let at = Rect::centered(vec2(r.cx(), r.y + 39.0), 54.0, 54.0).scaled(1.0 - 0.08 * press);
            match cx.icon(app) { Some(img) => ui.image(&img, at, 1.0, 0.0), None => { let c = ui.fill_soft(); ui.squircle(at, 12.0, c) } }
            let ink = ui.ink();
            let name = cx.app_name(app);
            ui.text(&name, rect(r.x + 5.0, r.y + 69.0, r.w - 10.0, 20.0), &TextStyle::new(12.0, 500).color(ink).center());
            if t.click { cx.launch(app); cx.act(Action::Hide(Panel::Launcher)); }
            if t.right { bar::app_menu(cx, app, None, room.desktop(vec2(ui.mouse().x + 100.0, ui.mouse().y)), false); }
        }
        scroll_end(ui);
    }

    /// The frame around the chosen one only shows once the arrows were used.
    fn show_choice(&self, _: &Ui) -> bool { self.chosen > 0 || self.show }

    fn results_height(&self) -> f32 {
        let mut h = 14.0;
        let mut last = None;
        for x in &self.hits { if last != Some(x.group) { h += 28.0; last = Some(x.group); } h += if x.group == find::Group::Best { 62.0 } else { 44.0 }; }
        if self.hits.is_empty() { 74.0 } else { h }
    }

    fn results(&mut self, ui: &mut Ui, cx: &mut Cx, body: Rect, room: Room) {
        if self.hits.is_empty() {
            let c = ui.faint();
            let hint = if self.field.is_empty() { tr("Aramaya başla", "Start typing") } else { tr("Sonuç yok", "Nothing found") };
            return ui.text(hint, body, &TextStyle::new(14.0, 500).color(c).center());
        }
        let view = body.inset_xy(0.0, 1.0);
        let key = id("results");
        let total = self.results_height();
        if self.show {
            let (mut y, mut last) = (7.0, None);
            for (i, x) in self.hits.iter().enumerate() {
                if last != Some(x.group) { y += 28.0; last = Some(x.group); }
                let h = if x.group == find::Group::Best { 62.0 } else { 44.0 };
                if i == self.chosen { scroll_to(ui, key, view.h, y - 28.0, h + 34.0); }
                y += h;
            }
        }
        let y0 = view.y - scroll_begin(ui, key, view, total);
        let (mut y, mut last, mut go) = (y0 + 7.0, None, None);
        for (i, x) in self.hits.clone().into_iter().enumerate() {
            if last != Some(x.group) { heading(ui, x.group.name(), rect(body.x + 20.0, y, 300.0, 28.0)); y += 28.0; last = Some(x.group); }
            let best = x.group == find::Group::Best;
            let h = if best { 62.0 } else { 44.0 };
            let r = rect(body.x + 8.0, y, body.w - 16.0, h);
            y += h;
            if r.bottom() < view.y || r.y > view.bottom() { continue; }
            let t = row(ui, id(("hit", i)), r, i == self.chosen);
            let size = if best { 42.0 } else { 28.0 };
            let at = Rect::centered(vec2(r.x + 8.0 + size / 2.0 + if best { 0.0 } else { 4.0 }, r.cy()), size, size);
            match &x.face {
                find::Face::App(a) => if let Some(img) = cx.icon(a) { ui.image(&img, at, 1.0, 0.0); },
                find::Face::File(f) => if let Some(img) = cx.file_icon(f) { ui.image(&img, at, 1.0, 0.0); },
                find::Face::Sign(s) => { let ink = ui.ink(); ui.text(s, at.inset(-6.0), &TextStyle::new(size * 0.82, 480).color(ink).center()); }
                find::Face::Glyph(g, c) => ui.tile_of(at, *g, *c),
            }
            let left = r.x + size + if best { 22.0 } else { 26.0 };
            let (ink, soft) = (ui.ink(), ui.soft());
            let hint = i == self.chosen;
            let wide = r.right() - left - if hint { 48.0 } else { 14.0 };
            if best {
                ui.text(&x.title, rect(left, r.y + 9.0, wide, 24.0), &TextStyle::new(17.0, 620).color(ink));
                ui.text(&x.sub, rect(left, r.y + 33.0, wide, 18.0), &TextStyle::new(12.5, 450).color(soft));
            } else {
                let st = TextStyle::new(14.0, 520).color(ink);
                let w = ui.measure(&x.title, &st).x.min(wide * 0.62);
                ui.text(&x.title, rect(left, r.y, w + 2.0, h), &st);
                ui.text(&x.sub, rect(left + w + 12.0, r.y, wide - w - 12.0, h), &TextStyle::new(12.5, 450).color(soft));
            }
            if hint { ui.icon(icon::ARROW_BEND_DOWN_LEFT, vec2(r.right() - 24.0, r.cy()), 15.0, soft, Face::IconBold); }
            if t.click { go = Some(i); }
            if t.right { match &x.run {
                find::Run::App(a) => bar::app_menu(cx, a, None, room.desktop(vec2(ui.mouse().x + 100.0, ui.mouse().y)), false),
                find::Run::Open(p) if !p.contains("://") => cx.act(Action::Reveal(p.into())),
                _ => {}
            } }
        }
        scroll_end(ui);
        if let Some(i) = go { self.go(cx, i, false); }
    }
}

