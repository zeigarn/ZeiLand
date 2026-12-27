// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! A picture that stays on the screen over everything: dragged about, sized with the wheel, closed with a double click.
use std::time::Instant;

use zei_core::{motion::Feel, *};
use zei_gfx::{Face, Glass, Image, Shape, icon};

use crate::{cx::{Action, Cx, Room, View}, ui::{Ui, id}, widgets::*};

pub const SIDE: f32 = 26.0;

pub struct Pin { image: Image, from: Option<(Vec2, Rect)>, clicked: Option<Instant> }
impl Pin { pub fn new(image: Image) -> Pin { Pin { image, from: None, clicked: None } } }

impl View for Pin {
    fn live(&self, _: &Cx) -> bool { false }

    fn draw(&mut self, ui: &mut Ui, cx: &mut Cx, room: Room) -> Option<Rect> {
        let r = room.all().inset(SIDE);
        let dark = ui.dark;
        // Only the shadow is taken from the glass.
        ui.glass(&Glass { tint: rgb(0x1A1A1F), blur: 0.0, thickness: 0.0, shadow: 0.4, shadow_soft: 20.0, shadow_down: 5.0, ..Glass::panel(Shape::new(r, 8.0), dark) });
        ui.image(&self.image, r, 1.0, 8.0);
        ui.round_line(r, 8.0, 1.0, CREAM.alpha(0.22));
        let t = ui.touch(id("pin"), r);
        let shut = id("pin x");
        if t.held {
            let p = crate::host::pointer();
            let (from, area) = *self.from.get_or_insert((p, room.area));
            let to = area.offset(p.x - from.x, p.y - from.y);
            if to != room.area { cx.act(Action::PlacePin(room.hwnd, Some(to))); }
        } else { self.from = None; }
        if t.wheel != 0.0 {
            let side = SIDE * room.scale;
            let now = room.area.inset(side);
            let k = (1.0 + t.wheel * 0.09).clamp((60.0 / now.w.min(now.h)).min(1.0), (8000.0 / now.w.max(now.h)).max(1.0));
            // The point under the pointer stays under it.
            let p = crate::host::pointer();
            let to = rect(p.x - (p.x - now.x) * k, p.y - (p.y - now.y) * k, now.w * k, now.h * k).inset(-side);
            cx.act(Action::PlacePin(room.hwnd, Some(rect(to.x.round(), to.y.round(), to.w.round(), to.h.round()))));
        }
        let near = ui.inside() && r.contains(ui.mouse());
        let on = ui.spring(id("pin near"), near as u8 as f32, Feel::SMOOTH).clamp(0.0, 1.0);
        if on > 0.02 {
            ui.save();
            ui.fade(on);
            if round_button(ui, shut, vec2(r.right() - 18.0, r.y + 18.0), 11.0, icon::X, Face::IconBold, Some(rgb(0x2A2A30))).click { cx.act(Action::PlacePin(room.hwnd, None)); }
            ui.restore();
        }
        if t.click {
            if self.clicked.is_some_and(|c| c.elapsed().as_millis() < 420) { cx.act(Action::PlacePin(room.hwnd, None)); }
            self.clicked = Some(Instant::now());
        }
        Some(room.all())
    }
}
