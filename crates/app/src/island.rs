// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The island: a drop of dark glass in the middle of the top edge that changes shape with what is happening.
use std::{collections::VecDeque, rc::Rc, sync::Arc, time::{Duration, Instant}};

use zei_audio::{LevelMeter, Player, PlayerCommand};
use zei_core::{Color, Pixels, Rect, Vec2, lerp, motion::Feel, rect, rgb, vec2, CREAM, MIST, settings::ShortcutKind};
use zei_gfx::{Face as Letters, Glass, Image, Shape, TextStyle, icon};
use zei_machine::assistant;

use crate::{bar, control::Page, cx::{Action, Cx, Panel, Room, View}, menu::Menu, services::{self as sv, span}, time, tr, ui::{Touch, Ui, id}, widgets::*};

pub const WIDE: f32 = 860.0;
pub const TALL: f32 = 420.0;

/// What stands at the front of a notice.
#[derive(Clone)]
pub enum Face { Glyph(char, Color), App(String), File(String), Picture(Arc<Pixels>, String), Battery(u8, bool) }

type Run = Rc<dyn Fn(&mut Cx)>;

/// Something that just happened, shown for a moment.
#[derive(Clone)]
pub struct Notice {
    /// One of the same kind takes the place of the last without a new entrance.
    pub kind: &'static str,
    pub face: Face, pub title: String, pub sub: String,
    pub level: Option<f32>, pub battery: Option<(u8, bool)>,
    pub buttons: Vec<(String, Run)>,
    pub seconds: f32, pub long: bool,
    /// Lines of the title.
    pub lines: u8,
    /// Its sign breathes: something is going on (listening, thinking).
    pub alive: bool,
    /// A file that can be dragged out of it.
    pub file: Option<std::path::PathBuf>,
}

impl Notice {
    pub fn short(kind: &'static str, face: Face, title: impl Into<String>) -> Notice {
        Notice { kind, face, title: title.into(), sub: String::new(), level: None, battery: None, buttons: vec![], seconds: 1.8, long: false, lines: 1, alive: false, file: None }
    }
    pub fn long(kind: &'static str, face: Face, title: impl Into<String>) -> Notice { Notice { long: true, seconds: 3.5, ..Notice::short(kind, face, title) } }
    pub fn sub(self, s: impl Into<String>) -> Notice { Notice { sub: s.into(), ..self } }
    pub fn file(self, f: impl Into<std::path::PathBuf>) -> Notice { Notice { file: Some(f.into()), ..self } }
    pub fn seconds(self, seconds: f32) -> Notice { Notice { seconds, ..self } }
    pub fn button(mut self, text: impl Into<String>, run: impl Fn(&mut Cx) + 'static) -> Notice { self.buttons.push((text.into(), Rc::new(run))); self }
}

/// What the island has been told.
#[derive(Default)]
pub struct Live {
    pub notice: Option<Notice>, until: Option<Instant>,
    /// What ZEI heard last: shown again under an error, where a misheard word often explains it.
    heard: Option<(String, Instant)>,
    pub freed: Option<(String, u64, Instant)>,
    /// The big view is open now; updates and the always-on display wait for it to close.
    pub open: bool,
    /// What must not be missed and has to wait its turn.
    waiting: VecDeque<Notice>,
}

impl Live {
    pub fn tell(&mut self, n: Notice) {
        let kept = |k: &str| k == "ring" || k == "event";
        match self.notice.take() {
            // "Time's up" is not talked over by a volume key; another reminder comes after it.
            Some(old) if old.kind == "ring" => { self.notice = Some(old); if kept(n.kind) { self.waiting.push_back(n); } return; }
            Some(old) if old.kind == "event" && kept(n.kind) => { self.notice = Some(old); self.waiting.push_back(n); return; }
            // The volume may be seen in between; then the reminder goes on.
            Some(old) if old.kind == "event" => { let left = self.until.map_or(0.0, |t| t.saturating_duration_since(Instant::now()).as_secs_f32()); if left > 1.0 { self.waiting.push_front(old.seconds(left)); } }
            _ => {}
        }
        self.until = Some(Instant::now() + Duration::from_secs_f32(n.seconds.clamp(0.0, 1e5)));
        self.notice = Some(n);
    }
    pub fn end(&mut self, kind: &str) { if self.notice.as_ref().is_some_and(|n| n.kind == kind) { self.next(); } }
    /// The one on show is done with: on to the next, if there is one.
    pub fn next(&mut self) { self.notice = None; self.until = None; if let Some(n) = self.waiting.pop_front() { self.tell(n); } }
    pub fn freed(&mut self, title: String, bytes: u64) { self.freed = Some((title, bytes, Instant::now())); }
}

/// Messages of the assistant.
pub fn zei(cx: &mut Cx, e: assistant::Event) {
    let m = match e { assistant::Event::Connected(false) => return cx.island.end("zei"), assistant::Event::Connected(true) => return, assistant::Event::Message(m) => m };
    let text = m.text.as_deref().map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned);
    let recent = |cx: &Cx| cx.island.heard.as_ref().filter(|h| h.1.elapsed().as_secs() < 20).map(|h| format!("“{}”", h.0)).unwrap_or_default();
    let seconds = |otherwise: f32| m.seconds.map_or(otherwise, |s| s as f32);
    let say = |glyph, c, title: String| Notice { lines: (title.chars().count().div_ceil(46)).clamp(1, 3) as u8, ..Notice::long("zei", Face::Glyph(glyph, c), title) };
    let n = match (m.what.as_str(), text) {
        ("assistant", _) => match m.state.as_deref() {
            Some("listening") => Notice { alive: true, seconds: 10.0, ..Notice::short("zei", Face::Glyph(icon::MICROPHONE, CREAM), tr("Dinliyorum…", "Listening…")) },
            Some("thinking") => Notice { alive: true, seconds: 12.0, sub: recent(cx), ..Notice::long("zei", Face::Glyph(icon::SPARKLE, ORANGE), tr("Düşünüyorum…", "Thinking…")) },
            _ => { if cx.island.notice.as_ref().is_some_and(|n| n.kind == "zei" && n.alive) { cx.island.end("zei"); } return; }
        },
        ("heard", Some(t)) => { cx.island.heard = Some((t.clone(), Instant::now())); say(icon::MICROPHONE, CREAM, format!("“{t}”")).seconds(5.0) }
        ("reply", Some(t)) => match m.kind.as_deref() {
            Some("error") => { let r = recent(cx); say(icon::WARNING_CIRCLE, RED, t).sub(r) }
            Some("info") => say(icon::INFO, CREAM, t), _ => say(icon::CHECK_CIRCLE, GREEN, t),
        }.seconds(seconds(3.0)),
        ("confirm", Some(t)) => say(icon::QUESTION, ORANGE, t).sub(tr("“Evet” de ya da tıkla", "Say “yes” or click")).seconds(seconds(12.0))
            .button(tr("Evet", "Yes"), |cx| { cx.services.answer_zei(assistant::Reply::Confirm); cx.island.end("zei"); }).button(tr("Vazgeç", "Cancel"), |cx| { cx.services.answer_zei(assistant::Reply::Cancel); cx.island.end("zei"); }),
        ("step", Some(t)) => Notice { alive: true, ..say(icon::SPARKLE, ORANGE, m.number.map_or(t.clone(), |n| format!("{n}. {t}"))).sub(m.detail.clone().unwrap_or_default()).seconds(15.0) },
        ("ask", Some(t)) => {
            let mut n = say(icon::QUESTION, ORANGE, t).seconds(seconds(20.0));
            let choices: Vec<String> = m.choices.clone().unwrap_or_default().into_iter().filter(|c| !c.trim().is_empty()).take(6).collect();
            if choices.is_empty() { n = n.sub(tr("Söyle ya da seç", "Say it or pick")); }
            for c in choices { let name = c.clone(); n = n.button(c, move |cx| { cx.services.answer_zei(assistant::Reply::Choose(name.clone())); cx.island.end("zei"); }); }
            n
        }
        ("timer", _) => {
            match (m.action.as_deref(), m.seconds) { (Some("start"), Some(s)) if s > 0 => sv::start_timer(cx, s as u64), (Some("stopwatch"), _) => sv::start_timer(cx, 0), (Some("stop"), _) => { cx.services.timer = None; sv::stop_ringing(cx); } _ => {} }
            return;
        }
        _ => return,
    };
    cx.island.tell(n);
}

/// The cover of what a player plays and the colour taken from it.
pub fn cover(cx: &mut Cx, p: &Player) -> Option<(Image, Color)> {
    let name = format!("cover:{}:{}", p.id, p.cover_generation);
    let bytes = p.cover.clone()?;
    if !cx.has_picture(&name) { cx.forget_pictures(&format!("cover:{}:", p.id)); }
    let img = cx.picture_with_color(&name, move || zei_gfx::decode_bytes(&bytes, 320).ok())?;
    Some(img)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
enum Look { Idle, Media, Timer, Call, Shelf, Notice, Open, Heavy }

pub struct Island { meter: LevelMeter, last: Option<Notice>, hover: Option<Instant>, away: Option<Instant>, open: bool, heavy: bool, seeking: Option<f32>, size: Vec2, heard: Option<Instant> }

impl Default for Island {
    fn default() -> Island { Island { meter: LevelMeter::new([0.55, 1.0, 0.7, 0.35]), last: None, hover: None, away: None, open: false, heavy: false, seeking: None, size: Vec2::ZERO, heard: None } }
}

const INK: Color = CREAM;
const SOFT: Color = MIST.alpha(0.70);
const FAINT: Color = MIST.alpha(0.42);

impl Island {
    /// Four bars in the colour of the cover.
    fn bars(&mut self, ui: &mut Ui, cx: &mut Cx, r: Rect, c: Color, playing: bool) {
        if playing && cx.settings.animate_level_bars { 
            // Thirty steps a second are plenty for four bars; the screen's full rate would only cost power.
            let p = cx.services.peaks();
            let dt = self.heard.replace(Instant::now()).map_or(0.033, |t| t.elapsed().as_secs_f32().min(0.1));
            self.meter.step(dt, p);
            cx.redraw_in(33);
        } else { self.meter.stop(); self.heard = None; }
        let w = r.w / 7.0;
        for (i, b) in self.meter.bars.iter().enumerate() {
            let h = (r.h * if playing { b.clamp(0.16, 1.0) } else { 0.2 }).max(w);
            ui.round(rect(r.x + i as f32 * w * 2.0, r.cy() - h / 2.0, w, h), w / 2.0, c);
        }
    }

    fn art(&self, ui: &mut Ui, cx: &mut Cx, p: &Player, r: Rect, radius: f32) -> Color {
        match cover(cx, p) {
            Some((img, c)) => { ui.image_cover(&img, r, 1.0, radius); light(c) }
            None => { ui.round(r, radius, CREAM.alpha(0.14)); ui.icon(icon::MUSIC_NOTE, r.center(), r.w * 0.5, SOFT, Letters::IconFill); rgb(0xD0D0D8) }
        }
    }

    fn face(&self, ui: &mut Ui, cx: &mut Cx, f: &Face, at: Vec2, size: f32, alive: bool) {
        let r = Rect::centered(at, size, size);
        match f {
            Face::Glyph(g, c) => {
                let breath = if alive { cx.redraw_in(33); let t = std::time::SystemTime::UNIX_EPOCH.elapsed().unwrap_or_default().as_millis() % 1400; 0.35 + 0.65 * (0.5 + 0.5 * (t as f32 / 1400.0 * std::f32::consts::TAU).cos()) } else { 1.0 };
                if size > 26.0 { ui.circle(at, size / 2.0, c.alpha(0.22)); }
                ui.icon(*g, at, if size > 26.0 { size * 0.56 } else { size }, c.fade(breath), Letters::IconFill);
            }
            Face::App(a) => if let Some(i) = cx.icon(a) { ui.image(&i, r, 1.0, 0.0); },
            Face::File(f) => match cx.file_icon(f) { Some(i) => ui.image(&i, r, 1.0, 0.0), None => ui.icon(icon::FILE, at, size * 0.8, SOFT, Letters::IconFill) },
            Face::Picture(p, name) => { let p = p.clone(); if let Some(i) = cx.picture(name, move || Some((*p).clone())) { ui.image_cover(&i, r, 1.0, size * 0.18); } }
            Face::Battery(n, mains) => battery(ui, r, *n, *mains),
        }
    }

    /// The size a notice wants.
    fn measure(&self, ui: &Ui, n: &Notice) -> Vec2 {
        if n.level.is_some() { return vec2(240.0, 34.0); }
        if !n.long {
            let w = ui.measure(&n.title, &TextStyle::new(13.5, 620)).x + if n.sub.is_empty() { 0.0 } else { ui.measure(&n.sub, &TextStyle::new(12.0, 500)).x + 10.0 };
            return vec2((w + 58.0 + if n.battery.is_some() { 48.0 } else { 0.0 }).clamp(120.0, 460.0), 34.0);
        }
        let words = ui.measure(&n.title, &TextStyle::new(14.0, 640)).x.max(ui.measure(&n.sub, &TextStyle::new(12.0, 500)).x);
        let (row, rows) = self.button_rows(ui, n);
        let beside = n.buttons.len() <= 2 && n.lines == 1;
        let buttons = if beside { 0.0 } else { row.max(if rows > 1.0 { 440.0 } else { 0.0 }) };
        let w = words.min(400.0).max(buttons) + 78.0 + if n.battery.is_some() { 48.0 } else { 0.0 } + if beside { row } else { 0.0 };
        let h = 60.0 + (n.lines as f32 - 1.0) * 18.0 + if beside { 0.0 } else { rows * 34.0 };
        vec2(w.clamp(230.0, 520.0), h)
    }
    fn button_rows(&self, ui: &Ui, n: &Notice) -> (f32, f32) {
        let style = TextStyle::new(13.0, 600);
        let (mut x, mut rows) = (0.0, if n.buttons.is_empty() { 0.0 } else { 1.0 });
        for (t, _) in &n.buttons { let w = ui.measure(t, &style).x.min(200.0) + 32.0; if x + w > 440.0 { rows += 1.0; x = 0.0; } x += w; }
        (x, rows)
    }

    fn notice(&mut self, ui: &mut Ui, cx: &mut Cx, n: &Notice, r: Rect, window: isize) {
        if let Some(v) = n.level {
            self.face(ui, cx, &n.face, vec2(r.x + 21.0, r.cy()), 17.0, false);
            let bar = rect(r.x + 40.0, r.cy() - 3.0, r.w - 92.0, 6.0);
            let v = ui.spring(id("level"), v, Feel::new(0.16, 1.0)).clamp(0.0, 1.0);
            ui.round(bar, 3.0, CREAM.alpha(0.2));
            if v > 0.005 { ui.round(rect(bar.x, bar.y, (bar.w * v).max(6.0), bar.h), 3.0, INK); }
            ui.text(&percent(v * 100.0), rect(r.right() - 52.0, r.y, 40.0, r.h), &TextStyle::new(12.5, 640).tabular().right());
            return;
        }
        if !n.long {
            self.face(ui, cx, &n.face, vec2(r.x + 21.0, r.cy()), if matches!(n.face, Face::Battery(..)) { 24.0 } else { 17.0 }, n.alive);
            let w = ui.measure(&n.title, &TextStyle::new(13.5, 620)).x;
            ui.text(&n.title, rect(r.x + 40.0, r.y, r.w - 52.0, r.h), &TextStyle::new(13.5, 620));
            if !n.sub.is_empty() { ui.text(&n.sub, rect(r.x + 50.0 + w, r.y, r.w - w - 60.0, r.h), &TextStyle::new(12.0, 500).color(SOFT)); }
            if let Some((b, mains)) = n.battery { ui.text(&percent(b), rect(r.right() - 58.0, r.y, 44.0, r.h), &TextStyle::new(13.0, 640).tabular().right().color(power_color(b, mains))); }
            return;
        }
        let back = ui.touch(id("notice"), r);
        if let Some(f) = &n.file && back.held && back.drag.is_some_and(|d| d.x.hypot(d.y) > 12.0) && !crate::host::on_stage() {
            let (f, kind) = (f.clone(), n.kind);
            cx.act(Action::Do(Box::new(move |cx| {
                let taken = zei_shell::carry::copy_out(window, &zei_shell::carry::Load::Files(vec![f]), false);
                crate::host::push(crate::host::Raw::Pointer(window, crate::ui::Pointer::Cancel));
                crate::host::push(crate::host::Raw::Pointer(window, crate::ui::Pointer::Leave));
                if taken { cx.island.end(kind); }
            })));
        }
        self.face(ui, cx, &n.face, vec2(r.x + 32.0, r.y + 30.0), 38.0, n.alive);
        let beside = n.buttons.len() <= 2 && n.lines == 1;
        let (row_w, _) = self.button_rows(ui, n);
        let ring = if n.battery.is_some() { 48.0 } else { 0.0 };
        let w = r.w - 74.0 - ring - if beside { row_w } else { 0.0 };
        let tall = n.lines as f32 * 18.0;
        let top = if n.sub.is_empty() { r.y + 30.0 - tall.min(36.0) / 2.0 } else { r.y + 13.0 };
        ui.text(&n.title, rect(r.x + 60.0, top, w, tall), &TextStyle::new(14.0, 640).lines(n.lines));
        if !n.sub.is_empty() { ui.text(&n.sub, rect(r.x + 60.0, top + tall + 1.0, w, 16.0), &TextStyle::new(12.0, 500).color(SOFT)); }
        if let Some((b, mains)) = n.battery { ring_of(ui, vec2(r.right() - 32.0, r.y + 30.0), 16.0, b as f32 / 100.0, power_color(b, mains), &b.to_string()); }
        let (mut x, mut y) = if beside { (r.right() - row_w - 8.0, r.y + 15.0) } else { (r.x + 60.0, r.y + 22.0 + tall + if n.sub.is_empty() { 8.0 } else { 20.0 }) };
        let start = x;
        let mut done = false;
        for (i, (text, run)) in n.buttons.iter().enumerate() {
            let w = ui.measure(text, &TextStyle::new(13.0, 600)).x.min(200.0) + 26.0;
            if x + w > r.right() - 6.0 && x > start { x = start; y += 34.0; }
            if text_button(ui, id(("notice button", i)), rect(x, y, w, 30.0), text, (i == 0).then_some(accent())).click { let run = run.clone(); cx.act(Action::Do(Box::new(move |cx| run(cx)))); done = true; }
            x += w + 6.0;
        }
        if done && n.kind != "zei" || back.click && n.kind != "ring" { cx.island.end(n.kind); }
        if back.click && n.kind == "zei" { cx.services.answer_zei(assistant::Reply::Cancel); }
    }

    fn compact(&mut self, ui: &mut Ui, cx: &mut Cx, look: Look, r: Rect) {
        let y = r.cy();
        match look {
            Look::Media => {
                let Some(p) = cx.services.player.clone() else { return };
                let s = r.h - 8.0;
                let art = rect(r.x + 5.0, y - s / 2.0, s, s);
                let c = self.art(ui, cx, &p, art, s * 0.26);
                let end = r.right() - 14.0;
                if let Some(t) = cx.services.timer { timer_text(ui, cx, &t, rect(end - 80.0, r.y, 80.0, r.h)); }
                else { self.bars(ui, cx, rect(end - 17.0, y - 7.0, 17.0, 14.0), c, p.playing); }
                let w = r.w - s - 48.0 - if cx.services.timer.is_some() { 40.0 } else { 0.0 };
                ui.text(&p.title, rect(art.right() + 9.0, r.y, w, r.h), &TextStyle::new(12.5, 580));
            }
            Look::Timer => {
                let Some(t) = cx.services.timer else { return };
                ui.icon(icon::TIMER, vec2(r.x + 18.0, y), 16.0, ORANGE, Letters::IconFill);
                timer_text(ui, cx, &t, rect(r.right() - 86.0, r.y, 72.0, r.h));
            }
            Look::Call => {
                let Some(call) = cx.services.privacy.call.clone() else { return };
                ui.icon(icon::PHONE_CALL, vec2(r.x + 19.0, y), 16.0, GREEN, Letters::IconFill);
                ui.text(&call.app.name, rect(r.x + 34.0, r.y, r.w - 100.0, r.h), &TextStyle::new(12.5, 600));
                ui.text(&span(call.since.elapsed().as_secs()), rect(r.right() - 74.0, r.y, 60.0, r.h), &TextStyle::new(12.5, 620).tabular().right().color(GREEN));
                cx.redraw_in(1000);
            }
            Look::Shelf => {
                ui.icon(icon::TRAY, vec2(r.x + 20.0, y), 16.0, SOFT, Letters::IconFill);
                ui.text(&cx.settings.shelf.len().to_string(), rect(r.x + 32.0, r.y, 24.0, r.h), &TextStyle::new(12.5, 660).tabular().center());
            }
            _ => {}
        }
    }

    /// The lights for microphone and camera, at the right end of whatever is shown.
    fn lights(&self, ui: &mut Ui, cx: &mut Cx, at: Vec2, room: Room) -> f32 {
        if !cx.settings.show_privacy_indicators { return 0.0; }
        let p = cx.services.privacy.clone();
        let mut x = at.x;
        let names = |l: &Vec<zei_audio::AppUse>| l.iter().map(|u| u.name.as_str()).collect::<Vec<_>>().join(", ");
        for (list, c, muted, what) in [(&p.camera, GREEN, false, tr("Kamera", "Camera")), (&p.microphone, ORANGE, p.muted, tr("Mikrofon", "Microphone"))] {
            if list.is_empty() { continue; }
            if muted { ui.icon(icon::MICROPHONE_SLASH, vec2(x, at.y), 11.0, RED, Letters::IconFill); } else { ui.circle(vec2(x, at.y), 3.2, c); }
            let t = ui.touch(id(("light", what)), Rect::centered(vec2(x, at.y), 14.0, 18.0));
            ui.call(id(("light", what)), what);
            if t.hot { cx.tip(&format!("{what}: {}", names(list)), room.desktop(vec2(x, at.y + 12.0))); }
            x -= 13.0;
        }
        at.x - x
    }

    fn player(&mut self, ui: &mut Ui, cx: &mut Cx, p: &Player, r: &mut Rect) {
        let top = r.cut_top(104.0);
        let art = rect(top.x + 18.0, top.y + 16.0, 76.0, 76.0);
        let c = self.art(ui, cx, p, art, 18.0);
        if let Some(i) = cx.player_icon(&p.app) { ui.image(&i, Rect::centered(vec2(art.right() - 6.0, art.bottom() - 6.0), 24.0, 24.0), 1.0, 0.0); }
        let x = art.right() + 14.0;
        self.bars(ui, cx, rect(top.right() - 42.0, top.y + 20.0, 22.0, 18.0), c, p.playing);
        ui.text(&p.title, rect(x, top.y + 16.0, top.right() - x - 54.0, 20.0), &TextStyle::new(15.0, 680));
        ui.text(&p.artist, rect(x, top.y + 36.0, top.right() - x - 54.0, 18.0), &TextStyle::new(12.5, 500).color(SOFT));
        if let Some((now, all)) = p.position().filter(|p| p.1.as_secs() > 0) {
            let line = rect(x, top.y + 66.0, top.right() - x - 20.0, 5.0);
            let t = ui.touch(id("seek"), line.inset(-8.0));
            let mut at = now.as_secs_f32() / all.as_secs_f32();
            if t.held && p.can_seek { at = ((ui.mouse().x - line.x) / line.w).clamp(0.0, 1.0); self.seeking = Some(at); }
            else if let Some(to) = self.seeking.take() { cx.services.play(PlayerCommand::Seek(all.mul_f32(to))); at = to; }
            let thick = ui.glow_of(id("seek"), t.hot || t.held);
            let l = line.inset_xy(0.0, -1.5 * thick);
            ui.round(l, l.h / 2.0, CREAM.alpha(0.18));
            ui.round(rect(l.x, l.y, (l.w * at).max(l.h), l.h), l.h / 2.0, c);
            let st = TextStyle::new(11.0, 540).tabular().color(FAINT);
            ui.text(&span((all.as_secs_f32() * at) as u64), rect(line.x, line.y + 9.0, 60.0, 14.0), &st);
            ui.text(&span(all.as_secs()), rect(line.right() - 60.0, line.y + 9.0, 60.0, 14.0), &st.right());
            if p.playing { cx.redraw_in(500); }
        }
        let row = r.cut_top(50.0);
        if let Some(g) = cx.gif_now() { ui.image_cover(&g, rect(row.x + 18.0, row.cy() - 25.0, crate::cx::GIF.0 as f32, crate::cx::GIF.1 as f32), 1.0, 12.0); }
        let skip = cx.settings.skip_seconds;
        let mut keys: Vec<(char, f32, PlayerCommand, bool, String)> = vec![];
        if p.can_seek && skip > 0 { keys.push((icon::ARROW_COUNTER_CLOCKWISE, 22.0, PlayerCommand::SkipBy(-(skip as f32)), true, skip.to_string())); }
        keys.push((icon::SKIP_BACK, 22.0, PlayerCommand::Previous, p.can_previous, String::new()));
        keys.push((if p.playing { icon::PAUSE } else { icon::PLAY }, 30.0, PlayerCommand::PlayPause, true, String::new()));
        keys.push((icon::SKIP_FORWARD, 22.0, PlayerCommand::Next, p.can_next, String::new()));
        if p.can_seek && skip > 0 { keys.push((icon::ARROW_CLOCKWISE, 22.0, PlayerCommand::SkipBy(skip as f32), true, skip.to_string())); }
        let n = keys.len() as f32;
        for (i, (g, size, command, can, text)) in keys.into_iter().enumerate() {
            let at = vec2(row.cx() + (i as f32 - (n - 1.0) / 2.0) * 58.0, row.cy() - 2.0);
            ui.save();
            if !can { ui.fade(0.35); }
            if plain_button(ui, id(("key", i, g)), at, size, g, Letters::IconFill).click && can { cx.services.play(command); }
            if !text.is_empty() { ui.text(&text, Rect::centered(vec2(at.x + 15.0, at.y + 9.0), 22.0, 12.0), &TextStyle::new(9.5, 700).center().color(SOFT)); }
            ui.restore();
        }
    }

    fn home(&mut self, ui: &mut Ui, cx: &mut Cx, r: &mut Rect) {
        let top = r.cut_top(92.0);
        let now = time::now();
        ui.rolling(id("home clock"), &now.clock(false), rect(top.x + 24.0, top.y + 14.0, 220.0, 56.0), &TextStyle::new(56.0, 300).own().tabular());
        ui.text(&now.date_long(), rect(top.x + 26.0, top.y + 68.0, 260.0, 18.0), &TextStyle::new(13.0, 540).color(SOFT));
        cx.redraw_in(now.ms_to_next(false));
        let mut x = top.right() - 24.0;
        if let Some((glyph, text, sub)) = sv::weather(cx) {
            let w = ui.measure(&text, &TextStyle::new(26.0, 300).own()).x.max(ui.measure(&sub, &TextStyle::new(12.0, 500)).x);
            ui.text(&text, rect(x - w, top.y + 22.0, w, 30.0), &TextStyle::new(26.0, 300).own().right());
            ui.text(&sub, rect(x - w, top.y + 54.0, w, 16.0), &TextStyle::new(12.0, 500).right().color(SOFT));
            ui.icon(glyph, vec2(x - w - 26.0, top.y + 38.0), 30.0, CREAM, Letters::IconFill);
            x -= w + 60.0;
        }
        let p = cx.services.power;
        if p.battery { ring_of(ui, vec2(x - 20.0, top.y + 42.0), 20.0, p.percent as f32 / 100.0, power_color(p.percent, p.mains), &p.percent.to_string()); }
    }

    fn below(&mut self, ui: &mut Ui, cx: &mut Cx, r: &mut Rect, room: Room) {
        if let Some(t) = cx.services.timer {
            let l = r.cut_top(44.0).inset_xy(16.0, 3.0);
            ui.round(l, 14.0, ORANGE.alpha(0.16));
            ui.icon(icon::TIMER, vec2(l.x + 20.0, l.cy()), 17.0, ORANGE, Letters::IconFill);
            ui.rolling(id("timer below"), &t.text(), rect(l.x + 38.0, l.y, 120.0, l.h), &TextStyle::new(18.0, 700).own().tabular().color(ORANGE));
            let mut x = l.right() - 20.0;
            if plain_button(ui, id("t stop"), vec2(x, l.cy()), 15.0, icon::X, Letters::IconBold).click { cx.services.timer = None; }
            x -= 34.0;
            if plain_button(ui, id("t pause"), vec2(x, l.cy()), 17.0, if t.paused { icon::PLAY } else { icon::PAUSE }, Letters::IconFill).click && let Some(t) = &mut cx.services.timer { t.pause(); }
            if t.length.is_some() && text_button(ui, id("t more"), rect(x - 78.0, l.cy() - 12.0, 56.0, 24.0), tr("+1 dk", "+1 min"), None).click && let Some(t) = &mut cx.services.timer { t.add(Duration::from_secs(60)); }
            if !t.paused { cx.redraw_in(200); }
        }
        let c = r.cut_top(1.0);
        ui.fill(c.inset_xy(18.0, 0.0), CREAM.alpha(0.10));

        // Quick buttons, shortcuts, and how busy the machine is.
        let line = r.cut_top(74.0);
        let mut x = line.x + 36.0;
        let at = |x: f32| vec2(x, line.cy());
        let under = room.desktop(vec2(line.cx(), line.bottom()));
        let open = |cx: &mut Cx, page: Page| { cx.control_page = page; cx.act(Action::Show(Panel::Control, under)); };
        if cx.settings.show_timer_button { if round_button(ui, id("q timer"), at(x), 18.0, icon::TIMER, Letters::IconFill, cx.services.timer.map(|_| ORANGE)).click { open(cx, Page::Timer); } x += 46.0; }
        if cx.settings.show_sound_button { if round_button(ui, id("q sound"), at(x), 18.0, sv::sound_icon(cx.services.volume.level, cx.services.volume.muted), Letters::IconFill, None).click { open(cx, Page::Sound); } x += 46.0; }
        if cx.settings.show_mic_button && cx.services.mic.available {
            let off = cx.services.mic.muted;
            if round_button(ui, id("q mic"), at(x), 18.0, if off { icon::MICROPHONE_SLASH } else { icon::MICROPHONE }, Letters::IconFill, off.then_some(RED)).click { cx.services.toggle_mic(); }
            x += 46.0;
        }
        for (i, s) in cx.settings.shortcuts.clone().iter().take(8).enumerate() {
            let r = Rect::centered(at(x), 32.0, 32.0);
            let t = ui.touch(id(("shortcut", i)), r.inset(-4.0));
            ui.call(id(("shortcut", i)), &s.name);
            let grow = ui.glow_of(id(("shortcut", i)), t.hot);
            let r = r.scaled(1.0 + 0.08 * grow);
            let img = match s.kind { ShortcutKind::App => cx.icon(&s.target), ShortcutKind::Website => None, _ => cx.file_icon(&s.target) };
            match img { Some(i) => ui.image(&i, r, 1.0, 0.0), None => { ui.squircle(r, 8.0, accent()); ui.icon(if s.kind == ShortcutKind::Website { icon::GLOBE } else { icon::FILE }, r.center(), 19.0, ink_on(accent()), Letters::IconFill); } }
            if t.hot { cx.tip(&s.name, room.desktop(vec2(x, line.bottom()))); }
            if t.click { if s.kind == ShortcutKind::App { cx.launch(&s.target); } else { cx.act(Action::Open(s.target.clone())); } }
            x += 40.0;
        }

        let mut x = line.right() - 36.0;
        if cx.settings.show_stats {
            cx.services.want_stats();
            let (st, set) = (cx.services.stats, cx.settings.clone());
            let t = ui.touch(id("busy"), rect(line.right() - 168.0, line.y + 4.0, 160.0, line.h - 8.0));
            let hot = ui.glow_of(id("busy"), t.hot);
            if hot > 0.01 { ui.round(rect(line.right() - 172.0, line.y + 5.0, 162.0, line.h - 10.0), 18.0, CREAM.alpha(0.08 * hot)); }
            if t.click { self.heavy = true; }
            let load = |v: f32| if v > 0.9 { RED } else if v > 0.7 { ORANGE } else { GREEN };
            let degrees = |v: Option<f32>| v.map(|v| format!("{v:.0}°"));
            let mut all: Vec<(&str, Option<f32>, Option<String>, String)> = vec![];
            if set.show_ram { all.push(("RAM", st.map(|s| s.memory.share()), None, st.map_or(String::new(), |s| format!("{:.1} GB", s.memory.used_gb())))); }
            if set.show_gpu { all.push(("GPU", st.and_then(|s| s.gpu), degrees(st.and_then(|s| s.gpu_temperature)).filter(|_| set.show_gpu_temperature), String::new())); }
            if set.show_cpu { all.push(("CPU", st.map(|s| s.cpu), degrees(st.and_then(|s| s.cpu_temperature).and_then(|r| r.value())).filter(|_| set.show_cpu_temperature), String::new())); }
            for (name, v, warm, more) in all {
                let shown = ui.spring(id(("load", name)), v.unwrap_or(0.0), Feel::new(0.5, 1.0));
                ring_of(ui, at(x), 17.0, shown, load(shown), &v.map_or("–".into(), |v| format!("{:.0}", v * 100.0)));
                ui.text(name, Rect::centered(vec2(x, line.cy() + 25.0), 50.0, 11.0), &TextStyle::new(9.0, 640).center().color(SOFT));
                if let Some(w) = &warm { ui.text(w, Rect::centered(vec2(x, line.cy() - 25.0), 50.0, 11.0), &TextStyle::new(9.0, 640).center().color(SOFT)); }
                if t.hot && !more.is_empty() { cx.tip(&more, room.desktop(vec2(x, line.bottom()))); }
                x -= 52.0;
            }
        }

        // Batteries of what is in the air around the PC.
        let hidden = cx.settings.hidden_wireless_devices.clone();
        let air: Vec<_> = cx.services.air.iter().filter(|d| d.connected && d.battery.is_some() && !hidden.contains(&d.id)).cloned().collect();
        if !air.is_empty() {
            let line = r.cut_top(48.0);
            let mut x = line.x + 36.0;
            for d in air.iter().take(4) {
                let b = d.battery.unwrap_or(0);
                ui.arc(vec2(x, line.cy() - 4.0), 16.0, 3.0, 0.0, 1.0, CREAM.alpha(0.15));
                ui.arc(vec2(x, line.cy() - 4.0), 16.0, 3.0, 0.0, b as f32 / 100.0, power_color(b, d.charging));
                ui.icon(sv::air_icon(d.kind), vec2(x, line.cy() - 4.0), 15.0, INK, Letters::IconFill);
                let name = if d.name.is_empty() { sv::air_name(d.kind) } else { &d.name };
                ui.text(name, rect(x + 24.0, line.cy() - 19.0, 104.0, 15.0), &TextStyle::new(11.5, 560));
                ui.text(&percent(b), rect(x + 24.0, line.cy() - 4.0, 104.0, 14.0), &TextStyle::new(11.0, 540).color(SOFT));
                x += 138.0;
            }
        }
    }

    /// The programs that use the most, to close them.
    fn heavy(&mut self, ui: &mut Ui, cx: &mut Cx, r: &mut Rect) {
        cx.services.want_apps();
        let head = r.cut_top(46.0);
        if plain_button(ui, id("heavy back"), vec2(head.x + 26.0, head.cy() + 2.0), 16.0, icon::CARET_LEFT, Letters::IconBold).click { self.heavy = false; }
        ui.text(tr("En çok kullananlar", "Using the most"), rect(head.x + 46.0, head.y + 2.0, 240.0, head.h), &TextStyle::new(15.0, 680));
        if let Some((apps, m)) = cx.services.heavy.clone() {
            let freed = cx.island.freed.as_ref().filter(|f| f.2.elapsed().as_secs() < 5).map(|f| format!("{}: {} {}", f.0, sv::bytes(f.1), tr("boşaldı", "freed")));
            let text = freed.unwrap_or_else(|| format!("RAM {:.1} / {:.0} GB", m.used_gb(), m.total as f64 / (1u64 << 30) as f64));
            ui.text(&text, rect(head.right() - 270.0, head.y + 2.0, 250.0, head.h), &TextStyle::new(12.0, 540).right().color(SOFT));
            for a in apps.iter().take(6) {
                let l = r.cut_top(38.0).inset_xy(12.0, 1.0);
                row(ui, id(("heavy", &a.name)), l, false);
                if let Some(p) = &a.path && let Some(i) = cx.file_icon(&p.to_string_lossy()) { ui.image(&i, Rect::centered(vec2(l.x + 22.0, l.cy()), 24.0, 24.0), 1.0, 0.0); }
                ui.text(&a.title, rect(l.x + 44.0, l.y, l.w - 260.0, l.h), &TextStyle::new(13.0, 560));
                ui.text(&percent(a.cpu * 100.0), rect(l.right() - 210.0, l.y, 60.0, l.h), &TextStyle::new(12.5, 560).tabular().right().color(SOFT));
                ui.text(&sv::bytes(a.memory), rect(l.right() - 145.0, l.y, 76.0, l.h), &TextStyle::new(12.5, 560).tabular().right().color(SOFT));
                let force = a.closing || !a.has_window;
                if text_button(ui, id(("end", &a.name)), rect(l.right() - 60.0, l.cy() - 12.0, 54.0, 24.0), if force { tr("Bitir", "End") } else { tr("Kapat", "Close") }, a.closing.then_some(RED)).click { cx.services.close_app(a); }
            }
        } else { let l = r.cut_top(40.0); ui.text(tr("Bakılıyor…", "Looking…"), l.inset_xy(26.0, 0.0), &TextStyle::new(13.0, 520).color(SOFT)); }
        r.cut_top(10.0);
    }

    fn big(&mut self, ui: &mut Ui, cx: &mut Cx, r: Rect, look: Look, room: Room) -> f32 {
        let mut inner = rect(r.x, r.y, r.w, 4000.0);
        if look == Look::Heavy { self.heavy(ui, cx, &mut inner); }
        else {
            match cx.services.player.clone().filter(|_| cx.settings.show_media) { Some(p) => self.player(ui, cx, &p, &mut inner), None => self.home(ui, cx, &mut inner) }
            self.below(ui, cx, &mut inner, room);
            crate::shelf::row(ui, cx, &mut inner, room);
        }
        inner.y - r.y
    }
}

fn light(c: Color) -> Color { let m = c.r.max(c.g).max(c.b).max(0.01); if m < 0.75 { Color { r: c.r * 0.75 / m, g: c.g * 0.75 / m, b: c.b * 0.75 / m, a: 1.0 } } else { c } }
fn power_color(percent: u8, mains: bool) -> Color { if mains { GREEN } else if percent <= 20 { RED } else { CREAM } }
fn timer_text(ui: &mut Ui, cx: &mut Cx, t: &sv::Timer, r: Rect) {
    ui.text(&t.text(), r, &TextStyle::new(13.0, 640).tabular().right().color(if t.paused { ORANGE.fade(0.6) } else { ORANGE }));
    if !t.paused { cx.redraw_in(200); }
}
fn ring_of(ui: &mut Ui, at: Vec2, radius: f32, v: f32, c: Color, text: &str) {
    ui.arc(at, radius, 3.4, 0.0, 1.0, CREAM.alpha(0.15));
    ui.arc(at, radius, 3.4, 0.0, v.clamp(0.0, 1.0), c);
    ui.text(text, Rect::centered(at, radius * 2.0, radius * 1.4), &TextStyle::new(radius * 0.66, 680).tabular().center());
}
fn battery(ui: &mut Ui, r: Rect, percent: u8, mains: bool) {
    let b = Rect::centered(r.center(), r.w, r.w * 0.5);
    ui.round_line(b, b.h * 0.3, 1.4, CREAM.alpha(0.6));
    let i = b.inset(2.6);
    ui.round(rect(i.x, i.y, (i.w * percent as f32 / 100.0).max(2.0), i.h), i.h * 0.25, power_color(percent, mains));
    ui.round(rect(b.right() + 1.5, b.cy() - b.h * 0.16, 1.8, b.h * 0.32), 0.9, CREAM.alpha(0.6));
}

impl View for Island {
    fn live(&self, _: &Cx) -> bool { false }
    fn files(&mut self, _: Vec2, files: Vec<std::path::PathBuf>, cx: &mut Cx) { crate::shelf::add(cx, files); }

    fn draw(&mut self, ui: &mut Ui, cx: &mut Cx, room: Room) -> Option<Rect> {
        let set = &cx.settings;
        let on_bar = cx.has_bar();
        let scale = set.island_scale;
        let bar_h = if on_bar { bar::HEIGHT } else { 32.0 };
        let (top, small) = if on_bar { (2.0, bar_h - 4.0) } else { (6.0, 30.0) };
        // Where it belongs; what is wider than the room beside it moves inwards.
        let home = cx.island_home().map_or(room.w / 2.0, |h| (h.1 - room.area.x) / room.scale);

        // ---- What to show ----
        if cx.island.until.is_some_and(|t| t <= Instant::now()) {
            // A notice with something to click stays while the pointer is on it.
            if ui.inside() && cx.island.notice.as_ref().is_some_and(|n| n.long) { cx.island.until = Some(Instant::now() + Duration::from_millis(900)); }
            else { if cx.island.notice.as_ref().is_some_and(|n| n.kind == "ring") { crate::services::hush(cx); } cx.island.next(); }
        }
        if let Some(t) = cx.island.until { cx.redraw_in(t.saturating_duration_since(Instant::now()).as_millis() as u64 + 5); }
        let over = ui.inside();
        if over && cx.island.notice.is_none() {
            self.away = None;
            let since = *self.hover.get_or_insert_with(Instant::now);
            let wait = cx.settings.hover_delay_ms as u64;
            if since.elapsed().as_millis() as u64 >= wait { if !self.open { cx.services.refresh_air(); crate::shelf::tidy(cx); } self.open = true; } else { cx.redraw_in(wait + 2 - since.elapsed().as_millis() as u64); }
        } else if !over {
            self.hover = None;
            if self.open && !ui.s.is_held() {
                let since = *self.away.get_or_insert_with(Instant::now);
                if since.elapsed().as_millis() > 260 { self.open = false; self.heavy = false; self.away = None; } else { cx.redraw_in(270); }
            }
        }
        cx.island.open = self.open;
        let set = &cx.settings;
        let playing = cx.services.player.as_ref().is_some_and(|p| p.playing) && set.show_media;
        let look = if cx.island.notice.is_some() { Look::Notice } else if self.open { if self.heavy { Look::Heavy } else { Look::Open } }
            else if set.show_calls && cx.services.privacy.call.is_some() { Look::Call } else if playing { Look::Media } else if cx.services.timer.is_some() { Look::Timer }
            else if cx.services.player.is_some() && set.show_media { Look::Media } else if !set.shelf.is_empty() { Look::Shelf } else { Look::Idle };
        if let Some(n) = &cx.island.notice { self.last = Some(n.clone()); }
        // Makes room for a window that reaches under it: only a line in the colour of what is going on stays.
        let thin = set.yield_to_top_windows && !on_bar && cx.topped == Some(room.screen) && matches!(look, Look::Media | Look::Timer | Look::Call);
        let line = thin.then(|| match look { Look::Timer => ORANGE, Look::Call => GREEN, _ => cx.services.player.clone().and_then(|p| cover(cx, &p)).map_or(CREAM, |c| light(c.1)) });
        let look = if thin { Look::Idle } else { look };
        let set = &cx.settings;

        // ---- Its size ----
        let dots = if set.show_privacy_indicators { (!cx.services.privacy.microphone.is_empty()) as u8 as f32 * 13.0 + (!cx.services.privacy.camera.is_empty()) as u8 as f32 * 13.0 } else { 0.0 };
        let extra = if dots > 0.0 { dots + 6.0 } else { 0.0 };
        let want = match look {
            Look::Idle => if extra > 0.0 { vec2(30.0 + extra, small.min(18.0)) } else { vec2(64.0, 5.0) },
            Look::Media => { let t = cx.services.player.as_ref().map_or(0.0, |p| ui.measure(&p.title, &TextStyle::new(12.5, 580)).x); vec2(t.min(170.0) + small + 44.0 + if cx.services.timer.is_some() { 44.0 } else { 0.0 } + extra, small) }
            Look::Timer => vec2(118.0 + extra, small),
            Look::Shelf => vec2(66.0 + extra, small),
            Look::Call => { let t = cx.services.privacy.call.as_ref().map_or(0.0, |c| ui.measure(&c.app.name, &TextStyle::new(12.5, 600)).x); vec2(t.min(150.0) + 104.0 + extra, small) }
            Look::Notice => { let n = self.last.clone().unwrap(); self.measure(ui, &n) }
            Look::Open => vec2(self.width(cx), self.size.y.max(120.0)),
            Look::Heavy => vec2(520.0, self.size.y.max(120.0)),
        };
        let feel = if want.y > 40.0 { Feel::new(0.42, 0.76) } else { Feel::new(0.34, 0.82) };
        let w = ui.spring(id("w"), want.x, feel).max(8.0);
        let h = ui.spring(id("h"), want.y, feel).max(4.0);
        let y = ui.spring(id("y"), if look == Look::Idle && extra == 0.0 { 0.0 } else { top }, feel);
        let mid = if w * scale + 16.0 > room.w { room.w / 2.0 } else { home.clamp(w * scale / 2.0 + 8.0, room.w - w * scale / 2.0 - 8.0) };
        ui.zoom(vec2(mid, 0.0), scale);
        let body = rect(mid - w / 2.0, y, w, h);
        let radius = (h / 2.0).min(lerp(17.0, 34.0, ((h - 34.0) / 90.0).clamp(0.0, 1.0)));

        // ---- The glass, always dark, so that it reads on anything ----
        let tall = ((h - 30.0) / 60.0).clamp(0.0, 1.0);
        let mut g = Glass::panel(Shape::new(body, radius), true);
        g.tint = rgb(0x080412).alpha(lerp(0.92, 0.80, tall));
        g.shadow = 0.34 * tall;
        g.rim = lerp(0.18, 0.42, tall);
        if look == Look::Idle && extra == 0.0 {
            // A thin handle; in the colour of the music when it made room for a window below it.
            g.tint = line.unwrap_or(rgb(0x000000)).alpha(if line.is_some() { 0.95 } else { 0.55 });
        }
        ui.glass(&g);

        // ---- Everything on it, one fading into the other ----
        let back = ui.touch(id("island"), body.inset(-4.0));
        ui.call(id("island"), tr("Ada", "Island"));
        let dark = std::mem::replace(&mut ui.dark, true);
        ui.save();
        ui.clip_round(body, radius);
        for l in [Look::Media, Look::Timer, Look::Call, Look::Shelf, Look::Notice, Look::Open, Look::Heavy] {
            let a = ui.spring_from(id(("look", l)), 0.0, (l == look) as u8 as f32, if l == look { Feel::new(0.32, 1.0) } else { Feel::new(0.14, 1.0) }).clamp(0.0, 1.0);
            if a < 0.01 { continue; }
            ui.save();
            ui.fade(a);
            ui.zoom(vec2(mid, body.y), 0.94 + 0.06 * a);
            // What leaves must not answer.
            if l != look { ui.clip_hits(Rect::ZERO); }
            match l {
                Look::Notice => if let Some(n) = self.last.clone() { let s = self.measure(ui, &n); self.notice(ui, cx, &n, rect(mid - s.x / 2.0, body.y, s.x, s.y), room.hwnd); },
                Look::Open | Look::Heavy => { let wide = if l == Look::Open { self.width(cx) } else { 520.0 }; let tall = self.big(ui, cx, rect(mid - wide / 2.0, body.y, wide, 0.0), l, room); if l == look && (tall - self.size.y).abs() > 0.5 { self.size.y = tall; ui.moving = true; } }
                _ => self.compact(ui, cx, l, rect(body.x, body.y, body.w - extra, body.h)),
            }
            if l != look { ui.unclip_hits(); }
            ui.restore();
        }
        ui.unclip_round();
        ui.restore();
        if dots > 0.0 { self.lights(ui, cx, vec2(body.right() - 13.0, if h > 40.0 { body.y + 12.0 } else { body.cy() }), room); }
        ui.dark = dark;

        self.answer(ui, cx, &back, look, room, body);
        // Under the pointer a little more than itself, so that it is easily met at the edge of the screen.
        let r = Rect { x: body.x - 14.0, y: 0.0, w: body.w + 28.0, h: body.bottom() + if h > 40.0 { 40.0 } else { 6.0 } };
        let k = scale;
        Some(rect(mid + (r.x - mid) * k, 0.0, r.w * k, r.h * k))
    }
}

impl Island {
    /// Open it is as wide as the buttons, shortcuts and dials in its lowest row need.
    fn width(&self, cx: &Cx) -> f32 {
        let s = &cx.settings;
        let buttons = (s.show_timer_button as u8 + s.show_sound_button as u8 + (s.show_mic_button && cx.services.mic.available) as u8) as f32 * 46.0;
        let dials = if s.show_stats { (s.show_cpu as u8 + s.show_gpu as u8 + s.show_ram as u8) as f32 * 52.0 } else { 0.0 };
        (48.0 + buttons + s.shortcuts.len().min(8) as f32 * 40.0 + dials).max(470.0)
    }
    fn answer(&mut self, ui: &mut Ui, cx: &mut Cx, back: &Touch, look: Look, room: Room, body: Rect) {
        if ui.inside() && ui.wheel() != 0.0 && cx.settings.wheel_controls_volume && look != Look::Heavy { cx.services.nudge(ui.wheel() * cx.settings.wheel_step_percent as f32 / 100.0); }
        if back.click && matches!(look, Look::Idle | Look::Media | Look::Timer | Look::Call | Look::Shelf) { self.open = true; }
        let held = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x11) } < 0;
        if back.held && held && back.drag.is_some() { cx.act(Action::MoveIsland); ui.moving = true; }
        if back.dropped { cx.save(); }
        if back.right {
            let at = room.desktop(vec2(body.cx(), body.bottom() + 8.0));
            menu(cx, at, false);
        }
    }
}

/// The menu of the island and of our icon beside the clock.
pub fn menu(cx: &mut Cx, at: crate::cx::At, up: bool) {
    Menu::new(up).item(icon::SLIDERS, tr("Ayarlar", "Settings"), sv::open_settings)
        .check(cx.settings.shell, tr("Görev çubuğunun yerini al", "Take the taskbar's place"), |cx| { let old = cx.settings.clone(); cx.settings.shell ^= true; cx.changed(&old); })
        .check(cx.settings.aod_enabled, tr("Her zaman açık ekran", "Always on display"), |cx| { cx.settings.aod_enabled ^= true; cx.save(); })
        .rule().item(icon::X, tr("ZeiLand'ı kapat", "Quit ZeiLand"), |cx| cx.act(Action::Quit)).open(cx, at);
}
