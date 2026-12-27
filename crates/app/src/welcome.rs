// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The first hello: a few pages, then what matters to choose.
use zei_core::{motion::Feel, *};
use zei_gfx::{Face, Glass, Shape, TextStyle, icon};
use zei_shell::Screen;

use crate::{cx::{Action, At, Cx, Panel, Room, View}, host::KeyPress, tr, ui::{Ui, id}, widgets::*};

const SIDE: f32 = 60.0;

#[derive(Default)]
pub struct Welcome { page: usize, asked: bool }

impl Welcome {
    fn end(&self, cx: &mut Cx) { let old = cx.settings.clone(); cx.settings.welcome_shown = true; cx.changed(&old); cx.act(Action::Hide(Panel::Welcome)); }
    fn choice(&self, ui: &mut Ui, r: &mut Rect, title: &str, sub: &str, v: &mut bool) {
        let l = r.cut_top(66.0).inset_xy(0.0, 3.0);
        let c = ui.fill_soft().fade(0.6);
        ui.round(l, 16.0, c);
        let (ink, soft) = (ui.ink(), ui.soft());
        ui.text(title, rect(l.x + 18.0, l.y + 11.0, l.w - 100.0, 20.0), &TextStyle::new(14.5, 600).color(ink));
        ui.text(sub, rect(l.x + 18.0, l.y + 32.0, l.w - 100.0, 18.0), &TextStyle::new(12.0, 480).color(soft));
        if switch(ui, id(("choice", title)), vec2(l.right() - 40.0, l.cy()), *v) { *v = !*v; }
    }
}

impl View for Welcome {
    fn area(&mut self, _: &mut Cx, screen: &Screen, _: At) -> Rect {
        let k = screen.scale;
        let (w, h) = ((620.0 + SIDE * 2.0) * k, (520.0 + SIDE * 2.0) * k);
        rect((screen.area.cx() - w / 2.0).round(), (screen.area.cy() - h / 2.0).round(), w.round(), h.round())
    }
    fn opened(&mut self, _: &mut Cx) { self.page = 0; }
    fn stays(&self) -> bool { true }
    fn key(&mut self, k: KeyPress, cx: &mut Cx) -> bool {
        match k.code { 0x1B => self.end(cx), 0x0D | 0x27 if self.page < 3 => self.page += 1, 0x0D => self.end(cx), 0x25 => self.page = self.page.saturating_sub(1), _ => return false }
        true
    }

    fn draw(&mut self, ui: &mut Ui, cx: &mut Cx, room: Room) -> Option<Rect> {
        let all = room.all().inset(SIDE);
        ui.zoom(all.center(), 0.92 + 0.08 * room.open);
        let g = panel_glass(ui, cx, all, 36.0);
        ui.glass(&g);
        ui.back(id("sheet"), all);
        let (ink, soft) = (ui.ink(), ui.soft());

        // A drop of glass that becomes what each page is about.
        let forms: [(f32, f32, f32); 4] = [(120.0, 120.0, 30.0), (330.0, 74.0, 26.0), (300.0, 60.0, 30.0), (96.0, 96.0, 48.0)];
        let (w, h, radius) = forms[self.page];
        let feel = Feel::new(0.55, 0.68);
        let (w, h, radius) = (ui.spring(id("fw"), w, feel), ui.spring(id("fh"), h, feel), ui.spring(id("fr"), radius, feel));
        let at = vec2(all.cx(), all.y + 118.0);
        let dark = ui.dark;
        let black = self.page != 1;
        ui.glass(&Glass { tint: if black { rgb(0x080412).alpha(0.90) } else { CREAM.alpha(0.16) }, ..Glass::panel(Shape::new(Rect::centered(at, w, h), radius), dark) });
        for i in 0..4 {
            let a = ui.spring(id(("form", i)), (i == self.page) as u8 as f32, Feel::new(0.3, 1.0)).clamp(0.0, 1.0);
            if a < 0.01 { continue; }
            ui.save();
            ui.fade(a);
            match i {
                0 => {
                    let open = ui.spring_from(id("ring"), 0.0, 1.0, Feel::new(1.1, 0.95)).clamp(0.0, 1.0);
                    ui.glow(vec2(at.x + 26.0, at.y - 26.0), 58.0, zei_gfx::mark::LIGHT.alpha(0.42 * open), Rect::centered(at, 118.0, 118.0), 29.0);
                    ui.ring_sign(at, 60.0, zei_gfx::mark::LARGE, zei_gfx::mark::CREAM, zei_gfx::mark::LIGHT, open);
                }
                1 => for (j, own) in ["own:apps", "own:downloads", "own:settings", "own:bin"].into_iter().enumerate() { crate::icons::draw_own(ui, own, Rect::centered(vec2(at.x + (j as f32 - 1.5) * 72.0, at.y), 54.0, 54.0)); },
                2 => {
                    ui.icon(icon::MUSIC_NOTES, vec2(at.x - 116.0, at.y), 26.0, rgb(0xFF375F), Face::IconFill);
                    ui.text(tr("Şimdi çalıyor", "Now playing"), rect(at.x - 90.0, at.y - 20.0, 180.0, 40.0), &TextStyle::new(15.0, 600));
                    for (j, b) in [0.5f32, 1.0, 0.7, 0.4].into_iter().enumerate() { ui.round(Rect::centered(vec2(at.x + 98.0 + j as f32 * 8.0, at.y), 4.0, 26.0 * b), 2.0, rgb(0xFF375F)); }
                }
                _ => ui.icon(icon::CHECK, at, 50.0, GREEN, Face::IconBold),
            }
            ui.restore();
        }

        let texts = [
            (tr("ZeiLand'a hoş geldin", "Welcome to ZeiLand"), tr("Windows masaüstün için cam bir dock, üst çubuk, arama ve canlı bir ada.", "A dock of glass, a menu bar, search and a living island for your Windows desktop.")),
            (tr("Dock ve arama", "Dock and search"), tr("Simgeleri sürükleyerek sırala, sağ tıkla, üzerinde bekleyip pencereleri gör. Win tuşu ya da ilk simge aramayı açar: uygulama, dosya, hesap, ne yazarsan.", "Drag icons to order them, right-click, or rest on one to see its windows. The Win key or the first icon opens search: apps, files, sums, whatever you type.")),
            (tr("Ada", "The island"), tr("Çalan müzik, aramalar, zamanlayıcı, indirmeler ve pil ekranın üst ortasında görünür. Üzerine gelince açılır.", "Music, calls, timers, downloads and batteries show at the top centre. It opens under the pointer.")),
            (tr("Son olarak", "Last of all"), ""),
        ];
        let (title, text) = texts[self.page];
        let come = ui.spring_from(id(("page", self.page)), 0.0, 1.0, Feel::new(0.4, 1.0));
        ui.save();
        ui.fade(come);
        ui.translate(0.0, 12.0 * (1.0 - come));
        ui.text(title, rect(all.x, all.y + 206.0, all.w, 40.0), &TextStyle::new(32.0, 700).own().color(ink).center());
        if !text.is_empty() { ui.text(text, rect(all.x + 48.0, all.y + 256.0, all.w - 96.0, 100.0), &TextStyle::new(15.0, 480).lines(4).color(soft).center()); }
        if self.page == 3 {
            let mut r = rect(all.x + 50.0, all.y + 252.0, all.w - 100.0, 210.0);
            let old = cx.settings.clone();
            let mut s = old.clone();
            self.choice(ui, &mut r, tr("Görev çubuğunun yerini al", "Take the taskbar's place"), tr("İstediğin an ayarlardan geri alınır", "Taken back in the settings at any time"), &mut s.shell);
            if !std::mem::replace(&mut self.asked, true) { cx.ask_autostart(None); }
            let mut on = cx.autostart.unwrap_or(true);
            let was = on;
            self.choice(ui, &mut r, tr("Windows ile başlat", "Start with Windows"), tr("Oturum açınca hazır olur", "Ready when you sign in"), &mut on);
            if on != was { cx.autostart = Some(on); cx.ask_autostart(Some(on)); }
            self.choice(ui, &mut r, tr("Kendiliğinden güncelle", "Update by itself"), tr("Yeni sürümler uygun bir anda kurulur", "New versions are installed at a good moment"), &mut s.auto_update);
            if s != old { cx.settings = s; cx.changed(&old); }
        }
        ui.restore();

        for i in 0..4 {
            let on = ui.spring(id(("dot", i)), (i == self.page) as u8 as f32, Feel::SMOOTH).max(0.0);
            let c = ui.faint().mix(ui.ink(), on.min(1.0));
            ui.round(Rect::centered(vec2(all.cx() + (i as f32 - 1.5) * 18.0, all.bottom() - 38.0), 7.0 + 8.0 * on, 7.0), 3.5, c);
        }
        if self.page > 0 && text_button(ui, id("back"), rect(all.x + 28.0, all.bottom() - 56.0, 96.0, 36.0), tr("Geri", "Back"), None).click { self.page -= 1; }
        let last = self.page == 3;
        if text_button(ui, id("next"), rect(all.right() - 138.0, all.bottom() - 56.0, 110.0, 36.0), if last { tr("Başla", "Start") } else { tr("İleri", "Next") }, Some(accent())).click { if last { self.end(cx); } else { self.page += 1; } }
        Some(room.all())
    }
}
