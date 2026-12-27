// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! What was copied, as cards on a shelf at the bottom of the screen. The chosen one goes where the user was typing.
use std::{sync::Arc, time::SystemTime};

use zei_content::{Item, Kind};
use zei_core::{motion::Feel, *};
use zei_gfx::{Face, Glass, Shape, TextStyle, icon};
use zei_shell::Screen;

use crate::{cx::{Action, At, Cx, Panel, Room, View}, host::KeyPress, menu::Menu, tr, ui::{Ui, id}, widgets::*};

const SIDE: f32 = 44.0;
const CARD: f32 = 206.0;
const GAP: f32 = 12.0;

#[derive(Default)]
pub struct Shelf { only: Only, field: Field, list: Vec<Arc<Item>>, chosen: usize, scroll: f32, mouse: Option<Vec2>, follow: bool, /** Something of it is being carried out. */ out: bool }

/// What is shown of it. Ctrl+Tab goes on to the next.
#[derive(Clone, Copy, Default, PartialEq)]
enum Only { #[default] All, Text, Link, Picture, File }
const KINDS: [Only; 5] = [Only::All, Only::Text, Only::Link, Only::Picture, Only::File];

impl Only {
    fn name(self) -> &'static str { match self { Only::All => tr("Hepsi", "All"), Only::Text => tr("Yazı", "Text"), Only::Link => tr("Bağlantı", "Links"), Only::Picture => tr("Resim", "Pictures"), Only::File => tr("Dosya", "Files") } }
    fn fits(self, i: &Item) -> bool {
        match (self, &i.kind) { (Only::All, _) | (Only::Picture, Kind::Picture { .. }) | (Only::File, Kind::Files(_)) => true, (Only::Text, Kind::Text { text, .. }) => !web(text), (Only::Link, Kind::Text { text, .. }) => web(text), _ => false }
    }
}

fn web(t: &str) -> bool { let t = t.trim(); t.starts_with("http") && !t.contains(char::is_whitespace) }

impl Shelf {
    fn show_only(&mut self, k: Only, cx: &Cx) { self.only = k; (self.chosen, self.scroll) = (0, 0.0); self.look(cx); self.follow = true; }
    fn look(&mut self, cx: &Cx) {
        let q = fold(&self.field.text());
        let words: Vec<&str> = q.split_whitespace().collect();
        let all = &cx.services.clips;
        // Pinned things first, then the newest.
        let only = self.only;
        let fits = |i: &&Arc<Item>| only.fits(i) && (words.is_empty() || { let t = searched(i); words.iter().all(|w| t.contains(w)) });
        self.list = all.iter().filter(|i| i.pinned).filter(fits).chain(all.iter().filter(|i| !i.pinned).filter(fits)).cloned().collect();
        self.chosen = self.chosen.min(self.list.len().saturating_sub(1));
    }
    fn paste(&self, cx: &mut Cx, i: usize, plain: bool) {
        let Some(item) = self.list.get(i) else { return };
        let (id, before) = (item.id, cx.before);
        cx.act(Action::Hide(Panel::Clipboard));
        cx.act(Action::Do(Box::new(move |cx| cx.services.paste(id, before, plain))));
    }
}

fn searched(i: &Item) -> String {
    match &i.kind { Kind::Text { text, .. } => fold(&text.chars().take(4000).collect::<String>()), Kind::Picture { .. } => fold("resim picture ekran image"), Kind::Files(f) => fold(&f.iter().filter_map(|p| p.file_name()).map(|n| n.to_string_lossy()).collect::<Vec<_>>().join(" ")) + " dosya file" }
}

pub fn ago(t: SystemTime) -> String {
    let s = t.elapsed().map_or(0, |d| d.as_secs());
    match s { 0..60 => tr("şimdi", "now").into(), 60..3600 => format!("{} {}", s / 60, tr("dk", "min")), 3600..86400 => format!("{} {}", s / 3600, tr("sa", "h")), _ => format!("{} {}", s / 86400, tr("gün", "d")) }
}

/// "#1E90FF" and the like: shown as the colour it is.
fn colour(t: &str) -> Option<Color> { if t.len() > 64 { return None; } zei_brain::kinds::colour(t.trim()).map(|c| Color { r: c[0] as f32 / 255.0, g: c[1] as f32 / 255.0, b: c[2] as f32 / 255.0, a: 1.0 }) }

impl View for Shelf {
    fn area(&mut self, _: &mut Cx, screen: &Screen, _: At) -> Rect {
        let k = screen.scale;
        let w = (screen.area.w / k - 60.0).min(1500.0);
        rect((screen.area.cx() - (w / 2.0 + SIDE) * k).round(), (screen.area.bottom() - (318.0 + SIDE + 110.0) * k).round(), ((w + SIDE * 2.0) * k).round(), ((318.0 + SIDE * 2.0) * k).round())
    }
    fn opened(&mut self, cx: &mut Cx) { *self = Shelf::default(); self.look(cx); }
    fn typed(&mut self, c: char, cx: &mut Cx) { if self.field.typed(c) { self.chosen = 0; self.look(cx); self.follow = true; } }
    fn key(&mut self, k: KeyPress, cx: &mut Cx) -> bool {
        let n = self.list.len();
        self.follow = true;
        match k.code {
            0x27 if !k.ctrl => self.chosen = (self.chosen + 1).min(n.saturating_sub(1)),
            0x25 if !k.ctrl => self.chosen = self.chosen.saturating_sub(1),
            0x0D if k.ctrl => if let Some(i) = self.list.get(self.chosen) { cx.services.copy_clip(i.id); cx.act(Action::Hide(Panel::Clipboard)); },
            0x09 if k.ctrl => { let at = KINDS.iter().position(|o| *o == self.only).unwrap_or(0); self.show_only(KINDS[(at + if k.shift { 4 } else { 1 }) % 5], cx); }
            0x0D => self.paste(cx, self.chosen, k.shift),
            // With Alt it is AltGr: a sign of the keyboard, # or [, on its way into the field.
            0x31..=0x39 if k.ctrl && !k.alt => self.paste(cx, (k.code - 0x31) as usize, k.shift),
            0x2E => if let Some(i) = self.list.get(self.chosen) { cx.services.forget_clip(i.id); },
            0x50 if k.ctrl && !k.alt => if let Some(i) = self.list.get(self.chosen) { cx.services.pin_clip(i.id, !i.pinned); },
            0x1B if !self.field.is_empty() => { self.field.set(""); self.look(cx); }
            _ => { let used = self.field.key(k); if used { self.look(cx); } return used; }
        }
        true
    }

    fn draw(&mut self, ui: &mut Ui, cx: &mut Cx, room: Room) -> Option<Rect> {
        self.look(cx);
        let all = room.all().inset(SIDE);
        ui.translate(0.0, (1.0 - room.open) * 40.0);
        ui.zoom(vec2(all.cx(), all.bottom()), 0.97 + 0.03 * room.open);
        let g = panel_glass(ui, cx, all, 32.0);
        ui.glass(&g);
        ui.back(id("shelf"), all);
        let (ink, soft) = (ui.ink(), ui.soft());

        let find = rect(all.x + 18.0, all.y + 14.0, 300.0, 38.0);
        let c = ui.fill_soft();
        ui.round(find, 19.0, c);
        ui.icon(icon::MAGNIFYING_GLASS, vec2(find.x + 20.0, find.cy()), 16.0, soft, Face::IconBold);
        self.field.draw(ui, cx, id("find"), rect(find.x + 38.0, find.y, find.w - 52.0, find.h), &TextStyle::new(14.0, 500).color(ink), tr("Panoda ara", "Search the clipboard"), true);
        let mut x = find.right() + 14.0;
        if !cx.services.clips.is_empty() {
            for k in KINDS {
                let w = ui.measure(k.name(), &TextStyle::new(12.5, 560)).x + 24.0;
                let r = rect(x, find.y + 4.0, w, 30.0);
                let key = id(("only", k as u8));
                let t = ui.touch(key, r);
                let on = ui.spring(key, (self.only == k) as u8 as f32, Feel::new(0.22, 1.0));
                let hot = ui.spring(key ^ 1, t.hot as u8 as f32, Feel::QUICK);
                let c = ink.alpha(ink.a * (0.06 * hot + 0.13 * on));
                ui.round(r, 15.0, c);
                ui.text(k.name(), r, &TextStyle::new(12.5, 560).color(soft.mix(ink, on)).center());
                if t.click { self.show_only(k, cx); }
                x += w + 2.0;
            }
        }
        if !self.list.is_empty() {
            ui.text(tr("Enter yapıştırır · Shift+Enter düz metin · Ctrl+Enter kopyalar · Ctrl+Tab türü değiştirir · dışarı sürüklenebilir", "Enter pastes · Shift+Enter plain · Ctrl+Enter copies · Ctrl+Tab changes the kind · can be dragged out"), rect(x + 14.0, find.y, all.right() - x - 84.0, find.h), &TextStyle::new(12.0, 480).color(soft));
            if round_button(ui, id("clear"), vec2(all.right() - 38.0, find.cy()), 17.0, icon::TRASH, Face::IconFill, None).click {
                let at = room.desktop(vec2(all.right() - 60.0, find.cy()));
                Menu::new(true).danger(icon::TRASH, tr("Geçmişi temizle (sabitler kalır)", "Clear history (pinned ones stay)"), |cx| cx.services.clear_clips()).item(icon::ARROW_LEFT, tr("Vazgeç", "Cancel"), |_| {}).open(cx, at);
            }
        }

        let line = rect(all.x + 8.0, all.y + 64.0, all.w - 16.0, all.h - 76.0);
        if self.list.is_empty() {
            let text = if !cx.settings.clipboard { tr("Pano geçmişi ayarlardan kapatılmış", "Clipboard history is turned off in the settings") } else if self.field.is_empty() && self.only == Only::All { tr("Kopyaladıkların burada görünecek", "What you copy will show here") } else { tr("Bulunamadı", "Nothing found") };
            ui.icon(icon::CLIPBOARD_TEXT, vec2(line.cx(), line.cy() - 22.0), 44.0, soft, Face::Icon);
            ui.text(text, rect(line.x, line.cy() + 10.0, line.w, 24.0), &TextStyle::new(14.0, 520).color(soft).center());
            return Some(room.all());
        }

        // The wheel moves the shelf sideways; choosing with the keys brings the card into view.
        let step = CARD + GAP;
        let max = (self.list.len() as f32 * step + 20.0 - line.w).max(0.0);
        if ui.inside() && ui.wheel() != 0.0 { self.scroll -= ui.wheel() * step; self.follow = false; }
        if self.follow { let x = self.chosen as f32 * step; if x < self.scroll + step { self.scroll = x - step * 0.4; } if x + step * 1.4 > self.scroll + line.w { self.scroll = x + step * 1.4 - line.w; } }
        self.scroll = self.scroll.clamp(0.0, max);
        let scroll = ui.spring(id("scroll"), self.scroll, Feel::new(0.28, 1.0));
        // Only a pointer that moved chooses, not one that happens to lie there.
        let mouse = ui.mouse();
        let moved = ui.inside() && self.mouse.is_some_and(|m| (m - mouse).length() > 1.0);
        self.mouse = Some(mouse);

        ui.clip(line);
        ui.clip_hits(line);
        let first = (scroll / step).floor().max(0.0) as usize;
        for i in first..self.list.len().min(first + (line.w / step) as usize + 2) {
            let item = self.list[i].clone();
            let r = rect(line.x + 10.0 + i as f32 * step - scroll, line.y + 4.0, CARD, line.h - 10.0);
            let key = id(("clip", item.id));
            let t = ui.touch(key, r);
            if t.hot && moved { self.chosen = i; self.follow = false; }
            let on = ui.spring(key, (i == self.chosen) as u8 as f32, Feel::new(0.2, 1.0));
            let press = ui.spring(key ^ 1, t.held as u8 as f32, Feel::QUICK);
            let come = ui.spring_from(key ^ 2, 0.0, 1.0, Feel::new(0.34 + (i - first) as f32 * 0.03, 0.9));
            ui.save();
            ui.fade(come);
            ui.translate(0.0, (1.0 - come) * 30.0);
            let r = r.scaled(1.0 - 0.03 * press);
            let dark = ui.dark;
            let mut g = Glass::tile(Shape::new(r, 20.0), dark);
            if on > 0.01 { let bright = if dark { MIST } else { WHITE }; g.tint = g.tint.mix(bright.alpha(g.tint.a), 0.16 * on); }
            ui.glass(&g);
            if on > 0.01 { ui.round_line(r.inset(1.0), 19.0, 2.0, accent().alpha(on)); }
            self.card(ui, cx, &item, r, i);
            ui.restore();
            if t.click { self.paste(cx, i, false); }
            if t.held && !self.out && t.drag.is_some_and(|d| d.x.hypot(d.y) > 12.0) { self.out = true; take_out(cx, room.hwnd, &item); break; }
            if t.right { self.chosen = i; clip_menu(cx, &item, room.desktop(vec2(r.cx(), r.y + 40.0))); }
        }
        ui.unclip_hits();
        ui.unclip();
        Some(room.all())
    }
}

impl Shelf {
    fn card(&self, ui: &mut Ui, cx: &mut Cx, item: &Item, r: Rect, i: usize) {
        let link = if ui.dark { accent().mix(CREAM, 0.35) } else { rgb(0x4B1E9B) };
        let (ink, soft) = (ui.ink(), ui.soft());
        let head = rect(r.x + 12.0, r.y + 9.0, r.w - 24.0, 24.0);
        if let Some(p) = &item.program && let Some(img) = cx.file_icon(&p.to_string_lossy()) { ui.image(&img, Rect::centered(vec2(head.x + 9.0, head.cy()), 18.0, 18.0), 1.0, 0.0); } else { ui.icon(icon::CLIPBOARD_TEXT, vec2(head.x + 9.0, head.cy()), 15.0, soft, Face::IconFill); }
        ui.text(&item.source, rect(head.x + 24.0, head.y, head.w - 84.0, head.h), &TextStyle::new(11.5, 580).color(soft));
        if item.pinned { ui.icon(icon::PUSH_PIN, vec2(head.right() - 6.0, head.cy()), 14.0, ORANGE, Face::IconFill); }
        else { ui.text(&ago(item.at), rect(head.right() - 60.0, head.y, 60.0, head.h), &TextStyle::new(11.0, 500).color(soft).right()); }
        let body = rect(r.x + 12.0, r.y + 38.0, r.w - 24.0, r.h - 68.0);
        let foot = rect(r.x + 12.0, r.bottom() - 25.0, r.w - 24.0, 18.0);
        let what = match &item.kind {
            Kind::Text { text, styled } => {
                if let Some(c) = colour(text) {
                    ui.round(body, 12.0, c);
                    ui.text(text.trim(), body, &TextStyle::new(17.0, 640).center().color(if c.luminance() > 0.5 { BLACK } else { CREAM }));
                    tr("Renk", "Colour").to_owned()
                } else {
                    let shown: String = text.trim().chars().take(360).collect();
                    let web = web(text);
                    ui.clip(body);
                    ui.text(&shown, body, &TextStyle::new(12.5, 480).lines(9).color(if web { link } else { ink }));
                    ui.unclip();
                    if web { tr("Bağlantı", "Link").into() } else { format!("{} {}{}", text.chars().count(), tr("harf", "characters"), if *styled { tr(" · biçimli", " · styled") } else { "" }) }
                }
            }
            Kind::Picture { w, h, thumb, .. } => {
                let px = thumb.clone();
                if let Some(img) = cx.picture(&format!("clip:{}", item.id), move || Some((*px).clone())) { ui.image_cover(&img, body, 1.0, 12.0); }
                format!("{w} × {h}")
            }
            Kind::Files(files) => {
                if let [one] = &files[..] {
                    if let Some(img) = cx.file_icon(&one.to_string_lossy()) { ui.image(&img, Rect::centered(vec2(body.cx(), body.cy() - 18.0), 62.0, 62.0), 1.0, 0.0); }
                    ui.text(&one.file_name().unwrap_or_default().to_string_lossy(), rect(body.x, body.cy() + 20.0, body.w, 34.0), &TextStyle::new(12.5, 560).lines(2).center().color(ink));
                } else {
                    for (j, f) in files.iter().take(5).enumerate() {
                        let y = body.y + j as f32 * 25.0;
                        if let Some(img) = cx.file_icon(&f.to_string_lossy()) { ui.image(&img, rect(body.x, y + 2.0, 19.0, 19.0), 1.0, 0.0); }
                        ui.text(&f.file_name().unwrap_or_default().to_string_lossy(), rect(body.x + 26.0, y, body.w - 26.0, 23.0), &TextStyle::new(12.0, 500).color(ink));
                    }
                }
                if files.len() == 1 { tr("Dosya", "File").into() } else { format!("{} {}", files.len(), tr("dosya", "files")) }
            }
        };
        ui.text(&what, foot, &TextStyle::new(11.0, 500).color(soft));
        if i < 9 { ui.text(&format!("Ctrl+{}", i + 1), foot, &TextStyle::new(10.5, 560).color(soft.fade(0.8)).right()); }
    }
}

/// Out over another program, as a copy: the card stays here.
fn take_out(cx: &mut Cx, window: isize, item: &Item) {
    use zei_shell::carry::Load;
    let load = match &item.kind { Kind::Text { text, .. } => Load::Text(text.to_string()), Kind::Picture { file, .. } => Load::Files(vec![file.to_path_buf()]), Kind::Files(f) => Load::Files(f.to_vec()) };
    cx.act(Action::Hide(Panel::Clipboard));
    if crate::host::on_stage() { return; }
    cx.act(Action::Do(Box::new(move |_| {
        zei_shell::carry::copy_out(window, &load, true);
        crate::host::push(crate::host::Raw::Pointer(window, crate::ui::Pointer::Cancel));
        crate::host::push(crate::host::Raw::Pointer(window, crate::ui::Pointer::Leave));
    })));
}

fn clip_menu(cx: &mut Cx, item: &Item, at: At) {
    let (i, pinned, before) = (item.id, item.pinned, cx.before);
    let paste = move |plain: bool| move |cx: &mut Cx| { cx.act(Action::Hide(Panel::Clipboard)); cx.act(Action::Do(Box::new(move |cx| cx.services.paste(i, before, plain)))); };
    let mut m = Menu::new(false).item(icon::CLIPBOARD_TEXT, tr("Yapıştır", "Paste"), paste(false));
    if matches!(item.kind, Kind::Text { styled: true, .. } | Kind::Files(_)) { m = m.item(icon::TEXT_T, tr("Düz metin olarak yapıştır", "Paste as plain text"), paste(true)); }
    m = m.item(icon::COPY, tr("Yalnızca kopyala", "Only copy"), move |cx| { cx.services.copy_clip(i); cx.act(Action::Hide(Panel::Clipboard)); });
    match &item.kind {
        Kind::Picture { file, .. } => { let f = file.to_string_lossy().into_owned(); m = m.item(icon::IMAGE, tr("Aç", "Open"), move |cx| cx.act(Action::Open(f))); }
        Kind::Files(f) if f.len() == 1 => { let f = f[0].clone(); m = m.item(icon::FOLDER, tr("Dosya konumunu göster", "Show in folder"), move |cx| cx.act(Action::Reveal(f))); }
        Kind::Text { text, .. } if web(text) => { let t = text.trim().to_owned(); m = m.item(icon::GLOBE, tr("Aç", "Open"), move |cx| cx.act(Action::Open(t))); }
        _ => {}
    }
    if let Kind::Text { text, .. } = &item.kind && zei_brain::qr::encode(text.trim()).is_some() { let t = text.clone(); m = m.item(icon::QR_CODE, tr("Telefona QR kodla ver", "To the phone as a QR code"), move |cx| { cx.act(Action::Hide(Panel::Clipboard)); crate::shelf::code(cx, &t); }); }
    m.item(if pinned { icon::PUSH_PIN_SLASH } else { icon::PUSH_PIN }, if pinned { tr("Sabitlemeyi kaldır", "Unpin") } else { tr("Sabitle", "Pin") }, move |cx| cx.services.pin_clip(i, !pinned))
        .rule().danger(icon::TRASH, tr("Sil", "Delete"), move |cx| cx.services.forget_clip(i)).open(cx, at);
}

fn fold(s: &str) -> String { s.chars().map(zei_core::text::fold).collect() }
