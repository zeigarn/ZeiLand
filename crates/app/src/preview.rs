// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The windows of a program, live, over its icon in the dock.
use std::collections::HashMap;

use zei_audio::PlayerCommand;
use zei_core::*;
use zei_gfx::{Face, Glass, Shape, TextStyle, icon};
use zei_shell::{Screen, preview::Preview};

use crate::{cx::{Action, At, Cx, Panel, Room, View}, ui::{Ui, id}, widgets::*};

#[derive(Default)]
pub struct PreviewView { app: String, live: HashMap<isize, Preview>, cells: Vec<(isize, Rect)>, size: Vec2, player: Option<u32> }

const SIDE: f32 = 44.0;
const HEAD: f32 = 32.0;
/// The keys of a player.
const MEDIA: f32 = 40.0;

impl View for PreviewView {
    fn area(&mut self, cx: &mut Cx, screen: &Screen, at: At) -> Rect {
        let Some((app, _)) = cx.preview.clone() else { return Rect::ZERO };
        self.live.retain(|h, _| cx.windows.get(*h).is_some_and(|w| w.app == app));
        let k = screen.scale;
        let most = screen.area.w / k * 0.8;
        let windows: Vec<isize> = cx.windows.of(&app).map(|w| w.hwnd).collect();
        let n = windows.len().max(1) as f32;
        let (pad, gap) = (12.0, 10.0);
        // One row as long as the pictures can still be told apart, then several.
        let height = (150.0f32).min((most / n - gap) / 1.6).max(88.0);
        let (mut x, mut y, mut wide) = (pad, pad, 0.0f32);
        self.cells.clear();
        for h in windows {
            let shape = zei_shell::windows::shape(h).clamp(0.8, 1.9);
            let w = (height * shape).max(150.0);
            if x > pad && x + w > most { x = pad; y += HEAD + height + gap; }
            self.cells.push((h, rect(x, y, w, HEAD + height)));
            x += w + gap;
            wide = wide.max(x);
        }
        // Whether the program plays something, so that it can be stopped from here.
        self.player = cx.services.players.iter().find(|p| p.has_media() && cx.windows.of(&app).any(|w| p.app.eq_ignore_ascii_case(&w.app) || zei_audio::is_app(&p.app, w.pid))).map(|p| p.id);
        self.app = app;
        self.size = vec2(wide - gap + pad, y + HEAD + height + pad + if self.player.is_some() { MEDIA } else { 0.0 });
        let (w, h) = ((self.size.x + SIDE * 2.0) * k, (self.size.y + SIDE * 2.0) * k);
        let left = within(at.x - w / 2.0, screen.area.x - (SIDE - 8.0) * k, screen.area.right() - w + (SIDE - 8.0) * k);
        rect(left.round(), (at.y - h + (SIDE - 8.0) * k).round(), w.round(), h.round())
    }

    fn draw(&mut self, ui: &mut Ui, cx: &mut Cx, room: Room) -> Option<Rect> {
        let body = room.all().inset(SIDE);
        cx.preview_held = ui.inside();
        ui.zoom(vec2(body.cx(), body.bottom()), 0.94 + 0.06 * room.open);
        // Its shadow lies over the icons of the dock, which are clicked through it.
        cx.touch = Some(body.inset(-2.0));
        let g = panel_glass(ui, cx, body, 22.0);
        ui.glass(&g);
        // One was closed: the others move together, and after the last there is nothing to show.
        let left = self.cells.iter().filter(|c| cx.windows.get(c.0).is_some()).count();
        if left < self.cells.len() { match cx.preview.clone().filter(|_| left > 0) { Some((_, at)) => cx.act(Action::Show(Panel::Preview, at)), None => cx.act(Action::Hide(Panel::Preview)) } }
        for (h, cell) in self.cells.clone() {
            let Some(w) = cx.windows.get(h).cloned() else { continue };
            let mut place = cell.offset(body.x, body.y);
            let whole = place.inset(-5.0);
            let head = place.cut_top(HEAD);
            let t = row(ui, id(("pv", h)), whole, h == cx.windows.active);
            let ink = ui.ink();
            ui.text(&w.title, rect(head.x + 4.0, head.y, head.w - 34.0, head.h - 4.0), &TextStyle::new(12.5, 550).color(ink));
            if plain_button(ui, id(("pv x", h)), vec2(head.right() - 11.0, head.cy() - 2.0), 14.0, icon::X, Face::IconBold).click { cx.act(Action::Close(h)); }
            if !self.live.contains_key(&h) && let Some(p) = Preview::new(room.hwnd, h) { self.live.insert(h, p); }
            // A shape inside the card that is the window's own, so nothing is stretched.
            let fit = self.live.get(&h).and_then(|p| p.size()).map_or(place, |s| {
                let k = (place.w / s.x).min(place.h / s.y);
                Rect::centered(place.center(), s.x * k, s.y * k)
            });
            // Windows keeps the picture of a minimised window too.
            if self.live.get(&h).is_none_or(|p| p.size().is_none()) {
                let c = ui.fill_soft();
                ui.round(place, 10.0, c);
                if let Some(img) = cx.icon(&w.app) { ui.image(&img, Rect::centered(place.center(), 52.0, 52.0), 0.9, 0.0); }
            } else if let Some(p) = self.live.get_mut(&h) {
                ui.glass(&Glass::hole(Shape::new(fit, 9.0)));
                p.place(ui.to_px(fit), room.open);
            }
            // Taken out of the card, the window itself comes along.
            if t.held && t.drag.is_some_and(|d| d.x.hypot(d.y) > 26.0) { cx.act(Action::Hide(Panel::Preview)); cx.act(Action::Carry(h)); return None; }
            if t.click { cx.act(Action::Hide(Panel::Preview)); cx.act(Action::Activate(h)); }
            if t.middle { cx.act(Action::Close(h)); }
        }
        if let Some(p) = self.player.and_then(|id| cx.services.players.iter().find(|p| p.id == id)).cloned() {
            let line = rect(body.x + 16.0, body.bottom() - MEDIA - 4.0, body.w - 32.0, MEDIA);
            let (ink, soft) = (ui.ink(), ui.soft());
            let keys = [(icon::SKIP_BACK, 15.0, PlayerCommand::Previous, p.can_previous), (if p.playing { icon::PAUSE } else { icon::PLAY }, 19.0, PlayerCommand::PlayPause, true), (icon::SKIP_FORWARD, 15.0, PlayerCommand::Next, p.can_next)];
            // In a narrow card the keys stand alone.
            let alone = line.w < 230.0;
            let mid = if alone { line.cx() } else { line.right() - 48.0 };
            if !alone {
                let r = rect(line.x, line.y, line.w - 104.0, line.h);
                if p.artist.is_empty() { ui.text(&p.title, r, &TextStyle::new(12.0, 580).color(ink)); }
                else {
                    ui.text(&p.title, rect(r.x, r.cy() - 16.0, r.w, 16.0), &TextStyle::new(12.0, 600).color(ink));
                    ui.text(&p.artist, rect(r.x, r.cy(), r.w, 15.0), &TextStyle::new(11.0, 480).color(soft));
                }
            }
            for (i, (glyph, size, command, can)) in keys.into_iter().enumerate() {
                ui.save();
                if !can { ui.fade(0.35); }
                if plain_button(ui, id(("pv media", i)), vec2(mid + (i as f32 - 1.0) * 34.0, line.cy()), size, glyph, Face::IconFill).click && can { cx.services.play_on(p.id, command); }
                ui.restore();
            }
        }
        Some(rect(body.x - 20.0, body.y - 20.0, body.w + 40.0, body.h + 20.0 + SIDE))
    }
}
