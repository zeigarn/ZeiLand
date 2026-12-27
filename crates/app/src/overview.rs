// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Every open window side by side, live, with the desktops above them. Typing narrows them down; what is not among the
//! windows is looked for everywhere.
use std::collections::HashMap;

use zei_core::{motion::Feel, *};
use zei_gfx::{Face, Glass, Shape, TextStyle, icon};
use zei_shell::{Screen, desktops::{self, Desktop}, preview::Preview, windows as wins};

use crate::{bar, cx::{Action, At, Cx, Panel, Room, View}, host::KeyPress, tr, ui::{Ui, id}, widgets::*};

const TITLE: f32 = 34.0;
const DESK: Vec2 = vec2(150.0, 84.0);

/// Puts pictures of these sizes into rows that fill the room best, none larger than itself. The order stays.
fn arrange(sizes: &[Vec2], room: Rect, gap: f32, below: f32) -> Vec<Rect> {
    let n = sizes.len();
    if n == 0 { return vec![]; }
    let total: f32 = sizes.iter().map(|s| s.x).sum();
    let mut best: (f32, Vec<std::ops::Range<usize>>) = (0.0, vec![]);
    for count in 1..=n.min(12) {
        // As even as the order allows: a row ends where its share of the whole width is reached.
        let (mut rows, mut from, mut run) = (vec![], 0, 0.0);
        for (i, s) in sizes.iter().enumerate() {
            run += s.x;
            let left = n - i - 1;
            let rows_left = count - rows.len() - 1;
            if rows_left > 0 && (run - s.x * 0.5 >= total * (rows.len() + 1) as f32 / count as f32 - s.x * 0.5 || left == rows_left) { rows.push(from..i + 1); from = i + 1; }
        }
        if from < n { rows.push(from..n); }
        let wide = rows.iter().map(|r| (room.w - gap * (r.len() - 1) as f32) / sizes[r.clone()].iter().map(|s| s.x).sum::<f32>()).fold(f32::MAX, f32::min);
        let tall: f32 = rows.iter().map(|r| sizes[r.clone()].iter().map(|s| s.y).fold(0.0, f32::max)).sum();
        let k = wide.min((room.h - (gap + below) * rows.len() as f32 + gap) / tall).min(0.9);
        if k > best.0 { best = (k, rows); }
    }
    let (k, rows) = best;
    if rows.is_empty() { return vec![Rect::centered(room.center(), 40.0, 30.0); n]; }
    let height = |r: &std::ops::Range<usize>| sizes[r.clone()].iter().map(|s| s.y).fold(0.0, f32::max) * k;
    let all: f32 = rows.iter().map(|r| height(r) + below + gap).sum::<f32>() - gap;
    let mut y = room.y + (room.h - all) / 2.0;
    let mut out = vec![];
    for r in &rows {
        let h = height(r);
        let w = sizes[r.clone()].iter().map(|s| s.x * k + gap).sum::<f32>() - gap;
        let mut x = room.x + (room.w - w) / 2.0;
        for s in &sizes[r.clone()] { out.push(rect(x, y + (h - s.y * k) / 2.0, s.x * k, s.y * k)); x += s.x * k + gap; }
        y += h + below + gap;
    }
    out
}

#[derive(Default)]
pub struct Overview {
    live: HashMap<isize, Preview>,
    /// Where each window stood when it began, in the window's pixels; None: it was minimised.
    from: HashMap<isize, Option<Rect>>,
    /// In the order they are shown, and the pictures' places.
    list: Vec<isize>, cells: Vec<Rect>,
    chosen: Option<isize>, moved: bool, mouse: Option<Vec2>,
    field: Field,
    desks: Vec<Desktop>, small: Vec<(usize, Preview, Rect)>,
}

impl Overview {
    fn fits(&self, cx: &Cx, h: isize) -> bool {
        let Some(w) = cx.windows.get(h) else { return false };
        if cx.overview_app.as_ref().is_some_and(|a| !a.eq_ignore_ascii_case(&w.app)) { return false; }
        let q = self.field.text();
        let q = q.trim();
        q.is_empty() || text::score(q, &w.title).or_else(|| text::score(q, &cx.app_name(&w.app))).is_some()
    }

    /// Which windows there are now, in an order close to how they stand on the screen, and where each goes.
    fn place(&mut self, cx: &Cx, room: Rect, screen: Rect) {
        let mut list: Vec<isize> = cx.windows.list.iter().map(|w| w.hwnd).filter(|h| self.fits(cx, *h)).collect();
        // What is minimised comes last; the others by where they are, so that the eye finds them again.
        let spot = |h: &isize| match self.from.get(h) { Some(Some(r)) => ((r.cy() / screen.h.max(1.0) * 2.0) as i32, r.cx() as i32), _ => (9, 0) };
        list.sort_by_key(spot);
        let sizes: Vec<Vec2> = list.iter().map(|h| {
            let k = wins::shape(*h);
            let r = self.from.get(h).copied().flatten().filter(|r| r.w > 40.0 && r.h > 40.0).unwrap_or(rect(0.0, 0.0, screen.w * 0.55, screen.w * 0.55 / k));
            // Small windows get a little more than their share, or nothing on them could be read.
            let share = (r.w * r.h / (screen.w * screen.h).max(1.0)).sqrt().clamp(0.05, 1.0);
            vec2(r.w, r.h) * lerp(1.9, 1.0, share)
        }).collect();
        self.cells = arrange(&sizes, room, 34.0, TITLE);
        self.list = list;
        if self.chosen.is_none_or(|c| !self.list.contains(&c)) { self.chosen = cx.windows.recent.iter().copied().find(|h| self.list.contains(h)); }
    }

    /// The nearest window in a direction.
    fn go(&mut self, dx: f32, dy: f32) {
        self.moved = true;
        let Some(i) = self.chosen.and_then(|c| self.list.iter().position(|h| *h == c)) else { self.chosen = self.list.first().copied(); return };
        let at = self.cells[i].center();
        let next = self.cells.iter().enumerate().filter_map(|(j, c)| {
            let d = c.center() - at;
            let (along, aside) = (d.x * dx + d.y * dy, (d.x * dy + d.y * dx).abs());
            (j != i && along > 8.0).then_some((along + aside * 2.2, j))
        }).min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, j)) = next { self.chosen = Some(self.list[j]); }
    }

    fn take(&mut self, cx: &mut Cx, h: isize) { cx.act(Action::Hide(Panel::Overview)); cx.act(Action::Activate(h)); }

    fn desk_name(d: &Desktop, i: usize) -> String { d.name.clone().unwrap_or_else(|| format!("{} {}", tr("Masaüstü", "Desktop"), i + 1)) }

    /// The desktops along the top, small, with what is on them.
    fn strip(&mut self, ui: &mut Ui, cx: &mut Cx, room: Room, open: f32) {
        let n = self.desks.len();
        let gap = 16.0;
        let all = n as f32 * (DESK.x + gap) + 56.0;
        let mut x = room.w / 2.0 - all / 2.0;
        let y = bar::HEIGHT + 14.0 - 60.0 * (1.0 - open);
        let now = self.desks.iter().position(|d| d.current).unwrap_or(0);
        let wall = cx.screens.get(room.screen).and_then(|s| s.small.clone());
        let mut spots = vec![];
        let mut go = None;
        for (i, d) in self.desks.iter().enumerate() {
            let r = rect(x, y, DESK.x, DESK.y);
            x += DESK.x + gap;
            let key = id(("desk", i));
            let t = ui.touch(key, r);
            let hot = ui.glow_of(key, t.hot);
            let r = r.scaled(1.0 + 0.03 * hot);
            match &wall { Some(w) => ui.image_cover(w, r, 1.0, 9.0), None => ui.round(r, 9.0, CREAM.alpha(0.14)) }
            spots.push(r);
            let c = if i == now { CREAM.alpha(0.95) } else { CREAM.alpha(0.22 + 0.4 * hot) };
            ui.round_line(r.inset(if i == now { -2.5 } else { 0.0 }), if i == now { 11.0 } else { 9.0 }, if i == now { 2.0 } else { 1.0 }, c);
            ui.text(&Self::desk_name(d, i), rect(r.x - 6.0, r.bottom() + 6.0, r.w + 12.0, 18.0), &TextStyle::new(12.0, if i == now { 650 } else { 520 }).color(CREAM.alpha(if i == now { 1.0 } else { 0.75 })).center());
            if i == now && n > 1 && t.hot || i == now && n > 1 && ui.s.hot == Some(id("desk close")) {
                let at = vec2(r.right() - 4.0, r.y + 4.0);
                if round_button(ui, id("desk close"), at, 10.0, icon::X, Face::IconBold, Some(rgb(0x3A2E58))).click { go = Some(None); }
            }
            if t.click && go.is_none() { go = Some(Some(i as i32 - now as i32)); }
        }
        let plus = rect(x, y + DESK.y / 2.0 - 20.0, 40.0, 40.0);
        if round_button(ui, id("desk add"), plus.center(), 20.0, icon::PLUS, Face::IconBold, Some(CREAM.alpha(0.18))).click {
            cx.act(Action::Hide(Panel::Overview));
            if !crate::host::on_stage() { cx.act(Action::Do(Box::new(|_| desktops::add()))); }
        }
        match go {
            Some(None) => { cx.act(Action::Hide(Panel::Overview)); if !crate::host::on_stage() { cx.act(Action::Do(Box::new(|_| desktops::close()))); } }
            Some(Some(by)) => { cx.act(Action::Hide(Panel::Overview)); if by != 0 && !crate::host::on_stage() { cx.act(Action::Do(Box::new(move |_| desktops::step(by)))); } }
            None => {}
        }
        for (i, p, at) in &mut self.small {
            let Some(r) = spots.get(*i) else { continue };
            let to = rect(r.x + at.x * r.w, r.y + at.y * r.h, at.w * r.w, at.h * r.h).intersect(r);
            if to.w < 3.0 || to.h < 3.0 { continue; }
            ui.glass(&Glass::hole(Shape::new(to, 3.0)));
            p.place(ui.to_px(to), open.clamp(0.0, 1.0));
        }
    }
}

impl View for Overview {
    fn live(&self, _: &Cx) -> bool { false }

    fn area(&mut self, cx: &mut Cx, screen: &Screen, _: At) -> Rect {
        let a = screen.area;
        self.live.clear();
        self.from = cx.windows.list.iter().map(|w| (w.hwnd, (!w.minimized).then(|| wins::seen_rect(w.hwnd).offset(-a.x, -a.y)).filter(|r| r.w > 40.0 && r.h > 40.0))).collect();
        self.desks = if crate::host::on_stage() { crate::script::pretend_desktops() } else { desktops::all() };
        self.small.clear();
        a
    }

    fn opened(&mut self, cx: &mut Cx) {
        self.field = Field::default();
        (self.chosen, self.moved, self.mouse) = (None, false, None);
        self.list.clear();
        // The window to go to is the one behind the one in front.
        self.chosen = cx.windows.recent.iter().copied().filter(|h| self.fits(cx, *h)).nth(1);
    }

    fn typed(&mut self, c: char, _: &mut Cx) { self.field.typed(c); }

    fn key(&mut self, k: KeyPress, cx: &mut Cx) -> bool {
        match k.code {
            0x1B if !self.field.is_empty() => self.field.set(""),
            0x25 if self.field.is_empty() || self.moved => self.go(-1.0, 0.0),
            0x27 if self.field.is_empty() || self.moved => self.go(1.0, 0.0),
            0x26 => self.go(0.0, -1.0),
            0x28 => self.go(0.0, 1.0),
            0x09 => if let Some(i) = self.chosen.and_then(|c| self.list.iter().position(|h| *h == c)) { let n = self.list.len(); self.chosen = Some(self.list[if k.shift { (i + n - 1) % n } else { (i + 1) % n }]); self.moved = true; },
            0x0D => match self.chosen.filter(|_| !self.list.is_empty()) {
                Some(h) => self.take(cx, h),
                None => { cx.search_for = Some(self.field.text()); let at = cx.middle_of(cx.screen_in_use()); cx.act(Action::Show(Panel::Launcher, at)); }
            },
            0x2E if self.field.is_empty() => if let Some(h) = self.chosen { cx.act(Action::Close(h)); },
            _ => { let used = self.field.key(k); return used; }
        }
        true
    }

    fn draw(&mut self, ui: &mut Ui, cx: &mut Cx, room: Room) -> Option<Rect> {
        let open = room.open;
        let fade = open.clamp(0.0, 1.0);
        let whole = room.all();
        let back = ui.back(id("overview"), whole);
        ui.glass(&Glass { rim: 0.0, thickness: 0.0, shadow: 0.0, inner: 0.0, blur: 4.6, brightness: 0.82, tint: rgb(0x0C0624).alpha(0.46), ..Glass::panel(Shape { rect: whole.inset(-60.0), radius: 1.0, exponent: 2.0 }, true) });

        let dock = cx.settings.dock_size * 1.34 + 24.0;
        let typing = !self.field.is_empty();
        let head = bar::HEIGHT + DESK.y + 58.0 + if typing { 54.0 } else { 0.0 };
        self.place(cx, rect(56.0, head, whole.w - 112.0, whole.h - head - dock - 16.0), room.area.times(1.0 / room.scale));

        // Registered from the bottom up, so that they overlap as the windows do.
        if self.live.is_empty() && !crate::host::on_stage() {
            for h in cx.windows.recent.iter().rev() { if self.from.contains_key(h) && let Some(p) = Preview::new(room.hwnd, *h) { self.live.insert(*h, p); } }
            let screen = room.area;
            for (i, d) in self.desks.iter().enumerate() {
                for h in d.windows.iter().take(10).rev() {
                    let r = wins::seen_rect(*h);
                    let at = rect((r.x - screen.x) / screen.w, (r.y - screen.y) / screen.h, r.w / screen.w, r.h / screen.h);
                    if at.x < 1.0 && at.y < 1.0 && at.right() > 0.0 && at.bottom() > 0.0 && let Some(p) = Preview::new(room.hwnd, *h) { self.small.push((i, p, at)); }
                }
            }
        }
        self.live.retain(|h, _| cx.windows.get(*h).is_some());

        let mouse = ui.mouse();
        if ui.inside() && self.mouse.is_none() { self.mouse = Some(mouse); }
        if self.mouse.is_some_and(|m| (m - mouse).length() > 4.0) { self.mouse = Some(mouse); self.moved = false; }
        let points = !self.moved && ui.inside();

        for h in self.live.keys().copied().collect::<Vec<_>>() { if !self.list.contains(&h) { if let Some(p) = self.live.get_mut(&h) { p.place(Rect::ZERO, 0.0); } } }
        let mut taken = None;
        let order: Vec<isize> = cx.windows.recent.iter().rev().copied().filter(|h| self.list.contains(h)).collect();
        for h in order {
            let Some(cell) = self.list.iter().position(|x| *x == h).and_then(|i| self.cells.get(i)).copied() else { continue };
            let Some(w) = cx.windows.get(h).cloned() else { continue };
            let f = Feel::new(0.32, 0.95);
            let at = rect(ui.spring(id(("ox", h)), cell.x, f), ui.spring(id(("oy", h)), cell.y, f), ui.spring(id(("ow", h)), cell.w, f), ui.spring(id(("oh", h)), cell.h, f));
            let from = self.from.get(&h).copied().flatten().map(|r| r.times(1.0 / room.scale));
            let shown = match from { Some(r) => r.lerp(&at, open), None => at.scaled(0.8 + 0.2 * open) };
            let key = id(("ov", h));
            let t = ui.touch(key, rect(cell.x - 10.0, cell.y - 10.0, cell.w + 20.0, cell.h + 10.0 + TITLE));
            if t.hot && points { self.chosen = Some(h); }
            let on = ui.glow_of(key, self.chosen == Some(h) && (t.hot || self.moved || typing));
            let press = ui.spring(key ^ 1, t.held as u8 as f32, Feel::QUICK);
            let shown = shown.scaled(1.0 + 0.012 * on - 0.02 * press);
            let radius = lerp(8.0, 12.0, fade);
            let live = self.live.get_mut(&h).filter(|p| p.size().is_some());
            match live {
                Some(p) => {
                    ui.save();
                    ui.unfaded(); // the pictures are there from the first moment on
                    ui.glass(&Glass::hole(Shape::new(shown, radius)));
                    ui.restore();
                    p.place(ui.to_px(shown), if from.is_some() { 1.0 } else { fade });
                }
                None => {
                    ui.round(shown, radius, rgb(0x241A3C).alpha(0.9));
                    if let Some(img) = cx.icon(&w.app) { ui.image(&img, Rect::centered(shown.center(), 64.0, 64.0), 1.0, 0.0); }
                }
            }
            ui.round_line(shown, radius, 1.0, CREAM.alpha(0.16));
            if on > 0.01 { ui.round_line(shown.inset(-5.0), radius + 5.0, 2.5, CREAM.alpha(0.9 * on)); }

            // Its name under it, no wider than it has room for.
            let st = TextStyle::new(13.0, 580).color(CREAM.alpha(0.94));
            let most = (cell.w.max(130.0) - 34.0).max(60.0);
            let tw = ui.measure(&w.title, &st).x.min(most);
            let left = shown.cx() - (tw + 28.0) / 2.0;
            let line = rect(left, at.bottom() + 7.0, tw + 28.0, 24.0);
            if let Some(img) = cx.icon(&w.app) { ui.image(&img, rect(line.x, line.y + 2.0, 20.0, 20.0), 1.0, 0.0); }
            ui.text(&w.title, rect(line.x + 27.0, line.y, tw + 2.0, line.h), &st);

            let shut = id(("ov x", h));
            if (t.hot || ui.s.hot == Some(shut)) && open > 0.9 {
                let r = round_button(ui, shut, vec2(shown.right() - 3.0, shown.y + 3.0), 13.0, icon::X, Face::IconBold, Some(rgb(0x3A2E58)));
                if r.click { cx.act(Action::Close(h)); continue; }
            }
            if t.click { taken = Some(h); }
            if t.middle { cx.act(Action::Close(h)); }
        }
        if let Some(h) = taken { self.take(cx, h); } else if back.click { cx.act(Action::Hide(Panel::Overview)); }

        self.strip(ui, cx, room, open);

        if typing {
            let r = Rect::centered(vec2(whole.w / 2.0, bar::HEIGHT + DESK.y + 66.0), 380.0, 40.0);
            let g = tile_glass(ui, cx, r, 20.0);
            ui.glass(&g);
            let (soft, ink) = (ui.soft(), ui.ink());
            ui.icon(icon::MAGNIFYING_GLASS, vec2(r.x + 22.0, r.cy()), 16.0, soft, Face::IconBold);
            self.field.draw(ui, cx, id("ov field"), rect(r.x + 42.0, r.y, r.w - 60.0, r.h), &TextStyle::new(15.0, 520).color(ink), "", true);
        }
        if self.list.is_empty() {
            let text = if typing { tr("Böyle bir pencere yok. Enter her yerde arar.", "No such window. Enter searches everywhere.") } else { tr("Açık pencere yok", "No open windows") };
            ui.text(text, rect(0.0, whole.h * 0.45, whole.w, 40.0), &TextStyle::new(18.0, 560).color(CREAM.alpha(0.8)).center());
        }
        Some(whole)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_never_overlap_and_stay_inside() {
        let room = rect(50.0, 180.0, 2460.0, 1100.0);
        for n in 1..40usize {
            let sizes: Vec<Vec2> = (0..n).map(|i| vec2(500.0 + (i * 397 % 1900) as f32, 380.0 + (i * 211 % 1000) as f32)).collect();
            let cells = arrange(&sizes, room, 34.0, TITLE);
            assert_eq!(cells.len(), n);
            for (i, a) in cells.iter().enumerate() {
                assert!(a.w > 20.0 && a.x >= room.x - 1.0 && a.right() <= room.right() + 1.0 && a.y >= room.y - 1.0 && a.bottom() + TITLE <= room.bottom() + 1.0, "{n} {a:?}");
                assert!((a.w / a.h - sizes[i].x / sizes[i].y).abs() < 0.01);
                for b in &cells[i + 1..] { assert!(!a.intersects(b), "{n}: {a:?} {b:?}"); }
            }
        }
        assert!(arrange(&[], room, 34.0, TITLE).is_empty());
        // One window alone does not grow beyond itself.
        assert!(arrange(&[vec2(800.0, 600.0)], room, 34.0, TITLE)[0].w <= 800.0);
    }
}
