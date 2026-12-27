// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The place a dragged window would fill if it were let go now: a pale sheet that slides from one place to the next.
use zei_core::{motion::Feel, *};

use crate::{cx::{Action, Cx, Room, View}, ui::{Ui, id}, widgets::*};

#[derive(Default)]
pub struct Offer { last: Option<Rect> }

impl View for Offer {
    fn live(&self, _: &Cx) -> bool { false }

    fn draw(&mut self, ui: &mut Ui, cx: &mut Cx, room: Room) -> Option<Rect> {
        let now = cx.offered.map(|z| rect((z.x - room.area.x) / room.scale, (z.y - room.area.y) / room.scale, z.w / room.scale, z.h / room.scale).inset(6.0));
        // The first one grows out of the pointer's side of the place, the next ones from where the last stood.
        let fresh = self.last.is_none();
        if let Some(r) = now { self.last = Some(r); }
        let to = self.last?;
        let on = ui.spring_from(id("offer"), 0.0, now.is_some() as u8 as f32, Feel::new(0.22, 1.0));
        if now.is_none() && on < 0.01 { self.last = None; cx.act(Action::EndOffer); return Some(room.all()); }
        let small = if fresh { to.inset(to.w.min(to.h) * 0.12) } else { to };
        let feel = Feel::new(0.26, 0.92);
        let mut side = |name: &str, from: f32, to: f32| ui.spring_from(id(("offer", name)), from, to, feel);
        let (x, y, w, h) = (side("x", small.x, to.x), side("y", small.y, to.y), side("w", small.w, to.w), side("h", small.h, to.h));
        let r = rect(x, y, w.max(4.0), h.max(4.0));
        let on = on.clamp(0.0, 1.0);
        ui.round(r, 16.0, accent().mix(CREAM, 0.25).alpha(0.22 * on));
        ui.round_line(r, 16.0, 1.5, CREAM.alpha(0.55 * on));
        Some(room.all())
    }
}
