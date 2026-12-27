// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The shelf on the island: files put down there wait until they are taken along again; nothing is copied or moved
//! by it. And what can be done with something that was just copied.
use std::path::PathBuf;

use zei_brain::{calc, when};
use zei_content::{Item, Kind};
use zei_core::*;
use zei_gfx::{Face, TextStyle, icon};

use crate::{agenda, clip_text, cx::{Action, Cx, Room}, island::{self, Notice}, menu::Menu, tr, ui::{Ui, id}, widgets::*};

pub const ROW: f32 = 84.0;
const CELL: f32 = 66.0;

pub fn add(cx: &mut Cx, files: Vec<PathBuf>) {
    let mut n = 0;
    for f in files {
        let f = f.to_string_lossy().into_owned();
        if cx.settings.shelf.len() >= 40 || cx.settings.shelf.contains(&f) { continue; }
        cx.settings.shelf.push(f);
        n += 1;
    }
    if n == 0 { return; }
    cx.save();
    let title = if crate::english() { if n == 1 { "On the shelf".into() } else { format!("{n} files on the shelf") } } else if n == 1 { "Rafa kondu".into() } else { format!("{n} dosya rafa kondu") };
    cx.island.tell(Notice::short("shelf", island::Face::Glyph(icon::TRAY, accent()), title).seconds(1.6));
}

/// What is no longer there is taken from the shelf; a server is not asked.
pub fn tidy(cx: &mut Cx) {
    let n = cx.settings.shelf.len();
    cx.settings.shelf.retain(|f| f.starts_with(r"\\") || std::path::Path::new(f).exists());
    if cx.settings.shelf.len() != n { cx.save(); }
}

fn picture(cx: &mut Cx, f: &str) -> Option<zei_gfx::Image> {
    let kind = f.rsplit('.').next().unwrap_or_default().to_lowercase();
    if ["jpg", "jpeg", "png", "webp", "bmp"].contains(&kind.as_str()) && let Some(i) = cx.picture_file(f, 128) { return Some(i); }
    None
}

/// Out over another program. Whatever was taken there leaves the shelf.
fn carry(cx: &mut Cx, window: isize, files: Vec<String>) {
    if crate::host::on_stage() { return; }
    cx.act(Action::Do(Box::new(move |cx| {
        let taken = zei_shell::carry::out(window, &files.iter().map(PathBuf::from).collect::<Vec<_>>());
        // The release went to whoever took them; the island must not wait for it.
        crate::host::push(crate::host::Raw::Pointer(window, crate::ui::Pointer::Cancel));
        crate::host::push(crate::host::Raw::Pointer(window, crate::ui::Pointer::Leave));
        if taken { cx.settings.shelf.retain(|f| !files.contains(f)); cx.save(); }
    })));
}

/// A row of the open island. First all of them as one, then each.
pub fn row(ui: &mut Ui, cx: &mut Cx, r: &mut Rect, room: Room) {
    let all = cx.settings.shelf.clone();
    if all.is_empty() { return; }
    let c = r.cut_top(1.0);
    ui.fill(c.inset_xy(18.0, 0.0), CREAM.alpha(0.10));
    let line = r.cut_top(ROW);
    let soft = CREAM.alpha(0.62);
    let cell = |i: usize| rect(line.x + 14.0 + i as f32 * CELL, line.y + 6.0, CELL, line.h - 12.0);

    let whole = cell(0);
    let t = ui.touch(id("shelf all"), whole);
    let hot = ui.glow_of(id("shelf all"), t.hot || t.held);
    if hot > 0.01 { ui.round(whole.inset(1.0), 13.0, CREAM.alpha(0.09 * hot)); }
    ui.squircle(Rect::centered(vec2(whole.cx(), whole.y + 26.0), 38.0, 38.0), 9.0, accent());
    ui.text(&all.len().to_string(), Rect::centered(vec2(whole.cx(), whole.y + 26.0), 38.0, 24.0), &TextStyle::new(18.0, 720).tabular().center().color(CREAM));
    ui.text(tr("Hepsi", "All"), rect(whole.x, whole.bottom() - 21.0, whole.w, 15.0), &TextStyle::new(10.5, 600).center().color(soft));
    if t.hot { cx.tip(tr("Buradan sürükleyince hepsi birlikte gider", "Drag from here to take them all"), room.desktop(vec2(whole.cx(), line.bottom()))); }
    if t.drag.is_some() { carry(cx, room.hwnd, all.clone()); }
    if t.right || t.click {
        let at = room.desktop(vec2(whole.cx(), line.bottom()));
        Menu::new(false).item(icon::BROOM, tr("Rafı boşalt", "Clear the shelf"), |cx| { cx.settings.shelf.clear(); cx.save(); }).open(cx, at);
    }

    let fit = (((line.w - 28.0) / CELL) as usize).saturating_sub(1).max(1);
    for (i, f) in all.iter().take(fit).enumerate() {
        let c = cell(i + 1);
        let key = id(("shelf", f));
        let t = ui.touch(key, c);
        let hot = ui.glow_of(key, t.hot || t.held);
        if hot > 0.01 { ui.round(c.inset(1.0), 13.0, CREAM.alpha(0.09 * hot)); }
        let at = Rect::centered(vec2(c.cx(), c.y + 26.0), 38.0, 38.0);
        match picture(cx, f) { Some(p) => ui.image_cover(&p, at, 1.0, 8.0), None => match cx.file_icon(f) { Some(p) => ui.image(&p, at, 1.0, 0.0), None => ui.icon(icon::FILE, at.center(), 30.0, soft, Face::IconFill) } }
        let name = std::path::Path::new(f).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| f.clone());
        ui.text(&name, rect(c.x + 3.0, c.bottom() - 21.0, c.w - 6.0, 15.0), &TextStyle::new(10.5, 540).center().color(soft));
        if t.hot { cx.tip(&name, room.desktop(vec2(c.cx(), line.bottom()))); }
        if t.drag.is_some() { carry(cx, room.hwnd, vec![f.clone()]); }
        if t.click { cx.act(Action::Open(f.clone())); }
        if t.right {
            let (a, b, at) = (f.clone(), f.clone(), room.desktop(vec2(c.cx(), line.bottom())));
            Menu::new(false).head(name).item(icon::FOLDER, tr("Dosya konumunu göster", "Show in folder"), move |cx| cx.act(Action::Reveal(a.into())))
                .item(icon::TRAY, tr("Raftan çıkar", "Take from the shelf"), move |cx| { cx.settings.shelf.retain(|f| *f != b); cx.save(); }).open(cx, at);
        }
    }
    if all.len() > fit { let c = cell(fit); ui.round(Rect::centered(vec2(c.right() - 13.0, c.y + 10.0), 26.0, 16.0), 8.0, rgb(0x3A3A40)); ui.text(&format!("+{}", all.len() - fit), Rect::centered(vec2(c.right() - 13.0, c.y + 10.0), 26.0, 16.0), &TextStyle::new(10.0, 700).center().color(CREAM)); }
}

// ---- What was just copied ----

/// Money, a measure or an appointment: the next step is offered. Everything else is left in peace.
#[derive(Debug, PartialEq)]
enum Hint { Money, Measure(calc::Answer), Day(when::Entry) }

fn understood(text: &str, now: when::LocalTime, turkish: bool) -> Option<Hint> {
    let t = text.trim();
    // Lines of a program, tables and long texts are no appointments.
    if t.len() > 120 || t.is_empty() || t.contains(['\n', '\t', '{', '}', '[', ']', '<', '>', '=', ';', '\\', '|', '_', '`', '"']) || t.contains("://") { return None; }
    if !t.contains(|c: char| c.is_ascii_digit()) { return None; }
    if calc::exchange(t, turkish).is_some() { return Some(Hint::Money); }
    let digits = t.chars().take_while(|c| c.is_ascii_digit() || ".,-".contains(*c)).count();
    let unit = t.chars().skip(digits).collect::<String>();
    if digits > 0 && !unit.trim().is_empty() && unit.trim().chars().count() < 16 && unit.trim().split(' ').count() < 3 && let Some(a) = calc::calculate(t, turkish) && zei_core::text::folded(&a.text) != zei_core::text::folded(t) { return Some(Hint::Measure(a)); }
    let words = t.split_whitespace().count();
    if !(2..=14).contains(&words) { return None; }
    let e = when::quick_add(t, now, turkish);
    let s = e.start?;
    let left = e.name().split_whitespace().filter(|w| w.chars().any(char::is_alphabetic)).count();
    (left > 0 && s >= now.midnight() && s.date <= now.date.plus(400) && (e.all_day || s > now)).then_some(Hint::Day(e))
}

pub fn copied(cx: &mut Cx, item: &Item) {
    if !cx.settings.clipboard_hints || cx.full { return; }
    let Kind::Text { text, .. } = &item.kind else { return };
    if clip_text::is_ours(text) { return; }
    let turkish = !crate::english();
    let answer = |a: calc::Answer, glyph: char| { let plain = a.plain.clone(); Notice::long("hint", island::Face::Glyph(glyph, ORANGE), a.text).sub(a.note.unwrap_or_else(|| text.trim().to_owned())).seconds(5.0).button(tr("Kopyala", "Copy"), move |_| clip_text::set(&plain)) };
    let n = match understood(text, agenda::now(), turkish) {
        Some(Hint::Money) => {
            cx.agenda.want_rates();
            let Some(a) = calc::exchange(text.trim(), turkish).zip(cx.agenda.rates.as_ref()).and_then(|(x, r)| x.answer(r, turkish)) else { return };
            answer(a, icon::CURRENCY_CIRCLE_DOLLAR)
        }
        Some(Hint::Measure(a)) => answer(a, icon::RULER),
        Some(Hint::Day(e)) => {
            let Some(s) = e.start else { return };
            let when = format!("{}{}", s.date.near(agenda::now().date, turkish), if e.all_day { String::new() } else { format!(" {}", s.clock(true)) });
            let line = text.trim().to_owned();
            Notice::long("hint", island::Face::Glyph(icon::CALENDAR_DOTS, RED), e.name()).sub(when).seconds(6.0).button(tr("Takvime ekle", "Add to calendar"), move |cx| agenda::add_line(cx, &line))
        }
        None => return,
    };
    cx.island.tell(n);
}

/// A text as a code for the phone's camera, on the screen until it is closed.
pub fn code(cx: &mut Cx, text: &str) {
    let Some(c) = zei_brain::qr::encode(text.trim()) else { return };
    let (quiet, k) = (4, 8);
    let n = (c.size + quiet * 2) * k;
    let mut px = zei_gfx::Pixels::new(n as u32, n as u32);
    for y in 0..n { for x in 0..n {
        let (i, j) = ((x / k).wrapping_sub(quiet), (y / k).wrapping_sub(quiet));
        let v = if i < c.size && j < c.size && c.dark(i, j) { 0x10 } else { 0xFF };
        px.set(x as u32, y as u32, [v, v, v, 255]);
    } }
    let Ok(image) = cx.gpu.image(&px) else { return };
    let Some(s) = cx.screens.get(cx.screen_in_use()) else { return };
    let side = n as f32 * s.info.scale;
    let area = Rect::centered(s.info.area.center(), side, side);
    cx.act(Action::Pin(image, area));
}

#[cfg(test)]
mod tests {
    use super::*;
    use when::{Date, LocalTime};

    #[test]
    fn only_what_is_meant() {
        let now = LocalTime::new(Date::new(2026, 12, 27).unwrap(), 14, 0);
        let day = |t: &str| match understood(t, now, true) { Some(Hint::Day(e)) => Some((e.title, e.start.unwrap().clock(true))), _ => None };
        assert_eq!(understood("129,90 $", now, true), Some(Hint::Money));
        assert_eq!(understood("€45", now, true), Some(Hint::Money));
        assert!(matches!(understood("5 mil", now, true), Some(Hint::Measure(_))), "{:?}", understood("5 mil", now, true));
        assert_eq!(day("Yarın 15:30 diş hekimi").map(|d| d.1), Some("15:30".into()));
        assert!(day("Toplantı 3 Ocak 10:00").is_some());
        for t in ["merhaba", "12345", "let x = 12;", "https://a.b/2026-12-30", "sürüm 1.2.3", "0532 123 45 67", "2026", "C:\\a 12:30", "error at line 12", "dün 10:00 toplantı", "3 elma", "192.168.1.1", "TR12 0001 2345", "Sayfa 12"] {
            assert_eq!(understood(t, now, true), None, "{t}");
        }
    }
}
