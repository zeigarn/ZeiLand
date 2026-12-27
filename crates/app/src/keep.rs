// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! What is kept about windows: what a program is to be like whenever it opens or is in front, one program that slides
//! in from the top at a key, sets of windows that belong together, what was closed last, and what was put off.
use std::{collections::HashMap, path::PathBuf, time::{Duration, Instant}};

use zei_core::{Rect, rect, settings::{KeptWindow, Pace, Program, Spot, WindowSet}};
use zei_gfx::icon;
use zei_shell::places::{self, Stand};

use crate::{cx::{Action, Cx}, island::{Face, Notice}, tr, widgets::*};

struct Known { app: String, title: String, stand: Option<Stand> }
/// A window that was closed.
#[derive(Clone)]
pub struct Closed { pub app: String, pub title: String, stand: Option<Stand> }
struct Waiting { app: String, stand: Stand, screen: usize, until: Instant }
struct Later { at: Instant, window: isize, title: String }

#[derive(Default)]
pub struct Keep {
    known: Option<HashMap<isize, Known>>,
    /// The newest last.
    pub closed: Vec<Closed>,
    /// Programs started for a set, whose windows have not come yet.
    waiting: Vec<Waiting>,
    due: Vec<(Instant, isize, Rect, bool)>,
    drawer: Option<isize>, out: bool, called: Option<Instant>,
    snoozed: Vec<Later>,
    arranged: Option<places::Before>,
    awake: bool, front: String,
    last: Last,
}

/// The windows of the last time, to be brought back after a restart.
#[derive(Default)]
struct Last { before: Vec<KeptWindow>, offer: Option<Instant>, now: Vec<KeptWindow>, write: Option<Instant> }

pub fn rule<'a>(cx: &'a Cx, app: &str) -> Option<&'a Program> { cx.settings.programs.iter().find(|p| p.0.eq_ignore_ascii_case(app)).map(|p| p.1) }
/// Its notices are not shown and not counted.
pub fn hushed(cx: &Cx, app: &str) -> bool { !cx.settings.programs.is_empty() && rule(cx, app).is_some_and(|p| p.quiet) }
/// What the program in front wants: no night light, and a pace of its own.
pub fn wishes(cx: &Cx) -> (bool, Pace) { cx.windows.get(cx.windows.active).and_then(|w| rule(cx, &w.app)).map_or((false, Pace::Same), |p| (p.no_night, p.pace)) }

fn spot(s: Spot, free: Rect) -> Option<(Rect, bool)> {
    let part = |x: f32, y: f32, w: f32, h: f32| rect((free.x + free.w * x).round(), (free.y + free.h * y).round(), (free.w * w).round(), (free.h * h).round());
    Some(match s { Spot::Same => return None, Spot::Left => (part(0.0, 0.0, 0.5, 1.0), false), Spot::Right => (part(0.5, 0.0, 0.5, 1.0), false), Spot::Middle => (part(0.15, 0.09, 0.7, 0.82), false), Spot::Whole => (free, true) })
}

/// The list of windows was read again: what came, what went, what is in front now.
pub fn seen(cx: &mut Cx) {
    let now = Instant::now();
    let first = cx.keep.known.is_none();
    let mut known = cx.keep.known.take().unwrap_or_default();
    let list = cx.windows.list.clone();
    for w in &list {
        let new = !known.contains_key(&w.hwnd);
        let stand = places::stand(w.hwnd);
        let k = known.entry(w.hwnd).or_insert_with(|| Known { app: w.app.clone(), title: String::new(), stand });
        (k.app, k.title) = (w.app.clone(), w.title.clone());
        if stand.is_some_and(|s| !s.small) || k.stand.is_none() { k.stand = stand; }
        if new && !first { arrived(cx, w.hwnd, &w.app, now); }
    }
    // What is only out of sight, on another desktop, has not been closed.
    let gone: Vec<isize> = known.keys().copied().filter(|h| !places::exists(*h)).collect();
    for h in gone {
        let Some(k) = known.remove(&h) else { continue };
        if cx.keep.drawer == Some(h) { (cx.keep.drawer, cx.keep.out, cx.keep.called) = (None, false, None); }
        cx.keep.snoozed.retain(|s| s.window != h);
        cx.keep.closed.retain(|c| c.app != k.app || c.title != k.title);
        cx.keep.closed.push(Closed { app: k.app, title: k.title, stand: k.stand });
        if cx.keep.closed.len() > 12 { cx.keep.closed.remove(0); }
    }
    cx.keep.known = Some(known);
    if first { remember_last_time(cx, now); }

    // The drawer goes when the user turns to something else.
    let active = cx.windows.active;
    if cx.keep.out && cx.settings.drawer_leaves && Some(active) != cx.keep.drawer && cx.windows.get(active).is_some() && cx.keep.called.is_none_or(|t| t.elapsed().as_millis() > 700) { put_away(cx); }

    let front = cx.windows.get(active).map(|w| w.app.clone()).unwrap_or_default();
    if front != cx.keep.front {
        // Not at once: on the way through several windows nothing is to flicker.
        if cx.settings.programs.values().any(|p| p.no_night || p.pace != Pace::Same) { cx.scenes.due_in(Duration::from_millis(1200)); }
        let awake = rule(cx, &front).is_some_and(|p| p.awake);
        if awake != cx.keep.awake { cx.keep.awake = awake; crate::host::keep_screen_on(crate::host::Awake::Program, awake); }
        cx.keep.front = front;
    }
    if cx.settings.reopen_last {
        let all = all_windows(cx);
        if all != cx.keep.last.now { cx.keep.last.now = all; cx.keep.last.write = Some(now + Duration::from_secs(20)); }
    }
}

fn arrived(cx: &mut Cx, h: isize, app: &str, now: Instant) {
    if cx.keep.called.is_some_and(|t| t.elapsed().as_secs() < 20) && cx.keep.drawer.is_none() && drawer_app(cx).is_some_and(|a| a.eq_ignore_ascii_case(app)) {
        cx.keep.drawer = Some(h);
        return pull_out(cx, h);
    }
    if !places::sizable(h) { return; }
    if let Some(i) = cx.keep.waiting.iter().position(|w| w.until > now && w.app.eq_ignore_ascii_case(app)) {
        let w = cx.keep.waiting.remove(i);
        let free = cx.screens.get(w.screen).map_or_else(|| places::free_area(h), |s| places::free_area_of(s.info.handle));
        return places::stand_as(h, &w.stand, free);
    }
    let Some(p) = rule(cx, app).cloned() else { return };
    if p.top { places::on_top(h, true); }
    if let Some((area, whole)) = spot(p.place, places::free_area(h)) {
        // Programs like to put themselves somewhere a moment after they show up.
        for ms in [120, 520] { cx.keep.due.push((now + Duration::from_millis(ms), h, area, whole)); }
    }
}

/// Does what is due. Says when to come back.
pub fn tick(cx: &mut Cx) -> Option<Instant> {
    let now = Instant::now();
    if cx.keep.due.iter().any(|d| d.0 <= now) {
        let (ready, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut cx.keep.due).into_iter().partition(|d| d.0 <= now);
        cx.keep.due = rest;
        for (_, h, area, whole) in ready {
            let is = zei_shell::windows::seen_rect(h);
            if whole { if places::stand(h).is_some_and(|s| !s.whole) { places::whole(h); } }
            else if (is.x - area.x).abs() + (is.y - area.y).abs() + (is.w - area.w).abs() + (is.h - area.h).abs() > 12.0 && !crate::host::pressed() { places::put(h, area); }
        }
    }
    if cx.keep.snoozed.iter().any(|s| s.at <= now) && !cx.full {
        let i = cx.keep.snoozed.iter().position(|s| s.at <= now).unwrap();
        let s = cx.keep.snoozed.remove(i);
        cx.windows.flashing.insert(s.window);
        let h = s.window;
        let face = cx.windows.get(h).map_or(Face::Glyph(icon::ALARM, ORANGE), |w| Face::App(w.app.clone()));
        cx.island.tell(Notice::long("later", face, s.title).sub(tr("Ertelediğin pencere", "The window you put off")).seconds(20.0).button(tr("Göster", "Show"), move |cx| cx.act(Action::Activate(h))));
    }
    if cx.keep.last.offer.is_some_and(|t| t <= now) { cx.keep.last.offer = None; offer_last_time(cx); }
    if cx.keep.last.write.is_some_and(|t| t <= now) {
        cx.keep.last.write = None;
        zei_core::write_later(&last_file(cx), WindowSet { name: String::new(), windows: cx.keep.last.now.clone() }.text());
    }
    cx.keep.waiting.retain(|w| w.until > now);
    cx.keep.due.iter().map(|d| d.0).chain(cx.keep.snoozed.iter().map(|s| s.at.max(now + Duration::from_secs(1)))).chain(cx.keep.last.offer).chain(cx.keep.last.write).min()
}

// ---- The drawer ----

pub fn drawer_app(cx: &Cx) -> Option<String> {
    cx.settings.drawer.clone().or_else(|| ["Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App"].iter().find(|a| cx.apps.by_id(a).is_some()).map(|a| a.to_string()))
}

/// Slides the program in, or out again; starts it if it does not run.
pub fn drawer(cx: &mut Cx) {
    if cx.services.stage { return; }
    let Some(app) = drawer_app(cx) else { return };
    if cx.keep.drawer.is_some_and(|h| !places::exists(h) || !cx.windows.get(h).is_none_or(|w| w.app.eq_ignore_ascii_case(&app))) { (cx.keep.drawer, cx.keep.out, cx.keep.called) = (None, false, None); }
    match cx.keep.drawer {
        Some(_) if cx.keep.out => put_away(cx),
        Some(h) => pull_out(cx, h),
        // Pressed again while the program is still on its way: one is enough.
        None if cx.keep.called.is_some_and(|t| t.elapsed().as_secs() < 8) => {}
        None => {
            cx.keep.called = Some(Instant::now());
            // A window that is open already is taken, if there is just one; otherwise the drawer gets one of its own.
            let open: Vec<isize> = cx.windows.of(&app).map(|w| w.hwnd).collect();
            if let [one] = open[..] { cx.keep.drawer = Some(one); pull_out(cx, one); } else { cx.launch(&app); }
        }
    }
}
fn pull_out(cx: &mut Cx, h: isize) {
    let Some(s) = cx.screens.get(cx.screen_in_use()) else { return };
    let (free, k) = (places::free_area_of(s.info.handle), s.info.scale);
    let tall = (free.h * cx.settings.drawer_height).round();
    let wide = (free.w * 0.78).max((900.0 * k).min(free.w)).round();
    places::slide_in(h, rect((free.cx() - wide / 2.0).round(), free.y + 6.0 * k, wide, tall));
    (cx.keep.out, cx.keep.called) = (true, Some(Instant::now()));
}
fn put_away(cx: &mut Cx) { if let Some(h) = cx.keep.drawer { places::slide_out(h); } cx.keep.out = false; }

// ---- Beside each other ----

/// Puts the windows of the screen in use beside each other; once more, and they stand as before.
pub fn arrange(cx: &mut Cx) {
    if cx.services.stage { return; }
    if let Some(b) = cx.keep.arranged.take() {
        let was: Vec<isize> = b.windows().collect();
        // Only as long as nothing came or was moved since: then they are arranged anew.
        if was.iter().all(|h| places::exists(*h)) && was.len() == here(cx).len() && was.iter().all(|h| here(cx).contains(h)) { return b.back(); }
    }
    let all: Vec<isize> = here(cx).into_iter().take(12).collect();
    let Some(s) = cx.screens.get(cx.screen_in_use()) else { return };
    if all.is_empty() { return; }
    cx.keep.arranged = Some(places::remember(&all));
    for (h, r) in all.iter().zip(places::tiles(places::free_area_of(s.info.handle), all.len(), 10.0 * s.info.scale)) { places::put(*h, r); }
}
/// The windows on the screen in use that can be given a size, the one used last first.
fn here(cx: &Cx) -> Vec<isize> {
    let Some(screen) = cx.screens.get(cx.screen_in_use()).map(|s| s.info.handle) else { return vec![] };
    cx.windows.recent.iter().copied().filter(|h| cx.windows.get(*h).is_some_and(|w| !w.minimized && w.screen == screen) && places::sizable(*h) && (cx.keep.drawer != Some(*h) || !cx.keep.out)).collect()
}

// ---- Closed, put off ----

pub fn reopen(cx: &mut Cx) {
    let Some(c) = cx.keep.closed.pop() else { return cx.island.tell(Notice::short("closed", Face::Glyph(icon::CLOCK_COUNTER_CLOCKWISE, zei_core::CREAM.alpha(0.6)), tr("Kapanan pencere yok", "Nothing was closed"))) };
    wait_for(cx, &c.app, c.stand.unwrap_or(Stand { part: [0.15, 0.09, 0.7, 0.82], ..Default::default() }), cx.screen_in_use());
    cx.launch(&c.app);
}
fn wait_for(cx: &mut Cx, app: &str, stand: Stand, screen: usize) { cx.keep.waiting.push(Waiting { app: app.into(), stand, screen, until: Instant::now() + Duration::from_secs(30) }); }

/// Out of the way now, and back on the island's word later.
pub fn put_off(cx: &mut Cx, h: isize, minutes: u64) {
    let title = cx.windows.get(h).map(|w| w.title.clone()).unwrap_or_default();
    cx.keep.snoozed.retain(|s| s.window != h);
    cx.keep.snoozed.push(Later { at: Instant::now() + Duration::from_secs(minutes * 60), window: h, title });
    cx.act(Action::Minimize(h));
    let back = crate::scenes::clock({ let n = crate::time::now(); ((n.hour * 60 + n.minute) as u64 + minutes) as u32 % 1440 });
    cx.island.tell(Notice::short("later", Face::Glyph(icon::ALARM, ORANGE), if crate::english() { format!("Back at {back}") } else { format!("{back}'de hatırlatılacak") }).seconds(2.4));
}

// ---- Sets ----

fn all_windows(cx: &Cx) -> Vec<KeptWindow> {
    // From the back to the front, so that they lie over each other as before when they are put back.
    cx.windows.recent.iter().rev().filter_map(|h| {
        let w = cx.windows.get(*h)?;
        if w.app.starts_with("window:") || cx.keep.drawer == Some(*h) { return None; }
        let s = places::stand(*h)?;
        // To a thousandth: a hair's breadth is no change.
        Some(KeptWindow { app: w.app.clone(), title: w.title.clone(), screen: cx.screen_of(w.screen) as u32, part: s.part.map(|v| (v * 1000.0).round() / 1000.0), whole: s.whole, small: s.small })
    }).collect()
}

pub fn keep_set(cx: &mut Cx, name: &str) {
    let name = name.trim().to_owned();
    if name.is_empty() { return; }
    let windows: Vec<KeptWindow> = if cx.services.stage { cx.windows.list.iter().map(|w| KeptWindow { app: w.app.clone(), title: w.title.clone(), part: [0.0, 0.0, 0.5, 1.0], ..Default::default() }).collect() } else { all_windows(cx).into_iter().filter(|w| !w.small).collect() };
    let n = windows.len();
    cx.settings.sets.retain(|s| !s.name.eq_ignore_ascii_case(&name));
    cx.settings.sets.push(WindowSet { name: name.clone(), windows });
    cx.save();
    cx.island.tell(Notice::short("set", Face::Glyph(icon::LAYOUT, accent()), name).sub(if crate::english() { format!("{n} windows kept") } else { format!("{n} pencere kaydedildi") }).seconds(2.4));
}
pub fn open_set(cx: &mut Cx, name: &str) { if let Some(s) = cx.settings.sets.iter().find(|s| s.name == name).cloned() { bring(cx, &s.windows); } }

/// Every window of the list where it belongs: open ones are moved, the others started.
fn bring(cx: &mut Cx, set: &[KeptWindow]) {
    if cx.services.stage { return; }
    let mut used: Vec<isize> = vec![];
    for k in set {
        let stand = Stand { part: k.part, whole: k.whole, small: k.small };
        let screen = (k.screen as usize).min(cx.screens.len().saturating_sub(1));
        let free: Vec<(isize, bool)> = cx.windows.of(&k.app).filter(|w| !used.contains(&w.hwnd)).map(|w| (w.hwnd, w.title == k.title)).collect();
        match free.iter().find(|w| w.1).or(free.first()) {
            Some((h, _)) => { used.push(*h); if let Some(s) = cx.screens.get(screen) { places::stand_as(*h, &stand, places::free_area_of(s.info.handle)); } if !k.small { cx.act(Action::Activate(*h)); } }
            None => { wait_for(cx, &k.app, stand, screen); cx.launch(&k.app); }
        }
    }
}

fn last_file(cx: &Cx) -> PathBuf { cx.data.join("last-windows.json") }

fn remember_last_time(cx: &mut Cx, now: Instant) {
    if cx.services.stage || cx.trying || !cx.settings.reopen_last { return; }
    cx.keep.last.before = WindowSet::load(&last_file(cx)).windows;
    // Only after a start of the PC, and once the programs that start by themselves are there.
    let up = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() } / 1000;
    if up < 420 && !cx.keep.last.before.is_empty() { cx.keep.last.offer = Some(now + Duration::from_secs(12)); }
}
fn offer_last_time(cx: &mut Cx) {
    let missing: Vec<KeptWindow> = cx.keep.last.before.iter().filter(|k| cx.windows.of(&k.app).next().is_none() && (cx.apps.by_id(&k.app).is_some() || k.app.starts_with("path:"))).cloned().collect();
    if missing.is_empty() { return; }
    offer(cx, missing);
}
fn offer(cx: &mut Cx, missing: Vec<KeptWindow>) {
    let n = missing.len();
    let mut names: Vec<String> = vec![];
    for m in &missing { let a = cx.app_name(&m.app); if !names.contains(&a) { names.push(a); } }
    let more = names.len().saturating_sub(3);
    names.truncate(3);
    let sub = names.join(", ") + &if more > 0 { format!(" +{more}") } else { String::new() };
    let title = if crate::english() { format!("Open the {n} windows of last time?") } else { format!("Son açık {n} pencere açılsın mı?") };
    cx.island.tell(Notice::long("last", Face::Glyph(icon::CLOCK_COUNTER_CLOCKWISE, accent()), title).sub(sub).seconds(20.0).button(tr("Aç", "Open"), move |cx| bring(cx, &missing)));
}
/// For the stage.
pub fn pretend_last_time(cx: &mut Cx) { let all = cx.windows.list.iter().map(|w| KeptWindow { app: w.app.clone(), title: w.title.clone(), ..Default::default() }).collect(); offer(cx, all); }
