//! Alt+Tab: every open window as a live picture, the one used last first.
use std::collections::HashMap;

use zei_core::{motion::Feel, *};
use zei_gfx::{Face, Glass, Shape, TextStyle, icon};
use zei_shell::{Screen, preview::Preview};

use crate::{cx::{Action, At, Cx, Panel, Room, View}, ui::{Ui, id}, widgets::*};

/// What the switcher is showing; lives outside the view because the keys move it.
#[derive(Default)]
pub struct Switch { pub list: Vec<isize>, pub chosen: usize, /** The pointer chooses only once it really moved. */ pub mouse: Option<Vec2> }

impl Switch {
    pub fn begin(cx: &Cx) -> Switch {
        let mut list = cx.windows.recent.clone();
        // Minimised windows stand at the end, as nothing of them can be seen now.
        list.sort_by_key(|h| cx.windows.get(*h).is_some_and(|w| w.minimized));
        Switch { list, chosen: 0, mouse: None }
    }
    pub fn step(&mut self, back: bool) {
        let n = self.list.len().max(1);
        self.chosen = if back { (self.chosen + n - 1) % n } else { (self.chosen + 1) % n };
    }
}

#[derive(Default)]
pub struct Switcher { live: HashMap<isize, Preview>, cells: Vec<Rect>, size: Vec2 }

const SIDE: f32 = 56.0;
const TITLE: f32 = 34.0;

impl Switcher {
    /// Rows of cards of one height, each as wide as its window's shape asks.
    fn arrange(&mut self, cx: &Cx, most: Vec2) {
        let shape = |h: &isize| {
            let r = zei_shell::windows::seen_rect(*h);
            if r.h > 40.0 && !cx.windows.get(*h).is_some_and(|w| w.minimized) { (r.w / r.h).clamp(0.7, 2.1) } else { 1.6 }
        };
        let shapes: Vec<f32> = cx.switch.list.iter().map(shape).collect();
        let (pad, gap) = (18.0, 14.0);
        let mut height = 176.0;
        loop {
            self.cells.clear();
            let mut rows: Vec<Vec<f32>> = vec![vec![]];
            for k in &shapes {
                let w = height * k;
                let used: f32 = rows.last().unwrap().iter().map(|w| w + gap).sum();
                if used > 0.0 && used + w > most.x - pad * 2.0 { rows.push(vec![]); }
                rows.last_mut().unwrap().push(w);
            }
            let wide = rows.iter().map(|r| r.iter().sum::<f32>() + gap * (r.len().max(1) - 1) as f32).fold(260.0, f32::max);
            let tall = rows.len() as f32 * (height + TITLE + gap) - gap + pad * 2.0;
            if tall > most.y && height > 60.0 { height *= 0.88; continue; }
            let mut y = pad;
            for r in &rows {
                let mut x = pad + (wide - r.iter().sum::<f32>() - gap * (r.len().max(1) - 1) as f32) / 2.0;
                for w in r { self.cells.push(rect(x, y, *w, height + TITLE)); x += w + gap; }
                y += height + TITLE + gap;
            }
            self.size = vec2(wide + pad * 2.0, tall);
            return;
        }
    }
}

impl View for Switcher {
    fn area(&mut self, cx: &mut Cx, screen: &Screen, _: At) -> Rect {
        let k = screen.scale;
        self.arrange(cx, vec2(screen.area.w / k * 0.86, screen.area.h / k * 0.84));
        self.live.clear();
        let (w, h) = ((self.size.x + SIDE * 2.0) * k, (self.size.y + SIDE * 2.0) * k);
        Rect::centered(screen.area.center(), w.round(), h.round())
    }

    fn draw(&mut self, ui: &mut Ui, cx: &mut Cx, room: Room) -> Option<Rect> {
        if self.cells.len() != cx.switch.list.len() { self.arrange(cx, vec2(room.w - SIDE * 2.0, room.h - SIDE * 2.0)); }
        let body = Rect::centered(room.all().center(), self.size.x, self.size.y);
        ui.zoom(body.center(), 0.96 + 0.04 * room.open);
        let g = panel_glass(ui, cx, body, 30.0);
        ui.glass(&g);
        self.live.retain(|h, _| cx.switch.list.contains(h));

        let list = cx.switch.list.clone();
        let mouse = ui.mouse();
        if ui.inside() && cx.switch.mouse.is_none() { cx.switch.mouse = Some(mouse); }
        let moved = cx.switch.mouse.is_some_and(|m| (m - mouse).length() > 4.0);

        // The frame glides to the chosen card.
        if let Some(c) = self.cells.get(cx.switch.chosen) {
            let r = c.offset(body.x, body.y).inset(-7.0);
            let f = Feel::new(0.17, 0.95);
            let r = rect(ui.spring(id("sw x"), r.x, f), ui.spring(id("sw y"), r.y, f), ui.spring(id("sw w"), r.w, f), ui.spring(id("sw h"), r.h, f));
            let c = ui.fill_soft().fade(1.7);
            ui.round(r, 18.0, c);
            let c = ui.ink().alpha(0.35);
            ui.round_line(r, 18.0, 1.0, c);
        }
        let mut gone = None;
        for (i, h) in list.iter().enumerate() {
            let Some(cell) = self.cells.get(i).map(|c| c.offset(body.x, body.y)) else { continue };
            let Some(w) = cx.windows.get(*h).cloned() else { gone = Some(*h); continue };
            let mut place = cell;
            let head = place.cut_top(TITLE);
            let t = ui.touch(id(("sw", h)), cell.inset(-6.0));
            if t.hot && moved { cx.switch.chosen = i; }
            if let Some(img) = cx.icon(&w.app) { ui.image(&img, rect(head.x + 2.0, head.y + 4.0, 24.0, 24.0), 1.0, 0.0); }
            let ink = ui.ink();
            ui.text(&w.title, rect(head.x + 32.0, head.y, head.w - 36.0 - if t.hot { 22.0 } else { 0.0 }, head.h), &TextStyle::new(12.5, 550).color(ink));

            let live = self.live.get_mut(h);
            if live.is_none() && let Some(p) = Preview::new(room.hwnd, *h) { self.live.insert(*h, p); }
            if let Some(p) = self.live.get_mut(h) && !w.minimized {
                ui.glass(&Glass::hole(Shape::new(place, 12.0)));
                p.place(ui.to_px(place), room.open);
            } else {
                let c = ui.fill_soft();
                ui.round(place, 12.0, c);
                if let Some(img) = cx.icon(&w.app) { ui.image(&img, Rect::centered(place.center(), 60.0, 60.0), 0.9, 0.0); }
            }
            let line = ui.line_soft();
            ui.round_line(place, 12.0, 1.0, line);
            if t.hot {
                let at = vec2(head.right() - 11.0, head.cy());
                if plain_button(ui, id(("sw x", h)), at, 14.0, icon::X, Face::IconBold).click { cx.act(Action::Close(*h)); gone = Some(*h); }
            }
            if t.click { cx.switch.chosen = i; cx.act(Action::Hide(Panel::Switcher)); cx.act(Action::Activate(*h)); }
            if t.middle { cx.act(Action::Close(*h)); gone = Some(*h); }
        }
        if let Some(h) = gone {
            cx.switch.list.retain(|x| *x != h);
            cx.switch.chosen = cx.switch.chosen.min(cx.switch.list.len().saturating_sub(1));
            if cx.switch.list.is_empty() { cx.act(Action::Hide(Panel::Switcher)); }
            ui.moving = true;
        }
        Some(room.all())
    }
}
