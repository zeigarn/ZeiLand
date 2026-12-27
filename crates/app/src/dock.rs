// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
use std::time::{Duration, Instant};

use zei_core::{motion::Feel, settings::Hide, *};
use zei_gfx::{Glass, Shape, TextStyle};

use crate::{cx::{Action, At, Cx, Panel, Room, View}, ui::{Ui, id}};

#[derive(Clone, PartialEq, Debug)]
enum Item { Own(&'static str), App(String), Line(u8) }

impl Item {
    fn key(&self) -> String {
        match self { Item::Own(k) => (*k).into(), Item::App(a) => a.to_lowercase(), Item::Line(n) => format!("line{n}") }
    }
}

struct Shown { item: Item, gone: bool }

/// Two clicks on the same icon within this time are one.
const TWICE: Duration = Duration::from_millis(450);

/// What is a program, or leads to one.
fn program(f: &std::path::Path) -> bool { f.extension().is_some_and(|e| ["exe", "lnk", "url"].iter().any(|x| e.eq_ignore_ascii_case(x))) }

/// How many of the programs that stay in the dock stand left of this place.
fn place_among(places: &[(Item, f32, f32)], pins: &[String], x: f32) -> usize {
    places.iter().filter(|(item, left, w)| left + w / 2.0 < x && matches!(item, Item::App(a) if pins.iter().any(|p| p.eq_ignore_ascii_case(a)))).count()
}

#[derive(Default)]
pub struct Dock {
    shown: Vec<Shown>,
    /// The item being carried and where its middle is.
    carried: Option<(String, Vec2)>,
    started: bool,
    /// Since when nobody has touched it, while it may go aside.
    rest: Option<Instant>,
    /// The program under the pointer since when, and since when there is none.
    over: Option<(String, Instant)>,
    left: Option<Instant>,
    /// The program clicked last: its windows are not shown while the pointer still rests on it.
    quiet: Option<String>,
    /// The icon clicked last and when.
    clicked: Option<(String, Instant)>,
    /// Where everything stood in the last frame.
    places: Vec<(Item, f32, f32)>,
}

impl Dock {
    /// What should stand in the dock now, in order.
    fn wanted(cx: &Cx, screen: usize) -> Vec<Item> {
        let mut items = vec![Item::Own("own:apps")];
        let pins = cx.settings.dock_pins.clone().unwrap_or_default();
        items.extend(pins.iter().map(|p| Item::App(p.clone())));
        let here = cx.screens.get(screen).map_or(0, |s| s.info.handle);
        let mut open: Vec<Item> = vec![];
        for w in &cx.windows.list {
            if cx.settings.dock_all_screens && w.screen != here { continue; }
            let item = Item::App(w.app.clone());
            if !pins.iter().any(|p| p.eq_ignore_ascii_case(&w.app)) && !open.contains(&item) { open.push(item); }
        }
        if !open.is_empty() { items.push(Item::Line(0)); items.extend(open); }
        if cx.settings.dock_downloads || cx.settings.dock_bin { items.push(Item::Line(1)); }
        if cx.settings.dock_downloads { items.push(Item::Own("own:downloads")); }
        if cx.settings.dock_bin { items.push(Item::Own("own:bin")); }
        items
    }

    /// Takes over the wanted order; what left stays a moment longer, to shrink away.
    fn update(&mut self, wanted: Vec<Item>) {
        let mut old = std::mem::take(&mut self.shown);
        let mut next: Vec<Shown> = wanted.into_iter().map(|item| Shown { item, gone: false }).collect();
        for (i, s) in old.drain(..).enumerate() {
            if !next.iter().any(|n| n.item == s.item) { let at = i.min(next.len()); next.insert(at, Shown { gone: true, ..s }); }
        }
        self.shown = next;
    }
}

impl View for Dock {
    fn live(&self, cx: &Cx) -> bool { cx.screens.iter().any(|s| s.covered) && !cx.open.contains(&Panel::Overview) }

    /// On a program: opened with it. On the bin: thrown away. Between them a program finds a place of its own.
    fn files(&mut self, at: Vec2, files: Vec<std::path::PathBuf>, cx: &mut Cx) {
        let item = self.places.iter().find(|p| at.x >= p.1 && at.x < p.1 + p.2).map(|p| p.0.clone());
        let program = |f: &std::path::PathBuf| program(f);
        match item {
            // The stage leaves alone what belongs to the user.
            Some(Item::Own("own:bin")) => if !crate::host::on_stage() { zei_shell::apps::to_bin(&files, 0) },
            Some(Item::App(_)) if crate::host::on_stage() && !files.iter().all(program) => {}
            Some(Item::App(a)) if !files.iter().all(program) => match cx.apps.by_id(&a) {
                Some(app) => zei_shell::apps::open_with(app, &files, cx.elevated),
                None => if let Some(p) = a.strip_prefix("path:") { let app = zei_shell::App { id: a.clone(), target: Some(p.into()), ..Default::default() }; zei_shell::apps::open_with(&app, &files, cx.elevated); },
            },
            _ => {
                let pins = cx.settings.dock_pins.get_or_insert_default();
                // Where they were let go of, among those that stay.
                let mut place = place_among(&self.places, pins, at.x);
                for f in files.iter().filter(|f| program(f)) {
                    let real = if f.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) { zei_shell::apps::plain_link(f).unwrap_or_else(|| f.clone()) } else { f.clone() };
                    let id = cx.apps.by_path(&real).map_or_else(|| format!("path:{}", real.display()), |a| a.id.clone());
                    // One that is there already comes to this place.
                    if let Some(old) = pins.iter().position(|p| p.eq_ignore_ascii_case(&id)) { pins.remove(old); if old < place { place -= 1; } }
                    place = place.min(pins.len());
                    pins.insert(place, id);
                    place += 1;
                }
                cx.save();
            }
        }
    }

    fn draw(&mut self, ui: &mut Ui, cx: &mut Cx, room: Room) -> Option<Rect> {
        // With more in it than the screen is wide everything is a little smaller.
        let (lines, icons) = self.shown.iter().filter(|s| !s.gone).fold((0.0, 0.0), |n, s| if matches!(s.item, Item::Line(_)) { (n.0 + 1.0, n.1) } else { (n.0, n.1 + 1.0) });
        let fits = (room.w - 36.0) / (icons * 1.13 + lines * 0.28 + 0.34);
        let size = ui.spring(id("dock size"), cx.settings.dock_size.min(fits.floor()).max(20.0), Feel::SMOOTH);
        let (gap, pad, margin) = ((size * 0.13).round(), (size * 0.17).round(), 8.0);
        let height = size + pad * 2.0;
        let floor = room.h - margin - pad; // where the icons stand
        if self.carried.is_none() { self.update(Self::wanted(cx, room.screen)); }

        // At rest: how wide everything is, and where it stands.
        // Out of the way when the user wants it so; the lowest line of the screen brings it back.
        let (cover, out) = cx.screens.get(room.screen).map_or((false, false), |s| (s.covered, s.dock_out));
        let aside = match cx.dock_hides() { Hide::Never => false, Hide::Covered => cover, Hide::Always => true };
        let busy = out || ui.inside() || self.carried.is_some() || [Panel::Preview, Panel::Menu, Panel::Launcher].iter().any(|p| cx.open.contains(p));
        if busy || !aside { self.rest = None; }
        let hidden = aside && !busy && { let since = *self.rest.get_or_insert_with(Instant::now); let ms = since.elapsed().as_millis() as u64; if ms < 450 && self.started { cx.redraw_in(460 - ms); false } else { true } };
        let away = ui.spring(id("dock away"), hidden as u8 as f32, Feel::new(0.36, 1.0));
        let away = away.max(1.0 - room.open);
        if away > 0.001 { ui.translate(0.0, away * (height + margin + 24.0)); }
        let still_opening = !self.started;
        self.started = true;
        let widths: Vec<f32> = self.shown.iter().map(|s| {
            let full = if matches!(s.item, Item::Line(_)) { gap * 2.0 + 1.0 } else { size + gap };
            let from = if still_opening { 1.0 } else { 0.0 };
            full * ui.spring_from(id(("dock w", s.item.key())), from, if s.gone { 0.0 } else { 1.0 }, Feel::SMOOTH).max(0.0)
        }).collect();
        let total: f32 = widths.iter().sum();
        let start = (room.w - total) / 2.0;

        // Icons near the pointer grow, and push the others aside so that the one under it stays under it.
        let mouse = ui.mouse();
        let bed = rect(start - pad, room.h - margin - height, total + pad * 2.0, height + margin);
        let near = ui.inside() && mouse.x > bed.x - size * 0.5 && mouse.x < bed.right() + size * 0.5 && mouse.y > bed.y - if ui.s.hot.is_some() { size * 0.6 } else { 0.0 };
        let swell = ui.spring(id("dock swell"), near as u8 as f32, Feel::new(0.26, 0.92)) * cx.settings.dock_magnify;
        let at = if near { mouse.x } else { ui.spring(id("dock at"), mouse.x, Feel::FOLLOW) };
        let at = ui.spring(id("dock at"), at, Feel::new(0.07, 1.0));
        let reach = size * 2.7;
        let mut left = start;
        let mut grown: Vec<f32> = vec![];
        let mut push = 0.0;
        for (s, w) in self.shown.iter().zip(&widths) {
            let d = ((at - (left + w / 2.0)).abs() / reach).min(1.0);
            let k = if matches!(s.item, Item::Line(_)) { 1.0 } else { 1.0 + swell * 0.5 * (1.0 + (d * std::f32::consts::PI).cos()) };
            push += w * (k - 1.0) * ((at - left) / w.max(0.01)).clamp(0.0, 1.0);
            grown.push(k);
            left += w;
        }
        let wide: f32 = widths.iter().zip(&grown).map(|(w, k)| w * k).sum();
        let x0 = start - push;

        let body = rect(x0 - pad + gap * 0.0, room.h - margin - height, wide + pad * 2.0, height);
        let mut glass = Glass::bar(Shape::new(body, height * 0.33), ui.dark);
        glass.tint = glass.tint.alpha(lerp(0.12, 0.72, cx.settings.glass_strength));
        if ui.inside() && swell > 0.01 { glass.glow = Some((mouse, 130.0, 0.055 * (swell / cx.settings.dock_magnify.max(0.01)))); }
        ui.glass(&glass);

        self.places = { let mut x = x0; self.shown.iter().zip(widths.iter().zip(&grown)).map(|(s, (w, k))| { let p = (s.item.clone(), x, w * k); x += w * k; p }).collect() };
        let mut x = x0;
        let mut label: Option<(String, f32, f32)> = None;
        let mut over: Option<(String, At)> = None;
        let mut rests: Option<String> = None;
        // How far a grown icon looks out of the dock: the preview stands above that too.
        let over_the_edge = (size * cx.settings.dock_magnify - pad).max(0.0);
        let (ink, line) = (ui.ink(), ui.line_soft());
        let count = self.shown.len();
        for i in 0..count {
            let (w, k) = (widths[i], grown[i]);
            let cell = w * k;
            let item = self.shown[i].item.clone();
            let present = (w / (size + gap)).clamp(0.0, 1.0);
            if let Item::Line(_) = item {
                ui.round(rect(x + cell / 2.0 - 0.5, floor - size * 0.88, 1.0, size * 0.76), 0.5, line.fade((w / (gap * 2.0 + 1.0)).min(1.0)));
                x += cell;
                continue;
            }
            let key = item.key();
            let big = size * k * present;
            let mut r = rect(x + (cell - big) / 2.0, floor - big, big, big);
            let hit = rect(x, floor - big - pad, cell, big + pad * 2.0 + margin);
            let t = if self.shown[i].gone { Default::default() } else { ui.touch(id(("dock", &key)), hit) };

            let name = |cx: &Cx| match &item { Item::App(a) => cx.app_name(a), Item::Own("own:apps") => crate::tr("Uygulamalar", "Apps").into(), Item::Own("own:downloads") => crate::tr("İndirilenler", "Downloads").into(), _ => crate::tr("Geri Dönüşüm Kutusu", "Recycle Bin").into() };
            if ui.is_heard() { ui.call(id(("dock", &key)), name(cx)); }
            let app = if let Item::App(a) = &item { Some(a.clone()) } else { None };
            let open: Vec<isize> = app.as_deref().map(|a| cx.windows.of(a).map(|w| w.hwnd).collect()).unwrap_or_default();
            let active = open.contains(&cx.windows.active);
            let calls = open.iter().any(|h| cx.windows.flashing.contains(h));

            // Hopping while it starts, or once when it wants attention.
            if let Some(app) = &app && let Some(since) = cx.launching.get(app).copied() {
                let t = since.elapsed().as_secs_f32();
                if t > 6.0 || (!open.is_empty() && t > 0.35) && (t / 0.42).fract() > 0.9 { cx.launching.remove(app); }
                else if cx.settings.dock_bounce && !ui.still { r.y -= (t / 0.42 * std::f32::consts::PI).sin().abs() * size * 0.34 * (1.0 - t / 7.0); ui.moving = true; }
            }
            let sink = ui.spring(id(("dock sink", &key)), t.held as u8 as f32, Feel::QUICK);
            let r = r.scaled(1.0 - 0.07 * sink);

            // Carrying an icon: along the dock it finds a new place, far above it is let go of.
            if let (Some(app), Some(_)) = (&app, t.drag) {
                self.carried = Some((app.to_lowercase(), mouse));
            }
            let carried = self.carried.as_ref().is_some_and(|c| c.0 == key);
            if !carried { draw_item(ui, cx, &item, r, 1.0 - 0.28 * sink); }
            if let Some(app) = &app {
                let n = cx.news_of(app, active);
                let on = ui.spring(id(("dock news", &key)), (n > 0 && !carried) as u8 as f32, Feel::new(0.24, 0.62));
                if on > 0.02 { badge(ui, vec2(r.right() - r.w * 0.09, r.y + r.w * 0.09), r.w, n, on); }
            }

            if !open.is_empty() || calls {
                let on = ui.spring(id(("dock on", &key)), active as u8 as f32, Feel::SMOOTH).max(0.0);
                let c = if calls { rgb(0xFF9F0A) } else { ink.alpha(lerp(0.62, 0.95, on)) };
                let w = lerp(4.0, 14.0, on);
                ui.round(rect(x + cell / 2.0 - w / 2.0, floor + pad / 2.0 - 1.5, w, 4.0), 2.0, c.fade(present));
            }

            if t.hot && self.carried.is_none() && cx.brought.is_none() {
                label = Some((name(cx), x + cell / 2.0, r.y.min(floor - big)));
                rests = app.clone();
                if let Some(a) = &app && !open.is_empty() && cx.settings.dock_previews && !cx.open.contains(&Panel::Menu) && self.quiet != rests && !ui.s.is_held() { over = Some((a.clone(), room.desktop(vec2(x + cell / 2.0, body.y - 6.0 - over_the_edge)))); }
            }
            if t.right { crate::bar::item_menu(cx, app.as_deref(), &key, room.desktop(vec2(x + cell / 2.0, body.y - 8.0))); }
            // A press that slipped a little is a click, not an icon carried nowhere.
            let slipped = t.dropped && (mouse - ui.pressed_at()).length() < (size * 0.4).max(12.0);
            if t.click || slipped {
                rests = app.clone(); (self.over, self.carried, self.quiet) = (None, None, app.clone()); cx.act(Action::Hide(Panel::Preview));
                // Many click twice out of habit: the second click would put the window away again, or open another.
                if self.clicked.as_ref().is_none_or(|c| c.0 != key || c.1.elapsed() > TWICE) { self.clicked = Some((key.clone(), Instant::now())); self.click(&item, &open, cx, room); }
            }
            if t.middle && let Some(a) = &app { if cx.settings.middle_closes && !open.is_empty() { for h in &open { cx.act(Action::Close(*h)); } } else { cx.launch(a); } }
            if t.wheel != 0.0 && open.len() > 1 {
                let now = open.iter().position(|h| *h == cx.windows.active).unwrap_or(0) as i32;
                let next = (now + if t.wheel > 0.0 { -1 } else { 1 }).rem_euclid(open.len() as i32);
                cx.act(Action::Activate(open[next as usize]));
            }
            if t.dropped && !slipped { self.drop(&key, mouse, body, x0, &widths, &grown, cx); }
            x += cell;
        }
        if rests != self.quiet { self.quiet = None; }
        self.shown.retain(|s| !s.gone || ui.spring(id(("dock w", s.item.key())), 0.0, Feel::SMOOTH) > 0.01);

        if let Some((key, _)) = &self.carried {
            let item = self.shown.iter().find(|s| &s.item.key() == key).map(|s| s.item.clone());
            if let Some(item) = item {
                let r = Rect::centered(mouse, size * 1.12, size * 1.12);
                let away = body.y - mouse.y > size;
                draw_item(ui, cx, &item, r, 1.0);
                if away { label = Some((crate::tr("Kaldır", "Remove").into(), mouse.x, r.y)); }
                self.make_room(key.clone(), mouse, x0, &widths, &grown);
            }
            if !ui.s.is_held() { self.carried = None; }
            ui.moving = true;
        }

        // Resting on a running program shows its windows; moving to the next one shows those at once.
        let shown = cx.open.contains(&Panel::Preview);
        match over {
            Some((app, at)) => {
                self.left = None;
                if self.over.as_ref().is_none_or(|o| o.0 != app) { self.over = Some((app.clone(), Instant::now())); }
                let waited = self.over.as_ref().map_or(0, |o| o.1.elapsed().as_millis() as u64);
                if cx.preview.as_ref().is_some_and(|p| p.0 == app) && shown { label = None; }
                else if shown && waited > 90 || waited > 420 { cx.preview = Some((app, at)); cx.act(Action::Show(Panel::Preview, at)); label = None; }
                else { cx.redraw_in(if shown { 95 } else { 430 } - waited.min(90)); }
            }
            None => {
                self.over = None;
                if shown && !cx.preview_held {
                    let since = *self.left.get_or_insert_with(Instant::now);
                    if since.elapsed().as_millis() > 220 { cx.act(Action::Hide(Panel::Preview)); self.left = None; } else { cx.redraw_in(230); }
                } else { self.left = None; }
            }
        }

        // Files dragged over it: what letting go of them does here.
        if let Some(files) = cx.brought.as_ref().filter(|_| near) {
            let programs = !files.is_empty() && files.iter().all(|f| program(f));
            let on = self.places.iter().find(|p| mouse.x >= p.1 && mouse.x < p.1 + p.2).map(|p| p.0.clone());
            let words = match on {
                Some(Item::Own("own:bin")) => Some(crate::tr("Çöpe at", "Throw away").to_owned()),
                Some(Item::App(a)) if !programs && !files.is_empty() => Some(format!("{} {}", cx.app_name(&a), crate::tr("ile aç", "opens it"))),
                _ => programs.then(|| crate::tr("Dock'a ekle", "Add to the dock").to_owned()),
            };
            label = words.map(|w| (w, mouse.x, floor - size * 1.2));
            cx.redraw_in(200);
        }

        // The name over the icon, on its own drop of glass.
        let on = ui.spring_from(id("dock label"), 0.0, label.is_some() as u8 as f32, Feel::new(0.2, 1.0));
        if let Some((name, cx_, top)) = label {
            let style = TextStyle::new(13.0, 550).color(ink).center();
            let w = (ui.measure(&name, &style).x + 24.0).min(420.0);
            let cx_ = ui.spring(id("dock label x"), cx_, Feel::new(0.12, 1.0)); let cx_ = within(cx_, w / 2.0 + 4.0, room.w - w / 2.0 - 4.0);
            let top = ui.spring(id("dock label y"), top, Feel::new(0.12, 1.0));
            let r = rect(cx_ - w / 2.0, top - 42.0, w, 28.0);
            ui.save();
            ui.fade(on);
            let dark = ui.dark;
            ui.glass(&Glass { shadow: 0.22, shadow_soft: 14.0, shadow_down: 4.0, ..Glass::panel(Shape::capsule(r), dark) });
            ui.text(&name, r, &style);
            ui.restore();
        }

        // Only the dock itself takes the pointer while it rests; more while it swells or something is carried.
        let above = if near || swell > 0.01 || self.carried.is_some() { size * cx.settings.dock_magnify + 60.0 + if self.carried.is_some() { room.h } else { 0.0 } } else { 3.0 };
        if away > 0.6 { return Some(rect(0.0, room.h - 2.0, room.w, 2.0)); }
        let r = body.inset_xy(-34.0, 0.0);
        Some(rect(r.x, r.y - above, r.w, r.h + above + margin).intersect(&rect(0.0, 0.0, room.w, room.h)))
    }
}

/// The number of news at the corner of an icon.
fn badge(ui: &mut Ui, at: Vec2, icon: f32, n: usize, on: f32) {
    let text = if n > 99 { "99+".to_owned() } else { n.max(1).to_string() };
    let h = (icon * 0.36).max(15.0) * on;
    let style = TextStyle::new(h * 0.66, 700).color(CREAM).center();
    let r = Rect::centered(at, (ui.measure(&text, &style).x + h * 0.52).max(h), h);
    ui.round(r.inset(-1.0), h / 2.0 + 1.0, BLACK.alpha(0.16));
    ui.round(r, h / 2.0, crate::widgets::RED);
    ui.text(&text, r, &style);
}

fn draw_item(ui: &mut Ui, cx: &mut Cx, item: &Item, r: Rect, light: f32) {
    match item {
        Item::Own(name) => { crate::icons::draw_own(ui, name, r); }
        Item::App(app) => match cx.icon(app) {
            Some(image) => ui.image(&image, r, 1.0, 0.0),
            None => ui.squircle(r, r.w * 0.225, CREAM.alpha(0.14)),
        },
        Item::Line(_) => {}
    }
    if light < 0.995 { ui.squircle(r, r.w * 0.225, BLACK.alpha(1.0 - light)); }
}

impl Dock {
    fn click(&mut self, item: &Item, open: &[isize], cx: &mut Cx, room: Room) {
        match item {
            Item::App(app) => match open {
                [] => cx.launch(app),
                [one] if *one == cx.windows.active => cx.act(Action::Minimize(*one)),
                many => {
                    // The window used last; when the program is already in front, the next one behind it.
                    let recent: Vec<isize> = cx.windows.recent.iter().copied().filter(|h| many.contains(h)).collect();
                    let pick = if recent.first() == Some(&cx.windows.active) { recent.last() } else { recent.first() };
                    if let Some(h) = pick.or(many.first()) { cx.act(Action::Activate(*h)); }
                }
            },
            Item::Own("own:downloads") => cx.act(Action::Open("shell:Downloads".into())),
            Item::Own("own:bin") => cx.act(Action::Open("shell:RecycleBinFolder".into())),
            Item::Own("own:apps") => { let at = cx.middle_of(room.screen); cx.act(Action::Toggle(Panel::Launcher, at)); }
            _ => {}
        }
    }

    /// While carried, the icon's place in the row follows the pointer.
    fn make_room(&mut self, key: String, mouse: Vec2, x0: f32, widths: &[f32], grown: &[f32]) {
        let Some(from) = self.shown.iter().position(|s| s.item.key() == key) else { return };
        let mut x = x0;
        for (i, (w, k)) in widths.iter().zip(grown).enumerate() {
            let cell = w * k;
            if mouse.x >= x && mouse.x < x + cell && i != from && i > 0 && matches!(self.shown.get(i).map(|s| &s.item), Some(Item::App(_) | Item::Line(0))) {
                // Only once the pointer is past the middle, or the two would change places forever.
                if (i > from && mouse.x > x + cell * 0.5) || (i < from && mouse.x < x + cell * 0.5) {
                    let s = self.shown.remove(from);
                    self.shown.insert(i, s);
                }
                break;
            }
            x += cell;
        }
    }

    fn drop(&mut self, key: &str, mouse: Vec2, body: Rect, _: f32, _: &[f32], _: &[f32], cx: &mut Cx) {
        self.carried = None;
        let mut pins = vec![];
        for s in &self.shown {
            match &s.item {
                Item::App(a) => if !s.gone { pins.push(a.clone()); },
                Item::Line(_) => break,
                _ => {}
            }
        }
        if body.y - mouse.y > cx.settings.dock_size { pins.retain(|p| p.to_lowercase() != key); }
        cx.settings.dock_pins = Some(pins);
        cx.act(Action::Save);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_finds_the_place_it_is_let_go_of() {
        let app = |a: &str| Item::App(a.into());
        let places = [(Item::Own("own:apps"), 0.0, 50.0), (app("Files"), 50.0, 50.0), (app("Browser"), 100.0, 50.0), (Item::Line(0), 150.0, 10.0), (app("Editor"), 160.0, 50.0), (Item::Own("own:bin"), 220.0, 50.0)];
        let pins = ["files".to_owned(), "Browser".into()];
        assert_eq!([10.0, 60.0, 80.0, 120.0, 130.0, 155.0, 200.0, 260.0].map(|x| place_among(&places, &pins, x)), [0, 0, 1, 1, 2, 2, 2, 2]);
        assert!(program(std::path::Path::new(r"C:\a\Oyun.LNK")) && program(std::path::Path::new("x.url")) && !program(std::path::Path::new("notes.txt")) && !program(std::path::Path::new(r"C:\folder")));
    }
}
