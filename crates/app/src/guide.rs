// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! What the keys do, all on one sheet, while the Windows key is held down.
use zei_core::*;
use zei_gfx::TextStyle;
use zei_shell::Screen;

use crate::{combos, cx::{Action, At, Cx, Panel, Room, View}, tr, ui::{Ui, id}, widgets::*};

const SIDE: f32 = 60.0;
const COLUMN: f32 = 340.0;
const LINE: f32 = 32.0;

#[derive(Default)]
pub struct Guide {
    size: Vec2,
    groups: Vec<Vec<(String, &'static str)>>,
    /// Whether the key was down when it came: then it goes with the key, even if nobody tells of its release.
    held: Option<bool>,
}

impl View for Guide {
    fn area(&mut self, cx: &mut Cx, screen: &Screen, _: At) -> Rect {
        self.groups = (0..3).map(|g| {
            let mut all: Vec<(String, &'static str)> = combos::ALL.iter().filter(|e| e.group == g).filter_map(|e| Some((combos::shown(&combos::of(cx, e.id)?.name()), e.name()))).collect();
            if g == 0 && cx.settings.take_win_key { all.insert(0, ("Win".into(), tr("Arama ve uygulamalar", "Search and apps"))); }
            if g == 1 && cx.settings.take_win_key && cx.settings.double_win { all.insert(0, ("Win, Win".into(), tr("Bütün pencereler", "All windows"))); }
            if g == 1 && cx.settings.take_win_numbers { all.push(("Win+1…9".into(), tr("Dock'taki uygulama", "App in the dock"))); }
            if g == 2 && !cx.settings.mic_mute_hotkey.is_empty() { all.push((cx.settings.mic_mute_hotkey.clone(), tr("Mikrofonu aç / kapat", "Microphone on / off"))); }
            all.extend(combos::windows_own().into_iter().filter(|w| w.2 == g).map(|w| (w.0.to_owned(), w.1)));
            all
        }).collect();
        let k = screen.scale;
        let tall = self.groups.iter().map(Vec::len).max().unwrap_or(0) as f32 * LINE + 92.0;
        self.size = vec2(COLUMN * 3.0 + 48.0 + SIDE * 2.0, tall + SIDE * 2.0);
        // On a small screen it is drawn smaller, so that nothing of it lies beyond the edge.
        let k = k * (screen.area.w / k / (self.size.x - SIDE * 2.0 + 24.0)).min(screen.area.h / k / (tall + 24.0)).min(1.0);
        Rect::centered(screen.area.center(), (self.size.x * k).round(), (self.size.y * k).round())
    }

    fn draw(&mut self, ui: &mut Ui, cx: &mut Cx, room: Room) -> Option<Rect> {
        ui.zoom(Vec2::ZERO, room.w / self.size.x);
        let all = rect(0.0, 0.0, self.size.x, self.size.y).inset(SIDE);
        ui.zoom(all.center(), 0.95 + 0.05 * room.open);
        if *self.held.get_or_insert_with(zei_shell::keys::win_down) {
            if zei_shell::keys::win_down() { cx.redraw_in(200); } else { cx.act(Action::Hide(Panel::Guide)); }
        }
        let g = panel_glass(ui, cx, all, 30.0);
        ui.glass(&g);
        if ui.back(id("guide"), all).click { cx.act(Action::Hide(Panel::Guide)); }
        let (ink, soft) = (ui.ink(), ui.soft());
        for (i, list) in self.groups.iter().enumerate() {
            let x = all.x + 24.0 + i as f32 * COLUMN;
            ui.text(combos::group(i), rect(x + 14.0, all.y + 20.0, COLUMN, 26.0), &TextStyle::new(17.0, 700).own().color(ink));
            for (j, (keys, name)) in list.iter().enumerate() {
                let r = rect(x, all.y + 58.0 + j as f32 * LINE, COLUMN - 12.0, LINE);
                // Each key on a cap of its own.
                let mut right = r.right() - 8.0;
                for cap in keys.split('+').rev().filter(|c| !c.is_empty()) {
                    let st = TextStyle::new(12.0, 620).color(soft).center();
                    let w = (ui.measure(cap, &st).x + 14.0).max(24.0);
                    let c = rect(right - w, r.cy() - 11.0, w, 22.0);
                    let back = ui.fill_soft();
                    ui.round(c, 6.0, back);
                    ui.text(cap, c, &st);
                    right -= w + 4.0;
                }
                ui.text(name, rect(r.x + 14.0, r.y, right - r.x - 20.0, r.h), &TextStyle::new(13.5, 500).color(ink));
            }
        }
        ui.text(tr("ZeiLand ayarlarında, Tuşlar ve köşeler sayfasında değişir", "Change them in the ZeiLand settings, under Keys and corners"), rect(all.x, all.bottom() - 32.0, all.w, 20.0), &TextStyle::new(11.5, 480).color(soft).center());
        Some(room.all())
    }
}
