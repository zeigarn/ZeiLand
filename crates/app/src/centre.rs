// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Under the clock: the weather, the month, what the day holds and what is to be done; beside them the notifications.
use std::{sync::Arc, time::Instant};

use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_IFIRSTDAYOFWEEK, LOCALE_RETURN_NUMBER};
use zei_brain::{tasks::{Event, Order, Task}, weather, when::{self, Date}};
use zei_content::{Access, Notification};
use zei_core::{motion::Feel, settings::CardSize, *};
use zei_gfx::{Face, TextStyle, icon};
use zei_shell::Screen;

use crate::{agenda::{self, Entry}, bar, cx::{Action, At, Cx, Panel, Room, View}, host::KeyPress, services as sv, tr, ui::{Ui, id}, widgets::*};

const SIDE: f32 = 40.0;
const NOTES: f32 = 356.0;
const DAY: f32 = 340.0;
const G: f32 = 12.0;

enum Undo { Task(usize, Task), Event(Event) }

#[derive(Default)]
pub struct Centre {
    field: Field,
    day: Option<Date>, month: Option<Date>,
    /// The user said which of the two it is to be.
    task: Option<bool>,
    undo: Option<(Undo, Instant)>,
    open: Vec<String>,
    notes_h: f32, day_h: f32, beside_h: f32,
    /// How much height there is.
    tall: f32,
    /// The widget being dragged, where it was taken, and whether that changed their order.
    dragged: Option<(u32, Vec2)>, sorted: bool,
    first: Option<u32>,
}

/// 0 is Monday, as Windows has it.
pub fn first_day() -> u32 {
    let mut v = [0u16; 2];
    let n = unsafe { GetLocaleInfoEx(None, LOCALE_IFIRSTDAYOFWEEK | LOCALE_RETURN_NUMBER, Some(&mut v)) };
    if n == 0 { 0 } else { v[0] as u32 % 7 }
}

fn turkish() -> bool { !crate::english() }
fn capital(s: &str) -> String { let mut c = s.chars(); match c.next() { Some('i') if turkish() => format!("İ{}", c.as_str()), Some(f) => f.to_uppercase().chain(c).collect(), None => String::new() } }

impl Centre {
    fn tile(ui: &mut Ui, cx: &Cx, r: Rect) { let g = tile_glass(ui, cx, r, 26.0); ui.glass(&g); }

    // ---- The weather ----

    fn weather(&mut self, ui: &mut Ui, cx: &mut Cx, r: Rect) -> f32 {
        let dark = ui.dark;
        let (ink, soft) = (ui.ink(), ui.soft());
        let Some(place) = cx.settings.weather_place.clone() else {
            let r = rect(r.x, r.y, r.w, 48.0);
            Self::tile(ui, cx, r);
            let t = ui.touch(id("no place"), r);
            let hot = ui.glow_of(id("no place"), t.hot);
            if hot > 0.01 { let c = ui.fill_soft(); ui.round(r, 26.0, c.fade(hot * 0.6)); }
            ui.icon(icon::CLOUD_SUN, vec2(r.x + 28.0, r.cy()), 21.0, rgb(0xFFD84D), Face::IconFill);
            ui.text(tr("Hava durumu için şehrini seç", "Choose your city for the weather"), rect(r.x + 50.0, r.y, r.w - 80.0, r.h), &TextStyle::new(13.0, 560).color(ink));
            ui.icon(icon::CARET_RIGHT, vec2(r.right() - 22.0, r.cy()), 13.0, soft, Face::IconBold);
            if t.click { crate::settings_ui::open_at(cx, crate::settings_ui::Page::Day); }
            return r.h;
        };
        let Some(f) = cx.agenda.forecast.clone() else {
            let r = rect(r.x, r.y, r.w, 48.0);
            Self::tile(ui, cx, r);
            ui.icon(icon::CLOUD, vec2(r.x + 28.0, r.cy()), 21.0, soft, Face::IconFill);
            ui.text(&format!("{} · {}", place.name, tr("hava durumu alınıyor", "getting the weather")), rect(r.x + 50.0, r.y, r.w - 60.0, r.h), &TextStyle::new(13.0, 540).color(soft));
            return r.h;
        };
        let r = rect(r.x, r.y, r.w, 152.0);
        Self::tile(ui, cx, r);
        ui.icon(agenda::sky(f.now.code, f.now.day), vec2(r.x + 40.0, r.y + 42.0), 42.0, agenda::sky_colour(f.now.code, f.now.day, dark), Face::IconFill);
        ui.text(&format!("{:.0}°", f.now.temperature), rect(r.x + 72.0, r.y + 16.0, 100.0, 50.0), &TextStyle::new(46.0, 300).own().color(ink));
        let right = rect(r.x + 150.0, r.y + 14.0, r.w - 168.0, 18.0);
        ui.text(&place.name, right, &TextStyle::new(13.5, 660).color(ink).right());
        ui.text(weather::words(f.now.code, turkish()), right.offset(0.0, 18.0), &TextStyle::new(12.0, 520).color(soft).right());
        let today = f.days.first();
        let range = today.map_or(String::new(), |d| format!("↑ {:.0}°  ↓ {:.0}°", d.max, d.min));
        ui.text(&range, right.offset(0.0, 36.0), &TextStyle::new(12.0, 560).color(soft).right().tabular());
        // The next hours, or the coming days for whoever turns the wheel or clicks.
        let line = rect(r.x + 10.0, r.y + 78.0, r.w - 20.0, 66.0);
        let c = ui.line_soft();
        ui.fill(rect(r.x + 18.0, line.y - 4.0, r.w - 36.0, 1.0), c);
        let key = id("weather days");
        let t = ui.touch(key, line);
        let mut days = ui.s.scrolls.get(&key).copied().unwrap_or(0.0);
        if t.click { days = 1.0 - days; } else if t.wheel != 0.0 { days = if t.wheel < 0.0 { 1.0 } else { 0.0 }; }
        ui.s.scrolls.insert(key, days);
        let k = ui.spring(key, days, Feel::new(0.36, 0.95));
        ui.clip(line);
        for (part, shift) in [(0, -k * line.w), (1, (1.0 - k) * line.w)] {
            if shift.abs() >= line.w - 0.5 { continue; }
            let cells: Vec<(String, u8, bool, String, f32)> = if part == 0 {
                f.hours.iter().step_by(2).take(7).enumerate().map(|(i, h)| (if i == 0 { tr("Şimdi", "Now").into() } else { format!("{:02}", h.time.hour()) }, h.code, h.day, format!("{:.0}°", h.temperature), h.rain)).collect()
            } else { f.days.iter().map(|d| (when::day_short(d.date.weekday(), turkish()).to_owned(), d.code, true, format!("{:.0}° {:.0}°", d.max, d.min), d.rain)).collect() };
            let w = line.w / cells.len().max(1) as f32;
            for (i, (head, code, day, value, rain)) in cells.into_iter().enumerate() {
                let c = rect(line.x + shift + i as f32 * w, line.y, w, line.h);
                ui.text(&head, rect(c.x, c.y + 2.0, c.w, 14.0), &TextStyle::new(11.0, 560).color(soft).center());
                let at = vec2(c.cx(), c.y + 29.0);
                ui.icon(agenda::sky(code, day), at, 20.0, agenda::sky_colour(code, day, dark), Face::IconFill);
                if rain >= 30.0 { ui.text(&percent(rain), rect(c.x, c.y + 40.0, c.w, 11.0), &TextStyle::new(9.0, 680).color(agenda::sky_colour(63, true, dark)).center()); }
                ui.text(&value, rect(c.x, c.y + 50.0, c.w, 15.0), &TextStyle::new(if part == 0 { 12.5 } else { 11.0 }, 620).color(ink).center().tabular());
            }
        }
        ui.unclip();
        r.h
    }

    // ---- The month ----

    fn calendar(&mut self, ui: &mut Ui, cx: &mut Cx, r: Rect) -> f32 {
        let today = agenda::now().date;
        let day = self.day.unwrap_or(today);
        // On a low screen there is room for one week only, that of the chosen day.
        let (week, low) = (self.tall < 560.0, self.tall < 660.0);
        let month = if week { day.first_of_month() } else { self.month.unwrap_or(today.first_of_month()) };
        let first = *self.first.get_or_insert_with(first_day);
        let start = month.plus(-(((month.weekday() + 7 - first) % 7) as i64));
        let rows = ((month.days() - start.days()) as u32 + when::month_len(month.year(), month.month())).div_ceil(7);
        let (start, rows) = if week { (start.plus((day.days() - start.days()) as i64 / 7 * 7), 1) } else { (start, rows) };
        let cell = vec2((r.w - 24.0) / 7.0, if low && !week { 30.0 } else { 35.0 });
        let h = ui.spring(id("month height"), 74.0 + rows as f32 * cell.y + 8.0, Feel::new(0.3, 0.95));
        let r = rect(r.x, r.y, r.w, h);
        Self::tile(ui, cx, r);
        let back = ui.back(id("month"), r);
        let (ink, soft, faint) = (ui.ink(), ui.soft(), ui.faint());
        let title = format!("{} {}", when::month_name(month.month(), turkish()), month.year());
        let away = month != today.first_of_month();
        ui.text(&title, rect(r.x + 18.0, r.y + 10.0, r.w - 130.0, 28.0), &TextStyle::new(17.0, 700).own().color(ink));
        let mut go = 0;
        if plain_button(ui, id("month next"), vec2(r.right() - 24.0, r.y + 24.0), 14.0, icon::CARET_RIGHT, Face::IconBold).click { go = 1; }
        if plain_button(ui, id("month back"), vec2(r.right() - 54.0, r.y + 24.0), 14.0, icon::CARET_LEFT, Face::IconBold).click { go = -1; }
        if (away || day != today) && text_button(ui, id("today"), rect(r.right() - 136.0, r.y + 12.0, 64.0, 24.0), tr("Bugün", "Today"), None).click { self.day = None; self.month = None; }
        if back.wheel != 0.0 || ui.inside() && r.contains(ui.mouse()) && ui.wheel() != 0.0 { go = if ui.wheel() < 0.0 { 1 } else { -1 }; }
        if go != 0 { if week { let d = day.plus(7 * go as i64); (self.day, self.month) = (Some(d), Some(d.first_of_month())); } else { self.month = Some(month.plus_months(go)); } let k = id("month slide"); ui.spring(k, 0.0, Feel::new(0.32, 0.9)); ui.kick(k, go as f32 * 900.0); }
        let slide = ui.spring(id("month slide"), 0.0, Feel::new(0.32, 0.9)).clamp(-60.0, 60.0);
        for i in 0..7 { ui.text(when::day_short((first + i) % 7, turkish()), rect(r.x + 12.0 + i as f32 * cell.x, r.y + 44.0, cell.x, 20.0), &TextStyle::new(11.0, 600).color(faint).center()); }
        let all = cx.agenda.between(start, start.plus(41));
        ui.clip(rect(r.x + 2.0, r.y + 66.0, r.w - 4.0, r.h - 68.0));
        for i in 0..rows * 7 {
            let d = start.plus(i as i64);
            let c = rect(r.x + 12.0 + (i % 7) as f32 * cell.x + slide, r.y + 68.0 + (i / 7) as f32 * cell.y, cell.x, cell.y);
            let key = id(("day", d.days()));
            let t = ui.touch(key, c);
            let at = vec2(c.cx(), c.cy() - 1.0);
            let on = ui.spring(key, (d == day) as u8 as f32, Feel::new(0.22, 0.8));
            let hot = ui.glow_of(key, t.hot);
            if d == today { ui.circle(at, 15.5, accent()); }
            else if on > 0.01 || hot > 0.01 { let f = ui.fill_soft(); ui.circle(at, 15.5 * (0.8 + 0.2 * on.max(hot)), f.fade((on * 2.0).max(hot))); }
            let c_ink = if d == today { ink_on(accent()) } else if d.month() != month.month() { faint.fade(0.7) } else if d.weekday() > 4 { soft } else { ink };
            ui.text(&d.day().to_string(), Rect::centered(at, cell.x, 20.0), &TextStyle::new(13.0, if d == today || d == day { 700 } else { 520 }).color(c_ink).center());
            let mut dots: Vec<usize> = agenda::on(&all, d).map(|e| e.from).collect();
            if cx.agenda.book.tasks.iter().any(|t| !t.done && t.due.is_some_and(|x| x.date == d)) { dots.push(0); }
            dots.dedup();
            dots.truncate(3);
            for (j, from) in dots.iter().enumerate() { let x = at.x + (j as f32 - (dots.len() as f32 - 1.0) / 2.0) * 5.5; ui.circle(vec2(x, at.y + 12.0), 1.9, if d == today { ink_on(accent()) } else { agenda::colour(*from) }); }
            if t.click { self.day = Some(d); if d.month() != month.month() { self.month = Some(d.first_of_month()); } }
        }
        ui.unclip();
        r.h
    }

    // ---- The day ----

    fn understood(&self) -> Option<(when::Entry, bool)> {
        let text = self.field.text();
        if text.trim().is_empty() { return None; }
        let now = agenda::now();
        let mut e = when::quick_add(&text, now, turkish());
        // Without a day it is meant for the one that is chosen.
        if let Some(d) = self.day.filter(|d| *d != now.date) && e.start.is_none_or(|s| !s.date.eq(&d) && s.date == now.date) { e.start = Some(match e.start { Some(s) if !e.all_day => when::LocalTime::new(d, s.hour(), s.minute()), _ => { e.all_day = true; when::LocalTime::new(d, 0, 0) } }); }
        let task = self.task.unwrap_or(e.is_task());
        if task { e.title = std::mem::take(&mut e.whole); }
        if !task && e.start.is_none() { e.start = Some(now.midnight()); e.all_day = true; }
        if !task && !e.all_day && e.minutes.is_none() { e.minutes = Some(60); }
        Some((e, task))
    }
    fn add(&mut self, cx: &mut Cx) {
        let Some((mut e, task)) = self.understood() else { return };
        e.title = capital(&e.title);
        let done = if task { cx.agenda.book.add(&e.title, e.start, e.all_day) } else { cx.agenda.book.add_event(&e) };
        if done.is_none() { return; }
        if !task && let Some(s) = e.start { self.day = Some(s.date).filter(|d| *d != agenda::now().date); self.month = Some(s.date.first_of_month()); }
        cx.agenda.save();
        self.field.set("");
        self.task = None;
    }

    fn today(&mut self, ui: &mut Ui, cx: &mut Cx, r: Rect) {
        Self::tile(ui, cx, r);
        ui.back(id("today tile"), r);
        let (ink, soft, faint) = (ui.ink(), ui.soft(), ui.faint());
        let now = agenda::now();
        let day = self.day.unwrap_or(now.date);

        // ---- What to type in, at the foot ----
        let field = rect(r.x + 12.0, r.bottom() - 48.0, r.w - 24.0, 36.0);
        if self.undo.as_ref().is_some_and(|u| u.1.elapsed().as_secs() >= 6) { self.undo = None; }
        if let Some((_, at)) = &self.undo {
            cx.redraw_in((6000u64).saturating_sub(at.elapsed().as_millis() as u64) + 20);
            let c = ui.fill_soft();
            ui.round(field, 18.0, c);
            ui.text(tr("Silindi", "Deleted"), field.inset_xy(16.0, 0.0), &TextStyle::new(13.0, 540).color(soft));
            if text_button(ui, id("undo"), rect(field.right() - 92.0, field.y + 4.0, 88.0, 28.0), tr("Geri al", "Undo"), Some(accent())).click {
                match self.undo.take() { Some((Undo::Task(i, t), _)) => cx.agenda.book.put_back(i, t), Some((Undo::Event(e), _)) => cx.agenda.book.events.push(e), None => {} }
                cx.agenda.save();
            }
        } else {
            let c = ui.fill_soft();
            ui.round(field, 18.0, c);
            let seen = self.understood();
            let task = seen.as_ref().is_none_or(|s| s.1);
            let t = ui.touch(id("kind"), rect(field.x, field.y, 38.0, field.h));
            let hot = ui.glow_of(id("kind"), t.hot);
            ui.icon(if seen.is_none() { icon::PLUS } else if task { icon::CHECK_CIRCLE } else { icon::CALENDAR_DOTS }, vec2(field.x + 20.0, field.cy()), 17.0, if seen.is_some() { ui.mark() } else { soft.mix(ink, hot) }, if seen.is_some() { Face::IconFill } else { Face::IconBold });
            if t.click && seen.is_some() { self.task = Some(!task); }
            ui.call(id("kind"), tr("Yeni", "New"));
            if t.hot && seen.is_some() { cx.tip(if task { tr("Etkinlik yap", "Make it an event") } else { tr("Görev yap", "Make it a task") }, At { screen: cx.drawing.0, x: cx.drawing.1.x + t_x(ui, field.x + 20.0), y: cx.drawing.1.y + t_x(ui, field.y - 34.0) }); }
            self.field.draw(ui, cx, id("add"), rect(field.x + 38.0, field.y, field.w - 52.0, field.h), &TextStyle::new(13.5, 520).color(ink), tr("Yarın 15'te dişçi…", "Dentist tomorrow at 3…"), true);
            if let Some((e, task)) = seen {
                let when = e.start.map_or(String::new(), |s| format!(" · {}{}", capital(&s.date.near(now.date, turkish())), if e.all_day { String::new() } else { format!(" {}", s.clock(true)) }));
                let long = e.minutes.filter(|_| !task && !e.all_day).map_or(String::new(), |m| format!(" · {}", when::length(m as i64 * 60, turkish())));
                let text = format!("{}{when}{long}", if task { tr("Görev", "Task") } else { tr("Etkinlik", "Event") });
                ui.text(&text, rect(field.x + 16.0, field.y - 20.0, field.w - 30.0, 16.0), &TextStyle::new(11.5, 600).color(ui.mark().mix(ink, 0.25)));
            }
        }

        // ---- The list ----
        let view = rect(r.x, r.y + 2.0, r.w, field.y - r.y - if self.field.is_empty() { 8.0 } else { 26.0 });
        let y0 = view.y - scroll_begin(ui, id("day list"), view, self.day_h);
        let mut y = y0 + 10.0;
        let name = if day == now.date { format!("{} · {}", tr("Bugün", "Today"), day.words(turkish())) } else { day.words(turkish()) };
        ui.text(&name, rect(r.x + 18.0, y, r.w - 36.0, 22.0), &TextStyle::new(13.5, 680).color(ink));
        y += 28.0;
        let first = self.month.unwrap_or(now.date.first_of_month());
        let start = first.plus(-(((first.weekday() + 7 - self.first.unwrap_or(0)) % 7) as i64));
        let all = if day >= start && day <= start.plus(41) { cx.agenda.between(start, start.plus(41)) } else { cx.agenda.between(day, day) };
        let list: Vec<Entry> = agenda::on(&all, day).cloned().collect();
        if list.is_empty() { ui.text(tr("Etkinlik yok", "Nothing planned"), rect(r.x + 18.0, y, r.w - 36.0, 20.0), &TextStyle::new(12.5, 480).color(faint)); y += 26.0; }
        for e in &list {
            let l = rect(r.x + 10.0, y, r.w - 20.0, if e.place.is_empty() { 36.0 } else { 46.0 });
            let past = day == now.date && !e.all_day && e.end < now;
            let running = !e.all_day && e.start <= now && now < e.end;
            let t = row(ui, id(("event", &e.title, e.start.seconds())), l, running);
            ui.save();
            if past { ui.fade(0.5); }
            ui.round(rect(l.x + 8.0, l.y + 7.0, 3.5, l.h - 14.0), 1.75, agenda::colour(e.from));
            let time = if e.all_day { tr("Gün boyu", "All day").to_owned() } else if e.start.date < day { format!("– {}", e.end.clock(true)) } else { e.start.clock(true) };
            ui.text(&time, rect(l.x + 20.0, l.y, 60.0, l.h), &TextStyle::new(if e.all_day { 11.0 } else { 12.5 }, 620).color(soft).tabular());
            let end = if t.hot && e.own.is_some() || !e.link.is_empty() { 34.0 } else { 8.0 };
            let words = rect(l.x + 80.0, l.y, l.w - 80.0 - end, l.h);
            if e.place.is_empty() { ui.text(&e.title, words, &TextStyle::new(13.0, 560).color(ink)); }
            else { ui.text(&e.title, rect(words.x, l.y + 6.0, words.w, 18.0), &TextStyle::new(13.0, 560).color(ink)); ui.text(&e.place, rect(words.x, l.y + 24.0, words.w, 15.0), &TextStyle::new(11.0, 480).color(soft)); }
            ui.restore();
            let at = vec2(l.right() - 18.0, l.cy());
            if let Some(n) = e.own && (t.hot || ui.inside() && l.contains(ui.mouse())) { if plain_button(ui, id(("event x", n)), at, 13.0, icon::X, Face::IconBold).click && let Some(e) = cx.agenda.book.remove_event(n) { self.undo = Some((Undo::Event(e), Instant::now())); cx.agenda.save(); } }
            else if !e.link.is_empty() { let k = plain_button(ui, id(("join", &e.title, e.start.seconds())), at, 17.0, icon::VIDEO_CAMERA, Face::IconFill); if k.click || t.click { cx.act(Action::Open(e.link.clone())); cx.act(Action::Hide(Panel::Centre)); } }
            y += l.h + 2.0;
        }

        y += 8.0;
        let tasks: Vec<Task> = cx.agenda.book.listed(Order::Date).into_iter().cloned().collect();
        let open = tasks.iter().filter(|t| !t.done).count();
        heading(ui, tr("Görevler", "Tasks"), rect(r.x + 18.0, y, 200.0, 22.0));
        if tasks.len() > open {
            let k = ui.touch(id("clear done"), rect(r.right() - 150.0, y, 132.0, 22.0));
            let hot = ui.glow_of(id("clear done"), k.hot);
            ui.text(tr("Bitenleri temizle", "Clear finished"), rect(r.right() - 150.0, y, 132.0, 22.0), &TextStyle::new(11.5, 560).color(faint.mix(ink, hot)).right());
            if k.click { cx.agenda.book.clear_done(); cx.agenda.save(); }
        }
        y += 24.0;
        if tasks.is_empty() { ui.text(tr("Yapılacak bir şey yok", "Nothing to do"), rect(r.x + 18.0, y, r.w - 36.0, 20.0), &TextStyle::new(12.5, 480).color(faint)); y += 26.0; }
        for t in &tasks {
            let l = rect(r.x + 10.0, y, r.w - 20.0, 32.0);
            let key = id(("task", t.id));
            let k = row(ui, key, l, false);
            let on = ui.spring(key ^ 5, t.done as u8 as f32, Feel::new(0.25, 0.7));
            let at = vec2(l.x + 17.0, l.cy());
            ui.icon(icon::CIRCLE, at, 19.0, faint, Face::Icon);
            if on > 0.02 { ui.icon(icon::CHECK_CIRCLE, at, 19.0 * (0.6 + 0.4 * on), accent().alpha(on.clamp(0.0, 1.0)), Face::IconFill); }
            let mut w = l.w - 46.0;
            if ui.inside() && l.contains(ui.mouse()) {
                if plain_button(ui, id(("task x", t.id)), vec2(l.right() - 18.0, l.cy()), 13.0, icon::X, Face::IconBold).click && let Some((i, t)) = cx.agenda.book.remove(t.id) { self.undo = Some((Undo::Task(i, t), Instant::now())); cx.agenda.save(); }
                w -= 26.0;
            } else if let Some(d) = t.due.filter(|_| !t.done) {
                let late = if t.all_day { d.date < now.date } else { d < now };
                let text = if t.all_day { capital(&d.date.near(now.date, turkish())) } else if d.date == now.date { d.clock(true) } else { format!("{} {}", capital(&d.date.near(now.date, turkish())), d.clock(true)) };
                let st = TextStyle::new(11.5, 580).color(if late { RED } else { soft });
                let tw = ui.measure(&text, &st).x + 4.0;
                ui.text(&text, rect(l.right() - 10.0 - tw, l.y, tw, l.h), &st.right());
                w -= tw + 6.0;
            }
            let c = ink.mix(faint, on.clamp(0.0, 1.0));
            let st = TextStyle::new(13.0, 520).color(c);
            ui.text(&t.title, rect(l.x + 34.0, l.y, w, l.h), &st);
            if on > 0.02 { let tw = ui.measure(&t.title, &st).x.min(w); ui.fill(rect(l.x + 34.0, l.cy() + 0.5, tw * on.clamp(0.0, 1.0), 1.2), c); }
            if k.click { cx.agenda.book.toggle(t.id, now); cx.agenda.save(); }
            y += 34.0;
        }
        scroll_end(ui);
        let h = y - y0 + 6.0;
        if (h - self.day_h).abs() > 0.5 { self.day_h = h; ui.moving = true; }
    }

    // ---- Notifications ----

    fn notes(&mut self, ui: &mut Ui, cx: &mut Cx, r: Rect, come: f32) -> f32 {
        let (ink, soft) = (ui.ink(), ui.soft());
        let head = rect(r.x, r.y, r.w, 44.0);
        let g = tile_glass(ui, cx, head, 22.0);
        ui.glass(&g);
        ui.touch(id("notes head"), head);
        ui.text(tr("Bildirimler", "Notifications"), rect(head.x + 18.0, head.y, 160.0, head.h), &TextStyle::new(14.5, 680).color(ink));
        let quiet = cx.services.quiet;
        let mut x = head.right() - 24.0;
        let list = cx.services.notifications.clone();
        if !list.is_empty() {
            let t = round_button(ui, id("clear notes"), vec2(x, head.cy()), 14.0, icon::BROOM, Face::IconFill, None);
            ui.call(id("clear notes"), tr("Hepsini temizle", "Clear all"));
            if t.hot { cx.tip(tr("Hepsini temizle", "Clear all"), at_of(ui, cx, vec2(x, head.bottom() + 6.0))); }
            if t.click { if let Some(n) = cx.services.notes() { n.clear(); } cx.services.notifications = Arc::new([]); }
            x -= 36.0;
        }
        if let Some(q) = quiet {
            let t = round_button(ui, id("quiet"), vec2(x, head.cy()), 14.0, icon::MOON, Face::IconFill, q.then_some(accent()));
            ui.call(id("quiet"), tr("Rahatsız etme", "Do not disturb"));
            ui.is_on(id("quiet"), q);
            if t.hot { cx.tip(tr("Rahatsız etme", "Do not disturb"), at_of(ui, cx, vec2(x, head.bottom() + 6.0))); }
            if t.click { sv::toggle_quiet(cx); }
            x -= 36.0;
        }
        let t = round_button(ui, id("widgets"), vec2(x, head.cy()), 14.0, icon::SQUARES_FOUR, Face::IconFill, None);
        ui.call(id("widgets"), tr("Widget'lar", "Widgets"));
        let at = at_of(ui, cx, vec2(x, head.bottom() + 6.0));
        if t.hot { cx.tip(tr("Widget ekle", "Add a widget"), at); }
        if t.click { crate::cards::choose_beside(cx, at); }

        let below = rect(r.x, head.bottom() + 8.0, r.w, r.h - head.h - 8.0);
        let word = match cx.services.notes_access {
            Access::NotAsked => Some((tr("Windows'un bildirimlerini burada göstermek için izin gerekiyor.", "Windows' notifications can be shown here with your permission."), Some(tr("İzin ver", "Allow")))),
            Access::Denied => Some((tr("Bildirimlere erişim Windows ayarlarında kapalı.", "Access to notifications is turned off in Windows' settings."), Some(tr("Ayarı aç", "Open setting")))),
            _ if list.is_empty() => Some((tr("Yeni bildirim yok", "No new notifications"), None)),
            _ => None,
        };
        if let Some((text, button)) = word {
            let t = rect(below.x, below.y, below.w, if button.is_some() { 96.0 } else { 52.0 });
            Self::tile(ui, cx, t);
            ui.touch(id("notes word"), t);
            if let Some(b) = button {
                ui.text(text, rect(t.x + 18.0, t.y + 12.0, t.w - 36.0, 36.0), &TextStyle::new(12.5, 500).lines(2).color(soft));
                if text_button(ui, id("allow"), rect(t.x + 16.0, t.y + 56.0, 110.0, 28.0), b, Some(accent())).click {
                    if cx.services.notes_access == Access::NotAsked { if let Some(n) = cx.services.notes() { n.request_access(); } }
                    else { cx.act(Action::Open("ms-settings:privacy-notifications".into())); cx.act(Action::Hide(Panel::Centre)); }
                }
            } else { ui.text(text, t, &TextStyle::new(12.5, 520).color(soft).center()); }
            return head.h + 8.0 + t.h;
        }

        // One stack for each program; the newest on top, the others under it until it is opened.
        let mut stacks: Vec<(String, Vec<Arc<Notification>>)> = vec![];
        for n in list.iter() { let k = if n.app_id.is_empty() { &n.app } else { &n.app_id }; match stacks.iter_mut().find(|s| s.0 == *k) { Some(s) => s.1.push(n.clone()), None => stacks.push((k.clone(), vec![n.clone()])) } }
        let y0 = below.y - scroll_shaded(ui, id("notes"), rect(below.x - 8.0, below.y - 4.0, below.w + 16.0, below.h + 8.0), self.notes_h, 30.0);
        let mut y = y0;
        for (turn, (app, notes)) in stacks.iter().enumerate() {
            ui.arrive(turn + 1, rect(below.x, y, below.w, 80.0), come);
            let open = self.open.contains(app);
            let k = ui.spring(id(("stack", app)), open as u8 as f32, Feel::new(0.34, 0.9)).clamp(0.0, 1.0);
            // Back to front: the edges of those behind look out from under the first.
            if notes.len() > 1 && k < 0.99 {
                let h = self.note_height(ui, &notes[0]);
                for j in (1..notes.len().min(3)).rev() {
                    let back = rect(below.x + 12.0 * j as f32, y + h - 30.0 + 7.0 * j as f32, below.w - 24.0 * j as f32, 30.0);
                    ui.save(); ui.fade((1.0 - k) * 0.75); let g = tile_glass(ui, cx, back, 18.0); ui.glass(&g); ui.restore();
                }
            }
            for (j, n) in notes.iter().enumerate() {
                if j > 0 && k < 0.02 { break; }
                let h = self.note_height(ui, n);
                let on = if j == 0 { 1.0 } else { k };
                if y + h > below.y - 20.0 && y < below.bottom() + 20.0 { ui.save(); ui.fade(on); self.note(ui, cx, n, rect(below.x, y - if j > 0 { (1.0 - k) * 40.0 } else { 0.0 }, below.w, h), (j == 0 && notes.len() > 1).then_some((app, notes.len(), open))); ui.restore(); }
                y += (h + 8.0) * on;
            }
            if notes.len() > 1 { y += (1.0 - k) * 7.0 * (notes.len().min(3) - 1) as f32; }
            y += 4.0;
            ui.restore();
        }
        scroll_end(ui);
        let h = y - y0 + 10.0;
        if (h - self.notes_h).abs() > 0.5 { self.notes_h = h; ui.moving = true; }
        head.h + 8.0 + h.min(below.h)
    }

    /// The widgets, one under the other; two small ones share a line. Taken by the pointer they change places.
    fn beside(&mut self, ui: &mut Ui, cx: &mut Cx, r: Rect, screen: usize, come: f32) {
        let cards = cx.settings.centre_cards.clone();
        let half = (r.w - G) / 2.0;
        let (mut y, mut hole) = (0.0, None::<f32>);
        let places: Vec<Rect> = cards.iter().map(|c| match c.size {
            CardSize::Small => match hole.take() { Some(at) => rect(half + G, at, half, half), None => { hole = Some(y); y += half + G; rect(0.0, y - half - G, half, half) } },
            s => { let h = crate::cards::size(s).y; y += h + G; rect(0.0, y - h - G, r.w, h) }
        }).collect();
        let top = r.y - scroll_shaded(ui, id("beside"), rect(r.x - 8.0, r.y - 4.0, r.w + 16.0, r.h + 8.0), self.beside_h, 30.0);
        let (mouse, mut to) = (ui.mouse(), None);
        let held = self.dragged.map(|d| d.0);
        // What is dragged lies over the others.
        let mut order: Vec<usize> = (0..cards.len()).collect();
        order.sort_by_key(|i| Some(cards[*i].id) == held);
        for i in order {
            let (c, p) = (&cards[i], places[i]);
            let feel = Feel::new(0.32, 0.86);
            let at = vec2(ui.spring(id(("beside x", c.id)), p.x, feel), ui.spring(id(("beside y", c.id)), p.y, feel));
            let mine = held == Some(c.id);
            let lift = ui.spring(id(("beside up", c.id)), mine as u8 as f32, Feel::new(0.22, 0.8));
            let mut here = rect(r.x + at.x, top + at.y, p.w, p.h);
            if let Some((_, from)) = self.dragged.filter(|_| mine) { here = rect(mouse.x - from.x, mouse.y - from.y, p.w, p.h); }
            if here.y > r.bottom() + 20.0 || here.bottom() < r.y - 20.0 { continue; }
            ui.arrive(i + 1, here, come);
            ui.save();
            ui.zoom(here.center(), 1.0 + 0.025 * lift);
            Self::tile(ui, cx, here);
            let t = ui.touch(id(("beside", c.id)), here);
            if t.held && t.drag.is_some() {
                let (_, from) = *self.dragged.get_or_insert((c.id, ui.pressed_at() - vec2(here.x, here.y)));
                let centre = vec2(mouse.x - from.x + p.w / 2.0 - r.x, mouse.y - from.y + p.h / 2.0 - top);
                to = places.iter().enumerate().min_by(|a, b| { let d = |q: &Rect| { let v = q.center() - centre; v.x * v.x + v.y * v.y }; d(a.1).total_cmp(&d(b.1)) }).map(|b| (i, b.0)).filter(|m| m.0 != m.1);
                ui.moving = true;
            } else if mine {
                // Let go: it slides from here to its place.
                (ui.place(id(("beside x", c.id)), here.x - r.x), ui.place(id(("beside y", c.id)), here.y - top));
                self.dragged = None;
                if std::mem::take(&mut self.sorted) { cx.save(); }
                ui.moving = true;
            }
            if t.right { let at = at_of(ui, cx, mouse); crate::cards::menu_beside(cx, c, at); }
            crate::cards::face(ui, cx, c, here, t.click && !mine, screen);
            ui.restore();
            ui.restore();
        }
        scroll_end(ui);
        if let Some((a, b)) = to { let c = cx.settings.centre_cards.remove(a); cx.settings.centre_cards.insert(b, c); self.sorted = true; }
        if (y - G - self.beside_h).abs() > 0.5 { self.beside_h = y - G; ui.moving = true; }
    }

    fn body(n: &Notification) -> String { n.body.join(" ") }
    fn note_height(&self, ui: &Ui, n: &Notification) -> f32 {
        let body = Self::body(n);
        if body.is_empty() { return 62.0; }
        62.0 + (ui.measure(&body, &TextStyle::new(12.5, 480)).x / (NOTES - 80.0)).ceil().clamp(1.0, 3.0) * 16.0 - 2.0
    }

    fn note(&mut self, ui: &mut Ui, cx: &mut Cx, n: &Notification, r: Rect, stack: Option<(&String, usize, bool)>) {
        let g = tile_glass(ui, cx, r, 22.0);
        ui.glass(&g);
        let key = id(("note", n.id));
        let t = ui.touch(key, r);
        let over = ui.inside() && r.contains(ui.mouse());
        let hot = ui.glow_of(key, t.hot);
        if hot > 0.01 { let c = ui.fill_soft(); ui.round(r, 22.0, c.fade(hot * 0.5)); }
        let (ink, soft) = (ui.ink(), ui.soft());
        let at = Rect::centered(vec2(r.x + 32.0, r.y + 32.0), 34.0, 34.0);
        let picture = n.icon.clone().and_then(|p| cx.picture(&format!("note:{}", n.app_id), move || Some((*p).clone())));
        let app = picture.or_else(|| cx.icon(&n.app_id));
        // The person first, the program small in the corner.
        if let Some(who) = n.sender.clone() && let Some(i) = cx.picture(&format!("sender:{}:{:?}", n.id, n.at), move || Some((*who).clone())) {
            ui.image_cover(&i, at, 1.0, at.w / 2.0);
            if let Some(a) = app { ui.image(&a, Rect::centered(vec2(at.right() - 5.0, at.bottom() - 5.0), 16.0, 16.0), 1.0, 4.0); }
        } else { match app { Some(i) => ui.image(&i, at, 1.0, 8.0), None => ui.icon(icon::BELL, at.center(), 22.0, soft, Face::IconFill) } }
        let x = r.x + 60.0;
        let w = r.right() - x - 16.0;
        let end = if over { 28.0 } else { 0.0 };
        ui.text(&n.app, rect(x, r.y + 10.0, w - 60.0 - end, 16.0), &TextStyle::new(11.5, 600).color(soft));
        ui.text(&crate::clipboard::ago(n.at), rect(x, r.y + 10.0, w - end, 16.0), &TextStyle::new(11.0, 500).color(soft).right());
        let title = if n.title.is_empty() { &n.app } else { &n.title };
        ui.text(title, rect(x, r.y + 27.0, w, 19.0), &TextStyle::new(13.5, 660).color(ink));
        let body = Self::body(n);
        if !body.is_empty() { ui.text(&body, rect(x, r.y + 46.0, w, r.h - 54.0), &TextStyle::new(12.5, 480).lines(3).color(ink.fade(0.86))); }
        let mut taken = false;
        if over && plain_button(ui, id(("note x", n.id)), vec2(r.right() - 20.0, r.y + 19.0), 12.0, icon::X, Face::IconBold).click { self.away(cx, n.id); taken = true; }
        if let Some((app, count, open)) = stack {
            let text = if open { tr("Daha az", "Show less").to_owned() } else { format!("+{}", count - 1) };
            let st = TextStyle::new(11.5, 640).center();
            let w = ui.measure(&text, &st).x + 18.0;
            let chip = rect(r.right() - w - 12.0, r.bottom() - 28.0, w, 20.0);
            if text_button(ui, id(("more", app)), chip, &text, None).click { if open { self.open.retain(|a| a != app); } else { self.open.push(app.clone()); } taken = true; }
        }
        if t.click && !taken { let app = n.app_id.clone(); self.away(cx, n.id); if !app.is_empty() { sv::open_app(cx, &app); } cx.act(Action::Hide(Panel::Centre)); }
    }
    fn away(&mut self, cx: &mut Cx, n: u32) {
        if let Some(l) = cx.services.notes() { l.remove(n); }
        cx.services.notifications = cx.services.notifications.iter().filter(|x| x.id != n).cloned().collect();
    }
}

fn t_x(ui: &Ui, v: f32) -> f32 { v * ui.scale() }
fn at_of(ui: &Ui, cx: &Cx, p: Vec2) -> At { let (screen, area) = cx.drawing; At { screen, x: area.x + p.x * ui.scale(), y: area.y + p.y * ui.scale() } }

impl View for Centre {
    fn area(&mut self, cx: &mut Cx, screen: &Screen, _: At) -> Rect {
        let k = screen.scale;
        let w = (NOTES + G + DAY + if cx.settings.centre_cards.is_empty() { 0.0 } else { G + DAY } + SIDE * 2.0) * k;
        let top = if cx.has_bar() { bar::HEIGHT } else { 0.0 } + 10.0;
        let bottom = if cx.dock_hides() == settings::Hide::Never { cx.settings.dock_size * 1.34 + 14.0 } else { 10.0 };
        let h = (screen.area.h / k - top - bottom).min(1180.0) + SIDE * 2.0;
        rect((screen.area.right() - w + (SIDE - 10.0) * k).round(), (screen.area.y + (top - SIDE) * k).round(), w.round(), (h * k).round())
    }

    fn opened(&mut self, cx: &mut Cx) {
        *self = Centre::default();
        if let Some(n) = cx.services.notes() { n.refresh(); }
    }

    fn typed(&mut self, c: char, _: &mut Cx) { if self.undo.is_some() { self.undo = None; } self.field.typed(c); }
    fn key(&mut self, k: KeyPress, cx: &mut Cx) -> bool {
        match k.code {
            0x0D => { self.add(cx); true }
            0x09 if !self.field.is_empty() => { let now = self.understood().is_none_or(|s| s.1); self.task = Some(!now); true }
            0x1B if !self.field.is_empty() => { self.field.set(""); self.task = None; true }
            _ => self.field.key(k),
        }
    }

    fn draw(&mut self, ui: &mut Ui, cx: &mut Cx, room: Room) -> Option<Rect> {
        // Beside the tiles there is nothing: a click there means away.
        if ui.back(id("nothing"), room.all()).click { cx.act(Action::Hide(Panel::Centre)); }
        cx.redraw_in(crate::time::now().ms_to_next(false));
        let shift = |i: f32| (1.0 - room.open) * (20.0 + 14.0 * i);
        let mut all = room.all().inset(SIDE);
        ui.save();
        // On a narrow screen the third column would lie beyond the edge: then everything is a little smaller.
        let beyond = cx.screens.get(room.screen).map_or(0.0, |s| (s.info.area.x - room.area.x) / room.scale - SIDE + 8.0);
        if beyond > 0.0 { let k = 1.0 - beyond / all.w; ui.zoom(vec2(all.right(), all.y), k); all.h /= k; }
        self.tall = all.h;
        ui.save();
        ui.translate(shift(0.0), 0.0);
        let mut r = rect(all.right() - DAY, all.y, DAY, all.h);
        ui.arrive(0, rect(r.x, r.y, r.w, 150.0), room.open);
        let h = self.weather(ui, cx, r) + G; r.cut_top(h);
        ui.restore();
        ui.arrive(2, rect(r.x, r.y, r.w, 256.0), room.open);
        let h = self.calendar(ui, cx, r) + G; r.cut_top(h);
        ui.restore();
        let want = within(self.day_h + 60.0, 190.0, r.h);
        let h = ui.spring(id("day height"), want, Feel::new(0.3, 0.95));
        ui.arrive(4, rect(r.x, r.y, r.w, h.min(r.h)), room.open);
        self.today(ui, cx, rect(r.x, r.y, r.w, h.min(r.h)));
        ui.restore();
        ui.restore();
        ui.save();
        ui.translate(shift(1.0), 0.0);
        self.notes(ui, cx, rect(all.right() - DAY - G - NOTES, all.y, NOTES, all.h), room.open);
        ui.restore();
        if !cx.settings.centre_cards.is_empty() {
            ui.save();
            ui.translate(shift(2.0), 0.0);
            self.beside(ui, cx, rect(all.right() - DAY * 2.0 - G * 2.0 - NOTES, all.y, DAY, all.h), room.screen, room.open);
            ui.restore();
        }
        ui.restore();
        Some(room.all())
    }
}
