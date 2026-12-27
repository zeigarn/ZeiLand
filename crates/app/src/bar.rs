// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The bar along the top: the program in front on the left, the state of the machine on the right, the island between.
use zei_core::{motion::Feel, *};
use zei_gfx::{Face, Glass, Shape, TextStyle, icon, mark};
use zei_shell::{tray::Press, windows as wins};

use crate::{cx::{Action, Cx, Panel, Room, View}, menu::Menu, time, tr, ui::{Touch, Ui, id}};

pub const HEIGHT: f32 = 30.0;
const GLIDE: Feel = Feel::new(0.26, 0.95);

#[derive(Default)]
pub struct Bar { /** The sign being moved along the bar, where its middle was, and how far it is from there. */ moved: Option<(&'static str, f32, f32)>, /** Where each sign stood last. */ homes: std::collections::HashMap<&'static str, f32>, app: String, all_tray: bool, rest: Option<std::time::Instant> }

struct Ink { main: Color, shade: Color }

/// A place on the bar that lights up under the pointer, like Apple's menu bar.
fn spot(ui: &mut Ui, key: &str, r: Rect, open: bool) -> Touch {
    let k = id(("bar", key));
    let t = ui.touch(k, rect(r.x, 0.0, r.w, HEIGHT));
    let on = ui.spring(k, if open { 1.0 } else if t.held { 0.8 } else if t.hot { 0.55 } else { 0.0 }, Feel::new(0.18, 1.0));
    if on > 0.01 { ui.round(rect(r.x, 3.0, r.w, HEIGHT - 6.0), (HEIGHT - 6.0) / 2.0, CREAM.alpha(0.22 * on)); }
    t
}

impl Ink {
    /// Text that stays readable on any picture: a soft shade under light letters.
    fn text(&self, ui: &mut Ui, s: &str, r: Rect, style: TextStyle) {
        ui.text(s, r.offset(0.0, 0.7), &style.color(self.shade));
        ui.text(s, r, &style.color(self.main));
    }
    fn icon(&self, ui: &mut Ui, g: char, at: Vec2, size: f32, face: Face) {
        ui.icon(g, vec2(at.x, at.y + 0.7), size, self.shade, face);
        ui.icon(g, at, size, self.main, face);
    }
}

impl View for Bar {
    fn live(&self, _: &Cx) -> bool { false }
    /// The whole bar is easier to meet than the island in its middle.
    fn files(&mut self, _: Vec2, files: Vec<std::path::PathBuf>, cx: &mut Cx) { crate::shelf::add(cx, files); }

    fn draw(&mut self, ui: &mut Ui, cx: &mut Cx, room: Room) -> Option<Rect> {
        // Over a page, a film or a window that reaches up here there is no telling what is behind the letters.
        let ground = cx.settings.bar_glass || cx.screens.get(room.screen).is_some_and(|s| s.full) || cx.topped == Some(room.screen);
        let bright = cx.screens.get(room.screen).is_some_and(|s| s.bright_top) && !ground;
        let ink = if bright { Ink { main: INK, shade: CREAM.alpha(0.25) } } else { Ink { main: CREAM, shade: BLACK.alpha(0.38) } };
        // Out of the way when the user wants it so; the highest line of the screen brings it back.
        let out = cx.screens.get(room.screen).is_some_and(|s| s.bar_out);
        let busy = out || ui.inside() || [Panel::Menu, Panel::Control, Panel::Centre].iter().any(|p| cx.open.contains(p));
        if busy || cx.bar_hides() == settings::Hide::Never { self.rest = None; }
        let hidden = cx.bar_hides() != settings::Hide::Never && !busy && { let ms = self.rest.get_or_insert_with(std::time::Instant::now).elapsed().as_millis() as u64; if ms < 600 { cx.redraw_in(610 - ms); } ms >= 600 };
        let away = ui.spring(id("bar away"), hidden as u8 as f32, Feel::new(0.34, 1.0));
        if away > 0.995 && hidden { return Some(rect(0.0, 0.0, room.w, 2.0)); }
        let away = away.max(1.0 - room.open);
        if away > 0.001 { ui.translate(0.0, -away * (HEIGHT + 6.0)); }
        if ground {
            let dark = ui.dark;
            ui.glass(&Glass { rim: 0.0, thickness: 0.0, shadow: 0.16, shadow_soft: 10.0, shadow_down: 2.0, blur: 4.0, ..Glass::panel(Shape { rect: rect(-60.0, -60.0, room.w + 120.0, HEIGHT + 60.0), radius: 1.0, exponent: 2.0 }, dark) });
        }
        let y = HEIGHT / 2.0;
        let line = |x: f32, w: f32| rect(x, 0.0, w, HEIGHT);

        // What the island covers is no place for anything.
        let island = cx.island_span(room.screen).map(|s| ((s.0 - room.area.x) / room.scale - 6.0, (s.1 - room.area.x) / room.scale + 6.0));

        // ---- Left: our menu, the program in front ----
        let mut x = 10.0;
        let open = cx.open.contains(&Panel::Menu);
        let r = line(x, 38.0);
        let t = spot(ui, "zei", r, false);
        ui.call(id(("bar", "zei")), "ZeiLand");
        let at = vec2(r.cx(), y);
        ui.ring_sign(vec2(at.x, at.y + 0.7), 12.0, mark::SMALL, ink.shade, ink.shade, 1.0);
        ui.ring_sign(at, 12.0, mark::SMALL, ink.main, mark::LIGHT, 1.0);
        if t.click || t.right { system_menu(cx, room.desktop(vec2(r.x + 110.0, HEIGHT + 4.0))); }
        x += r.w + 2.0;

        let front = cx.windows.get(cx.windows.active).filter(|w| w.screen == cx.screens.get(room.screen).map_or(0, |s| s.info.handle)).cloned();
        let name = front.as_ref().map(|w| cx.app_name(&w.app)).unwrap_or_else(|| tr("Masaüstü", "Desktop").into());
        if self.app != name { self.app = name.clone(); }
        if cx.settings.bar_app_name {
            let style = TextStyle::new(13.5, 700);
            let most = island.map_or(240.0, |i| (i.0 - x - 20.0).clamp(40.0, 240.0));
            let w = ui.measure(&name, &style).x.min(most) + 20.0;
            let r = line(x, w);
            let t = spot(ui, "app", r, false);
            ink.text(ui, &name, rect(r.x + 10.0, 0.0, w - 18.0, HEIGHT), style);
            if (t.click || t.right) && !open && let Some(w) = &front { app_menu(cx, &w.app, Some(w.hwnd), room.desktop(vec2(r.x + 110.0, HEIGHT + 4.0)), false); }
            x += w + 2.0;
            if let Some(w) = &front && w.title != name {
                let style = TextStyle::new(13.0, 480);
                let room_left = (room.w / 2.0 - 260.0 - x).min(island.map_or(f32::MAX, |i| i.0 - x - 8.0)).max(0.0);
                let wide = (ui.measure(&w.title, &style).x + 4.0).min(room_left);
                if wide > 60.0 { ui.save(); ui.fade(0.82); ink.text(ui, &w.title, line(x + 4.0, wide), style); ui.restore(); }
            }
        }

        // ---- Right, from the edge inwards, as far as the island or what stands on the left ----
        let limit = island.filter(|i| i.1 < room.w - 260.0).map_or(x + 12.0, |i| i.1.max(x + 12.0));
        let now = time::now();
        cx.redraw_in(now.ms_to_next(cx.settings.bar_seconds));
        let mut x = room.w - 10.0;
        if cx.settings.bar_desktop {
            let r = line(room.w - 12.0, 12.0);
            let t = spot(ui, "desktop", r, false);
            ui.call(id(("bar", "desktop")), tr("Masaüstünü göster", "Show desktop"));
            if t.hot { cx.tip(tr("Masaüstünü göster", "Show desktop"), room.desktop(vec2(r.right() - 60.0, HEIGHT))); }
            ui.fill(rect(r.x, 8.0, 1.0, HEIGHT - 16.0), ink.main.fade(0.45));
            if t.click { crate::services::command(cx, "desktop"); }
            x -= 6.0;
        }
        let clock = if cx.settings.bar_date { format!("{}  {}", now.date_short(), now.clock(cx.settings.bar_seconds)) } else { now.clock(cx.settings.bar_seconds) };
        let style = TextStyle::new(13.5, 600).tabular();
        let w = ui.measure(&clock, &style).x + 20.0;
        let r = line(x - w, w);
        let t = spot(ui, "clock", r, cx.open.contains(&Panel::Centre));
        ink.text(ui, &clock, r, style.center());
        if t.click { cx.act(Action::Toggle(Panel::Centre, room.desktop(vec2(r.right(), HEIGHT)))); }
        x -= w + 2.0;

        let r = line(x - 34.0, 34.0);
        let t = spot(ui, "control", r, cx.open.contains(&Panel::Control));
        ui.call(id(("bar", "control")), tr("Denetim merkezi", "Control centre"));
        ink.icon(ui, icon::SLIDERS_HORIZONTAL, vec2(r.cx(), y), 16.5, Face::IconFill);
        if t.click { cx.act(Action::Toggle(Panel::Control, room.desktop(vec2(r.right(), HEIGHT)))); }
        x -= r.w + 2.0;

        let b = &cx.settings;
        if b.bar_stats || b.bar_graphics || b.bar_memory || b.bar_disk || b.bar_speed { cx.services.want_stats(); }
        if b.bar_limits { crate::plans::want(cx); }
        if cx.settings.bar_github { crate::github::want(cx); }
        let style = TextStyle::new(12.5, 600).tabular();
        let small = TextStyle::new(9.5, 640).tabular();
        let mut signs: Vec<(crate::services::Status, f32)> = crate::services::status(cx).into_iter().map(|s| {
            // Shares and speeds keep their width, or everything beside them would tremble.
            let w = match &s.two {
                Some(_) => ui.measure("↓ 88,8 MB/sn", &small).x + 12.0,
                None if !s.rings.is_empty() => s.rings.len() as f32 * 19.0 + 11.0,
                None if s.text.is_empty() => 30.0,
                None => { let w = ui.measure(&s.text, &style).x; let w = if s.text.starts_with('%') { w.max(ui.measure("%88", &style).x) } else { w }; w + if s.glyph.is_some() { 36.0 } else { 16.0 } }
            };
            (s, w)
        }).collect();
        // One that is moved goes where its middle lies among the others.
        if let Some((key, from, by)) = self.moved && let Some(i) = signs.iter().position(|s| s.0.key == key) {
            let one = signs.remove(i);
            let (mut at, mut to) = (x, 0);
            for s in &signs { if at - s.1 / 2.0 > from + by { to += 1; } at -= s.1 + 1.0; }
            signs.insert(to, one);
            let mut all = crate::services::order(&cx.settings.bar_order);
            crate::services::reorder(&mut all, &signs.iter().map(|s| s.0.key).collect::<Vec<_>>());
            cx.settings.bar_order = all.iter().map(|s| s.to_string()).collect();
        }
        let arrow = if cx.tray.is_empty() { 0.0 } else { 27.0 };
        for (s, w) in signs {
            // On a small screen those farthest from the clock have no room; the user puts them in order.
            if x - w < limit + arrow && self.moved.is_none() { continue; }
            let (slide, home) = (id(("bar slide", s.key)), x - w);
            let mine = self.moved.filter(|m| m.0 == s.key);
            // They glide only while one is moved and when it is let go; a wider text moves its neighbours at once.
            let before = self.homes.insert(s.key, home).unwrap_or(home);
            if let Some((_, from, by)) = mine { ui.place(slide, from + by - w / 2.0 - home); }
            else if self.moved.is_some() && (before - home).abs() > 0.5 { let off = ui.spring(slide, 0.0, GLIDE); ui.place(slide, off + before - home); }
            let r = line(home + if mine.is_some() { ui.value(slide) } else { ui.spring(slide, 0.0, GLIDE) }, w);
            let t = spot(ui, s.key, r, false);
            if ui.is_heard() { ui.call(id(("bar", s.key)), s.called()); }
            if let Some(g) = s.glyph { ink.icon(ui, g, vec2(r.x + 15.0, y), 16.0, Face::IconFill); }
            for (i, v) in s.rings.iter().enumerate() {
                let at = vec2(r.x + 15.0 + i as f32 * 19.0, y);
                ui.arc(vec2(at.x, at.y + 0.7), 6.0, 2.6, 0.0, 1.0, ink.shade.fade(0.6));
                ui.arc(at, 6.0, 2.6, 0.0, 1.0, ink.main.fade(0.28));
                ui.arc(at, 6.0, 2.6, 0.0, *v, if *v <= 0.25 { crate::plans::colour(*v) } else { ink.main });
            }
            if let Some([up, down]) = &s.two { for (t, y) in [(up, 4.0), (down, 15.0)] { ink.text(ui, t, rect(r.x + 6.0, y, w - 12.0, 12.0), small.right()); } }
            else if !s.text.is_empty() { ink.text(ui, &s.text, rect(r.x + if s.glyph.is_some() { 26.0 } else { 8.0 }, 0.0, w, HEIGHT), style); }
            if let Some(d) = t.drag.filter(|d| mine.is_some() || d.x.abs() > 8.0) { self.moved = Some((s.key, mine.map_or(r.cx(), |m| m.1), d.x)); }
            else if mine.is_some() { self.moved = None; cx.save(); }
            if t.click || t.right || t.wheel != 0.0 { crate::services::pressed(cx, s.key, t, room.desktop(vec2(r.right(), HEIGHT))); }
            x -= w + 1.0;
        }

        // Other programs' icons: the chosen ones, all of them behind the arrow.
        if !cx.tray.is_empty() {
            let icons = cx.tray.clone();
            let pinned = cx.settings.tray_pinned.clone();
            // With no room for all of them they come as a list.
            let fits = x - 26.0 - icons.len() as f32 * 28.0 >= limit;
            self.all_tray &= fits;
            let r = line(x - 24.0, 24.0);
            let t = spot(ui, "more", r, self.all_tray);
            ui.call(id(("bar", "more")), tr("Gizli simgeler", "Hidden icons"));
            ui.is_on(id(("bar", "more")), self.all_tray);
            let turn = ui.spring(id("tray open"), self.all_tray as u8 as f32, Feel::SMOOTH);
            ink.icon(ui, if self.all_tray { icon::CARET_RIGHT } else if fits { icon::CARET_LEFT } else { icon::CARET_DOWN }, vec2(r.cx(), y), 11.0, Face::IconBold);
            if t.click { if fits { self.all_tray = !self.all_tray; } else { tray_menu(cx); } }
            x -= 26.0;
            let right = x;
            for i in icons.iter().rev() {
                let kept = pinned.contains(&i.key);
                let on = if kept { 1.0 } else { turn };
                if on < 0.02 { continue; }
                let w = 28.0 * on;
                if x - w < limit { break; }
                let r = line(x - w, w);
                let key = format!("tray {}", i.key);
                let t = spot(ui, &key, r, false);
                ui.call(id(("bar", key.as_str())), &i.tip);
                let picture = i.picture.clone();
                let name = format!("tray:{}:{}", i.key, i.changed);
                if !cx.has_picture(&name) { cx.forget_pictures(&format!("tray:{}:", i.key)); }
                if let Some(img) = cx.picture(&name, move || picture) {
                    ui.save();
                    ui.fade(on);
                    ui.image(&img, Rect::centered(vec2(r.cx(), y), 16.0, 16.0), 1.0, 0.0);
                    ui.restore();
                }
                let at = room.desktop(vec2(r.cx(), HEIGHT));
                let (px, py) = (at.x as i32, at.y as i32);
                if t.click { i.press(Press::Left, px, py); }
                if t.middle { i.press(Press::Middle, px, py); }
                // The program's own menu; with Shift ours.
                if t.right { if zei_shell::keys::shift_held() { own_tray_menu(cx, i, at); } else { i.press(Press::Right, px, py); } }
                if t.hot && !i.tip.is_empty() { cx.tip(&i.tip, at); }
                x -= w;
            }
            // Programs that open something at their icon ask where it is.
            let (a, b) = (room.desktop(vec2(x.min(right - 28.0), 0.0)), room.desktop(vec2(right, HEIGHT)));
            cx.tray_place = rect(a.x, a.y, b.x - a.x, b.y - a.y);
        }
        Some(rect(0.0, 0.0, room.w, HEIGHT + if ground { 10.0 } else { 0.0 }))
    }
}

fn tray_name(i: &zei_shell::tray::TrayIcon) -> String { i.tip.lines().next().map(str::trim).filter(|t| !t.is_empty()).map_or_else(|| tr("Adı yok", "No name").to_owned(), |t| t.chars().take(48).collect()) }

/// What we can do with the icon of a program in the background.
fn own_tray_menu(cx: &mut Cx, i: &zei_shell::tray::TrayIcon, at: crate::cx::At) {
    let (key, kept, owner) = (i.key.clone(), cx.settings.tray_pinned.contains(&i.key), i.owner);
    let mut m = Menu::new(false).head(tray_name(i)).item(if kept { icon::PUSH_PIN_SLASH } else { icon::PUSH_PIN }, if kept { tr("Çubukta durmasın", "Not always on the bar") } else { tr("Çubukta dursun", "Always on the bar") }, move |cx| {
        if kept { cx.settings.tray_pinned.retain(|p| *p != key); } else { cx.settings.tray_pinned.push(key); }
        cx.save();
    });
    if let Some(pid) = wins::process_of(owner) { m = m.rule().danger(icon::STOP, tr("Programı sonlandır", "End the program"), move |_| wins::end_process(pid)); }
    m.open(cx, at);
}

/// The icons of programs in the background as a list, for the keyboard: Enter opens, the menu key shows the program's own menu.
pub fn tray_menu(cx: &mut Cx) {
    if cx.open.contains(&Panel::Menu) { return cx.act(Action::Hide(Panel::Menu)); }
    let at = cx.corner_of(cx.screen_in_use());
    let mut m = Menu::new(false).head(tr("Arka plandaki programlar", "Programs in the background"));
    for i in cx.tray.clone().iter() {
        let name = format!("tray:{}:{}", i.key, i.changed);
        let picture = i.picture.clone();
        let _ = cx.picture(&name, move || picture);
        let (a, b, x, y) = (i.clone(), i.clone(), at.x as i32 - 160, at.y as i32);
        m = m.tray(name, tray_name(i), move |_| a.press(Press::Left, x, y), move |_| b.press(Press::Right, x, y));
    }
    if cx.tray.is_empty() { m = m.item(icon::TRAY, tr("Hiçbiri yok", "There are none"), |_| {}); }
    m.open(cx, at);
}

/// The menu of a program: its windows, and what can be done with it.
pub fn app_menu(cx: &mut Cx, app: &str, front: Option<isize>, at: crate::cx::At, up: bool) {
    let app = app.to_owned();
    // Made anew because the answer came: it is not asked for again.
    let again = cx.menu_app.as_ref().is_none_or(|m| m.0 != app) || !cx.open.contains(&Panel::Menu);
    let name = cx.app_name(&app);
    let windows: Vec<(isize, String)> = cx.windows.of(&app).map(|w| (w.hwnd, w.title.clone())).collect();
    let program = cx.windows.of(&app).find_map(|w| w.program.clone()).or_else(|| cx.apps.by_id(&app).and_then(|a| a.target.clone()));
    let pinned = cx.settings.dock_pins.as_ref().is_some_and(|p| p.iter().any(|p| p.eq_ignore_ascii_case(&app)));
    let mut m = Menu::new(up);
    // What the program itself offers stands at the far end, so that nothing moves when it comes a moment later.
    if up { m = offers(cx, m, &app).rule(); }
    m = m.head(name);
    for (h, title) in windows.iter().take(12).cloned() {
        m = m.check(h == cx.windows.active, title, move |cx| cx.act(Action::Activate(h)));
    }
    m = m.rule();
    let a = app.clone();
    m = m.item(icon::PLUS, if windows.is_empty() { tr("Aç", "Open") } else { tr("Yeni pencere", "New window") }, move |cx| cx.launch(&a));
    if let Some(h) = front {
        m = m.item(icon::MINUS, tr("Simge durumuna küçült", "Minimise"), move |cx| cx.act(Action::Minimize(h)))
            .item(icon::CORNERS_OUT, tr("Büyüt / eski boyut", "Maximise / restore"), move |cx| cx.act(Action::Maximize(h)));
    }
    if let Some(h) = front.or(windows.first().map(|w| w.0)) { m = m.item(icon::ALARM, tr("Sonra hatırlat…", "Remind me later…"), move |cx| later_menu(cx, h, at, up)); }
    let a = app.clone();
    m = m.item(icon::SLIDERS, tr("Bu programa özel…", "For this program…"), move |cx| {
        cx.settings.programs.entry(a.clone()).or_default();
        cx.settings_program = Some(a);
        crate::settings_ui::open_at(cx, crate::settings_ui::Page::Windows);
    });
    if let Some(p) = program {
        let q = p.clone();
        m = m.item(icon::SHIELD, tr("Yönetici olarak aç", "Open as administrator"), move |cx| cx.act(Action::OpenAsAdmin(p)))
            .item(icon::FOLDER, tr("Dosya konumunu göster", "Show in folder"), move |cx| cx.act(Action::Reveal(q)));
    }
    let a = app.clone();
    m = m.item(if pinned { icon::PUSH_PIN_SLASH } else { icon::PUSH_PIN }, if pinned { tr("Dock'tan kaldır", "Remove from dock") } else { tr("Dock'ta tut", "Keep in dock") }, move |cx| {
        let pins = cx.settings.dock_pins.get_or_insert_default();
        if pinned { pins.retain(|p| !p.eq_ignore_ascii_case(&a)); } else { pins.push(a); }
        cx.save();
    });
    if cx.apps.by_id(&app).is_some() {
        let (a, first) = (app.clone(), cx.settings.start_pins.contains(&app));
        m = m.item(if first { icon::PUSH_PIN_SLASH } else { icon::PUSH_PIN }, if first { tr("Aramada başta durmasın", "Not first in the search") } else { tr("Aramada başta dursun", "First in the search") }, move |cx| {
            if first { cx.settings.start_pins.retain(|p| *p != a); } else { cx.settings.start_pins.push(a); }
            cx.save();
        });
    }
    if let Some(gone) = cx.apps.by_id(&app).filter(|a| a.id.contains('!') || a.target.is_some() || a.id.starts_with("steam://")).cloned() {
        if gone.id.contains('!') { m = m.item(icon::GEAR_SIX, tr("Uygulama ayarları", "App settings"), |cx| cx.act(Action::Open("ms-settings:appsfeatures".into()))); }
        m = m.item(icon::TRASH, tr("Bilgisayardan kaldır…", "Uninstall…"), move |cx| {
            let name = gone.name.clone();
            Menu::new(up).head(if crate::english() { format!("Uninstall {name}?") } else { format!("{name} kaldırılsın mı?") }).danger(icon::TRASH, tr("Kaldır", "Uninstall"), move |cx| {
                zei_shell::remove::start(gone, cx.elevated, || zei_shell::apps::open("ms-settings:appsfeatures", false));
            }).item(icon::ARROW_LEFT, tr("Vazgeç", "Cancel"), |_| {}).open(cx, at);
        });
    }
    if !windows.is_empty() {
        let all: Vec<isize> = windows.iter().map(|w| w.0).collect();
        let ending = wins::ending(all[0]);
        m = m.rule().item(icon::X, if all.len() > 1 { tr("Tüm pencereleri kapat", "Close all windows") } else { tr("Kapat", "Close") }, move |_| for h in all { wins::close(h) });
        if let Some(pid) = ending { m = m.danger(icon::STOP, tr("Zorla kapat", "Force quit"), move |_| wins::end_process(pid)); }
    }
    if !up { m = offers(cx, m.rule(), &app); }
    m.open(cx, at);
    cx.menu_app = Some((app.clone(), front, at, up));
    if again { cx.ask_jumps(&app); }
}

fn later_menu(cx: &mut Cx, h: isize, at: crate::cx::At, up: bool) {
    let mut m = Menu::new(up).head(tr("Pencereyi kaldır ve hatırlat", "Put away and remind"));
    let now = crate::time::now();
    let morning = (33 * 60 - (now.hour * 60 + now.minute) as u64 - 1) % 1440 + 1;
    for (minutes, turkish, english) in [(15, "15 dakika sonra", "In 15 minutes"), (60, "1 saat sonra", "In an hour"), (180, "3 saat sonra", "In 3 hours"), (morning, "Sabah 9'da", "At 9 in the morning")] {
        m = m.item(icon::CLOCK, tr(turkish, english), move |cx| crate::keep::put_off(cx, h, minutes));
    }
    m.open(cx, at);
}

/// Its own tasks, and the files opened with it last.
fn offers(cx: &Cx, mut m: Menu, app: &str) -> Menu {
    let Some((own, files)) = cx.jumps.get(app) else { return m };
    if !files.is_empty() {
        m = m.head(tr("Son açılanlar", "Recent"));
        for f in files.iter().cloned() {
            let app = app.to_owned();
            m = m.file(f.target.clone(), f.title, move |cx| match cx.apps.by_id(&app) {
                _ if crate::host::on_stage() => {}
                Some(a) => zei_shell::apps::open_with(a, &[f.target.into()], cx.elevated),
                None => cx.act(Action::Open(f.target)),
            });
        }
    }
    // Ours has that already.
    let own: Vec<_> = own.iter().filter(|j| !j.title.eq_ignore_ascii_case(tr("Yeni pencere", "New window"))).cloned().collect();
    if !own.is_empty() {
        m = m.head(tr("Görevler", "Tasks"));
        for j in own { m = m.item(None, j.title, move |cx| if !crate::host::on_stage() { zei_shell::apps::start(&j.target, &j.arguments, cx.elevated) }); }
    }
    m
}

/// The menu under our sign.
fn system_menu(cx: &mut Cx, at: crate::cx::At) {
    let open = |s: &'static str| move |cx: &mut Cx| cx.act(Action::Open(s.into()));
    Menu::new(false)
        .item(icon::INFO, tr("Bu bilgisayar hakkında", "About this PC"), open("ms-settings:about"))
        .item(icon::GEAR_SIX, tr("Windows ayarları", "Windows settings"), open("ms-settings:"))
        .item(icon::SLIDERS, tr("ZeiLand ayarları", "ZeiLand settings"), crate::services::open_settings)
        .rule()
        .item(icon::GAUGE, tr("Görev yöneticisi", "Task manager"), open("taskmgr.exe"))
        .item(icon::FOLDER, tr("Dosyalar", "Files"), open("shell:MyComputerFolder"))
        .rule()
        .item(icon::LOCK, tr("Kilitle", "Lock"), |_| crate::services::power("lock"))
        .item(icon::MOON, tr("Uyut", "Sleep"), |_| crate::services::power("sleep"))
        .item(icon::ARROW_CLOCKWISE, tr("Yeniden başlat", "Restart"), |cx| confirm_power(cx, "restart"))
        .item(icon::POWER, tr("Bilgisayarı kapat", "Shut down"), |cx| confirm_power(cx, "off"))
        .item(icon::SIGN_OUT, tr("Oturumu kapat", "Sign out"), |cx| confirm_power(cx, "sign-out"))
        .rule()
        .item(icon::X, tr("ZeiLand'ı kapat", "Quit ZeiLand"), |cx| cx.act(Action::Quit))
        .open(cx, at);
}

/// Work may be open: once more before the machine goes down.
pub fn confirm_power(cx: &mut Cx, what: &'static str) {
    let (question, yes) = match what {
        "restart" => (tr("Yeniden başlatılsın mı?", "Restart now?"), tr("Yeniden başlat", "Restart")),
        "sign-out" => (tr("Oturum kapatılsın mı?", "Sign out now?"), tr("Oturumu kapat", "Sign out")),
        _ => (tr("Bilgisayar kapatılsın mı?", "Shut down now?"), tr("Kapat", "Shut down")),
    };
    let mut at = cx.middle_of(cx.screen_in_use());
    at.y *= 0.8;
    Menu::new(false).head(question).danger(icon::POWER, yes, move |_| crate::services::power(what)).item(icon::ARROW_LEFT, tr("Vazgeç", "Cancel"), |_| {}).open(cx, at);
}

/// The menu of something in the dock.
pub fn item_menu(cx: &mut Cx, app: Option<&str>, key: &str, at: crate::cx::At) {
    cx.act(Action::Hide(Panel::Preview));
    if let Some(a) = app { return app_menu(cx, a, None, at, true); }
    let m = Menu::new(true);
    match key {
        "own:bin" => m.item(icon::TRASH, tr("Aç", "Open"), |cx| cx.act(Action::Open("shell:RecycleBinFolder".into())))
            .danger(icon::BROOM, tr("Boşalt", "Empty"), |cx| crate::services::command(cx, "bin")),
        "own:downloads" => m.item(icon::FOLDER_OPEN, tr("Aç", "Open"), |cx| cx.act(Action::Open("shell:Downloads".into()))),
        _ => m.item(icon::SLIDERS, tr("ZeiLand ayarları", "ZeiLand settings"), crate::services::open_settings),
    }.open(cx, at);
}
