// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
use zei_core::*;
use zei_gfx::{Glass, Shape, TextStyle};

use crate::{cx::{Cx, Room, View}, ui::Ui};

/// The words that explain what the pointer rests on.
pub struct Tip;

const SIDE: f32 = 20.0;
const STYLE: TextStyle = TextStyle::new(12.5, 520).lines(4);

impl Tip {
    pub fn area(cx: &Cx, screen: usize) -> Option<Rect> {
        let (text, at, _) = cx.tip.as_ref()?;
        let s = cx.screens.get(screen)?;
        let k = s.info.scale;
        let m = cx.gpu.measure(text, &STYLE, 320.0);
        let (w, h) = ((m.x.min(320.0) + 24.0 + SIDE * 2.0) * k, (m.y.min(72.0) + 12.0 + SIDE * 2.0) * k);
        let x = within(at.x - w / 2.0, s.info.area.x - SIDE * k + 6.0, s.info.area.right() - w + SIDE * k - 6.0);
        // Below its thing in the upper half of the screen, above it in the lower.
        let y = if at.y < s.info.area.cy() { at.y - (SIDE - 6.0) * k } else { at.y - h + (SIDE - 6.0) * k };
        Some(rect(x.round(), y.round(), w.ceil(), h.ceil()))
    }
}

impl View for Tip {
    fn draw(&mut self, ui: &mut Ui, cx: &mut Cx, room: Room) -> Option<Rect> {
        let (text, ..) = cx.tip.clone()?;
        let r = room.all().inset(SIDE);
        let dark = ui.dark;
        ui.glass(&Glass { shadow: 0.22, shadow_soft: 14.0, shadow_down: 4.0, ..Glass::panel(Shape::new(r, 13.0), dark) });
        let ink = ui.ink();
        ui.text(&text, rect(r.x + 12.0, r.y + 5.5, r.w - 22.0, r.h - 8.0), &STYLE.color(ink));
        None
    }
}
