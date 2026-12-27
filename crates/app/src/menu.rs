// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Menus: a small sheet of glass with lines to choose from.
use zei_core::{motion::Feel, *};
use zei_gfx::{Face, TextStyle};
use zei_shell::Screen;

use crate::{cx::{Action, At, Cx, Panel, Room, View}, host::KeyPress, ui::{Ui, id}, widgets::*};

type Run = Box<dyn FnOnce(&mut Cx)>;

pub enum Line {
    /** `file`: the file or, with "app:", the program whose icon stands before it. */
    Item { text: String, icon: Option<char>, file: Option<String>, checked: bool, red: bool, run: Option<Run>, /** For the right button and the menu key. */ second: Option<Run> },
    Head(String),
    Rule,
}

#[derive(Default)]
pub struct Menu { pub lines: Vec<Line>, /** Opens upwards from its point. */ pub up: bool }

impl Menu {
    pub fn new(up: bool) -> Menu { Menu { lines: vec![], up } }
    pub fn item(mut self, icon: impl Into<Option<char>>, text: impl Into<String>, run: impl FnOnce(&mut Cx) + 'static) -> Menu {
        self.lines.push(Line::Item { text: text.into(), icon: icon.into(), file: None, checked: false, red: false, run: Some(Box::new(run)), second: None });
        self
    }
    pub fn file(mut self, path: impl Into<String>, text: impl Into<String>, run: impl FnOnce(&mut Cx) + 'static) -> Menu {
        self.lines.push(Line::Item { text: text.into(), icon: None, file: Some(path.into()), checked: false, red: false, run: Some(Box::new(run)), second: None });
        self
    }
    pub fn app(self, app: String, text: impl Into<String>, run: impl FnOnce(&mut Cx) + 'static) -> Menu { self.file(format!("app:{app}"), text, run) }
    /// A program in the background, by the name of its picture.
    pub fn tray(mut self, picture: String, text: impl Into<String>, run: impl FnOnce(&mut Cx) + 'static, second: impl FnOnce(&mut Cx) + 'static) -> Menu {
        self.lines.push(Line::Item { text: text.into(), icon: None, file: Some(picture), checked: false, red: false, run: Some(Box::new(run)), second: Some(Box::new(second)) });
        self
    }
    pub fn check(mut self, on: bool, text: impl Into<String>, run: impl FnOnce(&mut Cx) + 'static) -> Menu {
        self.lines.push(Line::Item { text: text.into(), icon: None, file: None, checked: on, red: false, run: Some(Box::new(run)), second: None });
        self
    }
    pub fn danger(mut self, icon: impl Into<Option<char>>, text: impl Into<String>, run: impl FnOnce(&mut Cx) + 'static) -> Menu {
        self.lines.push(Line::Item { text: text.into(), icon: icon.into(), file: None, checked: false, red: true, run: Some(Box::new(run)), second: None });
        self
    }
    pub fn head(mut self, text: impl Into<String>) -> Menu { self.lines.push(Line::Head(text.into())); self }
    pub fn rule(mut self) -> Menu { if !matches!(self.lines.last(), None | Some(Line::Rule)) { self.lines.push(Line::Rule); } self }
    pub fn open(self, cx: &mut Cx, at: At) { cx.menu = Some(self); cx.menu_app = None; cx.act(Action::Show(Panel::Menu, at)); }
}

fn height(l: &Line) -> f32 { match l { Line::Item { .. } => 30.0, Line::Head(_) => 26.0, Line::Rule => 11.0 } }

const SIDE: f32 = 44.0; // room for the shadow

#[derive(Default)]
pub struct MenuView { chosen: Option<usize>, w: f32, /** As high as its lines need. */ tall: f32, /** The keys chose: the line has to be seen. */ follow: bool, mouse: Option<Vec2>, fresh: bool }

impl View for MenuView {
    fn area(&mut self, cx: &mut Cx, screen: &Screen, at: At) -> Rect {
        (self.chosen, self.follow, self.mouse, self.fresh) = (None, false, None, true);
        let Some(m) = &cx.menu else { return Rect::ZERO };
        let style = TextStyle::new(13.5, 480);
        let wide = m.lines.iter().map(|l| match l { Line::Item { text, .. } | Line::Head(text) => cx.gpu.measure(text, &style, 420.0).x, _ => 0.0 }).fold(150.0, f32::max);
        self.w = (wide + 66.0).min(420.0);
        self.tall = m.lines.iter().map(height).sum::<f32>() + 12.0;
        let k = screen.scale;
        // One with more lines than the screen has room for is scrolled.
        let h = self.tall.min(screen.area.h / k - 16.0);
        let x = within(at.x - self.w * k / 2.0, screen.area.x + 8.0 * k, screen.area.right() - (self.w + 8.0) * k);
        let y = if m.up { at.y - h * k } else { at.y };
        let y = within(y, screen.area.y + 8.0 * k, screen.area.bottom() - (h + 8.0) * k);
        rect(x - SIDE * k, y - SIDE * k, (self.w + SIDE * 2.0) * k, (h + SIDE * 2.0) * k)
    }

    fn draw(&mut self, ui: &mut Ui, cx: &mut Cx, room: Room) -> Option<Rect> {
        let body = room.all().inset(SIDE);
        let mut menu = cx.menu.take()?;
        let k = 0.9 + 0.1 * room.open;
        ui.zoom(vec2(body.cx(), if menu.up { body.bottom() } else { body.y }), k);
        cx.touch = Some(body.inset(-2.0));
        let g = panel_glass(ui, cx, body, 16.0);
        ui.glass(&g);
        let (list, view) = (id("menu list"), rect(body.x, body.y + 6.0, body.w, body.h - 12.0));
        let long = self.tall > body.h + 1.0;
        // One that opens upwards begins at its end, where the pointer is.
        if std::mem::take(&mut self.fresh) { let at = if menu.up { (self.tall - body.h).max(0.0) } else { 0.0 }; ui.s.scrolls.insert(list, at); ui.place(list, at); }
        if std::mem::take(&mut self.follow) && long && let Some(c) = self.chosen {
            // The first one brings the head above it along.
            let above: f32 = menu.lines[..c].iter().map(height).sum();
            let first = menu.lines[..c].iter().all(|l| !matches!(l, Line::Item { .. }));
            scroll_to(ui, list, view.h, if first { 0.0 } else { above }, height(&menu.lines[c]));
        }
        let mut y = view.y - if long { scroll_begin(ui, list, view, self.tall - 12.0) } else { 0.0 };
        // Only a pointer that moves chooses; one that rests on the menu leaves it to the keys.
        let mouse = ui.mouse();
        let moves = self.mouse.replace(mouse).is_none_or(|m| m != mouse) || ui.wheel() != 0.0;
        let mut run = None;
        for (i, l) in menu.lines.iter_mut().enumerate() {
            let r = rect(body.x + 6.0, y, body.w - 12.0, height(l));
            y += r.h;
            match l {
                Line::Rule => { let c = ui.line_soft(); ui.fill(rect(r.x + 10.0, r.cy() - 0.5, r.w - 20.0, 1.0), c); }
                Line::Head(t) => heading(ui, t, r.inset_xy(12.0, 0.0)),
                Line::Item { text, icon, file, checked, red, run: job, second } => {
                    let key = id(("menu", i));
                    let t = ui.touch(key, r);
                    if t.hot && ui.s.inside && moves { self.chosen = Some(i); }
                    let on = ui.spring(key, (self.chosen == Some(i)) as u8 as f32, Feel::new(0.10, 1.0));
                    if on > 0.01 { ui.round(r, 10.0, if *red { RED } else { accent() }.alpha(0.92 * on)); }
                    let base = if *red { RED } else { ui.ink() };
                    let ink = base.mix(ink_on(if *red { RED } else { accent() }), on);
                    let glyph = if *checked { Some(zei_gfx::icon::CHECK) } else { *icon };
                    if let Some(g) = glyph { ui.icon(g, vec2(r.x + 18.0, r.cy()), 15.0, ink, if *checked { Face::IconBold } else { Face::Icon }); }
                    if let Some(img) = file.as_ref().and_then(|f| match f.split_once(':') { Some(("app", a)) => cx.icon(a), Some(("tray", _)) => cx.picture(f, || None), _ => cx.file_icon(f) }) { ui.image(&img, Rect::centered(vec2(r.x + 18.0, r.cy()), 18.0, 18.0), 1.0, 0.0); }
                    ui.text(text, rect(r.x + 34.0, r.y, r.w - 44.0, r.h), &TextStyle::new(13.5, 480).color(ink));
                    if t.click { run = job.take(); } else if t.right && second.is_some() { run = second.take(); }
                }
            }
        }
        if long { scroll_end(ui); }
        if let Some(run) = run { cx.act(Action::Hide(Panel::Menu)); cx.act(Action::Do(run)); }
        cx.menu = Some(menu);
        Some(room.all())
    }

    /// A letter goes to the next line that begins with it.
    fn typed(&mut self, c: char, cx: &mut Cx) {
        let Some(m) = &cx.menu else { return };
        let begins = |l: &Line| matches!(l, Line::Item { text, .. } if text.chars().next().is_some_and(|f| zei_core::text::folded(&f.to_string()) == zei_core::text::folded(&c.to_string())));
        let n = m.lines.len();
        let from = self.chosen.map_or(0, |c| c + 1);
        if let Some(i) = (0..n).map(|i| (from + i) % n).find(|i| begins(&m.lines[*i])) { (self.chosen, self.follow) = (Some(i), true); }
    }
    fn key(&mut self, k: KeyPress, cx: &mut Cx) -> bool {
        let Some(m) = &mut cx.menu else { return false };
        let items: Vec<usize> = m.lines.iter().enumerate().filter(|(_, l)| matches!(l, Line::Item { .. })).map(|(i, _)| i).collect();
        if items.is_empty() { return false; }
        self.follow = true;
        let now = self.chosen.and_then(|c| items.iter().position(|i| *i == c));
        match k.code {
            0x28 => self.chosen = Some(items[now.map_or(0, |n| (n + 1) % items.len())]),
            0x26 => self.chosen = Some(items[now.map_or(items.len() - 1, |n| (n + items.len() - 1) % items.len())]),
            0x24 => self.chosen = items.first().copied(),
            0x23 => self.chosen = items.last().copied(),
            0x0D | 0x20 => if let Some(Line::Item { run, .. }) = self.chosen.and_then(|c| m.lines.get_mut(c)) && let Some(run) = run.take() {
                cx.act(Action::Hide(Panel::Menu));
                cx.act(Action::Do(run));
            },
            // The key beside the right Ctrl, or Shift+F10.
            c if c == 0x5D || c == 0x79 && k.shift => if let Some(Line::Item { second, .. }) = self.chosen.and_then(|c| m.lines.get_mut(c)) && let Some(run) = second.take() {
                cx.act(Action::Hide(Panel::Menu));
                cx.act(Action::Do(run));
            },
            _ => return false,
        }
        true
    }
}
