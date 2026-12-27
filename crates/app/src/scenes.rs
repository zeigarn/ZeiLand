// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Scenes: several switches turned at once, by hand, by the clock, by the sun or because a game runs, and all put
//! back at the end. What was turned is written down with the settings, so a restart in between loses nothing; what
//! the user turned by hand meanwhile is left as it is.
use std::{path::PathBuf, time::{Duration, Instant}};

use zei_core::settings::{Pace, Scene, SceneKind, When};
use zei_gfx::icon;
use zei_machine::power::Mode;

use crate::{cx::{Action, Cx}, island::{Face, Notice}, services as sv, time::{self, Now}, tr, widgets::*};

#[derive(Default)]
pub struct Scenes {
    /// What the user chose, until the clock has its say again.
    hand: [Option<bool>; 3],
    auto: [bool; 3],
    pub on: [bool; 3],
    /// The game that filled the screen, as long as it runs.
    pub game: Option<(u32, PathBuf)>,
    due: Option<Instant>,
    minute: Option<u32>,
}

/// Which counts first where two want something else.
const ORDER: [usize; 3] = [1, 0, 2];

pub fn name(k: SceneKind) -> &'static str { match k { SceneKind::Work => tr("Çalışma", "Work"), SceneKind::Game => tr("Oyun", "Game"), SceneKind::Evening => tr("Akşam", "Evening") } }
pub fn glyph(k: SceneKind) -> char { match k { SceneKind::Work => icon::BRIEFCASE, SceneKind::Game => icon::GAME_CONTROLLER, SceneKind::Evening => icon::MOON_STARS } }
pub fn color(k: SceneKind) -> zei_core::Color { match k { SceneKind::Work => BLUE, SceneKind::Game => GREEN, SceneKind::Evening => ORANGE } }
pub fn clock(minutes: u32) -> String { format!("{:02}:{:02}", minutes / 60 % 24, minutes % 60) }

fn within(from: u32, to: u32, m: u32) -> bool { if from <= to { from <= m && m < to } else { m >= from || m < to } }

/// Whether a scene is on by itself now. `sun`: when it rises and sets, in minutes of the clock on the wall.
fn by_itself(s: &Scene, now: &Now, sun: Option<(u32, u32)>, game: bool) -> bool {
    let m = now.hour * 60 + now.minute;
    match s.when {
        When::Hand => false,
        When::Game => game,
        When::Hours => within(s.from, s.to, m) && {
            // After midnight it is still the evening of the day before.
            let day = if s.from > s.to && m < s.to { (now.weekday + 6) % 7 } else { now.weekday };
            !s.weekdays || (1..=5).contains(&day)
        },
        When::Sun => { let (rise, set) = sun.unwrap_or((s.to, s.from)); within(set, rise, m) }
    }
}

/// Sunrise and sunset today on this clock; None without a place.
pub fn sun(cx: &Cx) -> Option<(u32, u32)> {
    let p = cx.settings.weather_place.as_ref()?;
    let now = time::now();
    match zei_brain::sun::sun(p.latitude, p.longitude, zei_brain::sun::day_of_year(now.year, now.month, now.day)) {
        zei_brain::sun::Sun::Rises { rise, set } => { let here = |v: f64| (v as i64 + time::ahead() as i64).rem_euclid(1440) as u32; Some((here(rise), here(set))) }
        _ => None,
    }
}

pub fn toggle(cx: &mut Cx, k: SceneKind) {
    let i = k as usize;
    cx.scenes.hand[i] = Some(!cx.scenes.on[i]);
    look(cx, true);
}
pub fn active(cx: &Cx) -> Option<&Scene> { ORDER.iter().filter(|i| cx.scenes.on[**i]).find_map(|i| cx.settings.scenes.get(*i)) }
pub fn aside(cx: &Cx) -> bool { cx.settings.scenes.iter().zip(cx.scenes.on).any(|(s, on)| on && s.aside) }

impl Scenes { /** Looks again a little later. */ pub fn due_in(&mut self, t: Duration) { self.due = Some(Instant::now() + t); } }

/// The scenes in the settings were changed.
pub fn changed(cx: &mut Cx) { cx.scenes.due = Some(Instant::now()); }

/// When it begins or ends, in few words.
pub fn when(cx: &Cx, i: usize) -> String {
    let Some(s) = cx.settings.scenes.get(i) else { return String::new() };
    let on = cx.scenes.on[i];
    let ends = |m: u32| format!("{} {}", tr("Bitiş", "Until"), clock(m));
    match (s.when, on) {
        (When::Hours, true) if cx.scenes.auto[i] => ends(s.to),
        (When::Sun, true) if cx.scenes.auto[i] => ends(sun(cx).map_or(s.to, |s| s.0)),
        (_, true) => tr("Açık", "On").into(),
        (When::Hand, _) => tr("Kapalı", "Off").into(),
        (When::Hours, _) => format!("{} – {}", clock(s.from), clock(s.to)),
        (When::Sun, _) => format!("{} · {}", tr("Gün batımında", "At sunset"), clock(sun(cx).map_or(s.from, |s| s.1))),
        (When::Game, _) => tr("Oyun açılınca", "When a game runs").into(),
    }
}

/// Looks at the clock when it is time to. Says when to come back.
pub fn tick(cx: &mut Cx) -> Option<Instant> {
    let now = Instant::now();
    let wall = time::now();
    let timed = cx.settings.scenes.iter().any(|s| s.when != When::Hand);
    let first = cx.scenes.minute.is_none();
    if first || timed && cx.scenes.minute != Some(wall.minute) || cx.scenes.due.is_some_and(|t| t <= now) {
        cx.scenes.minute = Some(wall.minute);
        if first { cx.scenes.due = Some(now); }
        look(cx, !first);
    }
    let next = timed.then(|| now + Duration::from_millis(wall.ms_to_next(false)));
    next.into_iter().chain(cx.scenes.due).min()
}

/// Sees which scenes are on, and turns what follows from that.
pub fn look(cx: &mut Cx, tell: bool) {
    let (now, sun, game) = (time::now(), sun(cx), cx.scenes.game.is_some());
    let again = cx.scenes.due.take().is_some();
    let (was, stood_aside) = (cx.scenes.on, aside(cx));
    for (i, s) in cx.settings.scenes.iter().enumerate().take(3) {
        let auto = by_itself(s, &now, sun, game);
        if auto != cx.scenes.auto[i] { cx.scenes.auto[i] = auto; cx.scenes.hand[i] = None; }
        cx.scenes.on[i] = cx.scenes.hand[i].unwrap_or(auto);
    }
    if was == cx.scenes.on && !again { return; }
    turn(cx);
    if aside(cx) != stood_aside { cx.act(Action::Rebuild); }
    if !tell { return; }
    for (i, was) in was.into_iter().enumerate().filter(|w| w.1 != cx.scenes.on[w.0]) {
        let Some(s) = cx.settings.scenes.get(i) else { continue };
        let title = if crate::english() { format!("{} {}", name(s.kind), if was { "off" } else { "on" }) } else { format!("{} modu {}", name(s.kind), if was { "kapandı" } else { "açıldı" }) };
        let c = if was { zei_core::CREAM.alpha(0.6) } else { color(s.kind) };
        cx.island.tell(Notice::short("scene", Face::Glyph(glyph(s.kind), c), title).seconds(2.4));
    }
}

/// How a switch stands: "on" or "off", or the power mode. None if this PC has none, or it is not known yet.
fn state(cx: &Cx, what: &str) -> Option<String> {
    let word = |b: bool| Some(if b { "on" } else { "off" }.to_owned());
    match what {
        "quiet" => cx.services.quiet.and_then(word),
        "night" => cx.services.night.and_then(word),
        "dark" => word(cx.dark),
        _ => cx.services.mode.map(|m| match m { Mode::Efficiency => "save", Mode::Balanced => "even", Mode::Performance => "fast" }.to_owned()),
    }
}
fn set(cx: &mut Cx, what: &str, to: &str) {
    match what {
        "quiet" => sv::set_quiet(cx, to == "on"),
        "night" => sv::set_night(cx, to == "on"),
        "dark" => sv::set_dark(cx, to == "on"),
        _ => sv::set_mode(cx, match to { "save" => Mode::Efficiency, "fast" => Mode::Performance, _ => Mode::Balanced }),
    }
}

/// What to do with one switch. `memory` is "before>what we made of it".
#[derive(Debug, PartialEq)]
struct Step { set: Option<String>, memory: Option<String> }
fn step(now: &str, wanted: Option<&str>, memory: Option<&str>) -> Step {
    match (wanted, memory.and_then(|m| m.split_once('>'))) {
        (Some(w), None) => Step { set: (w != now).then(|| w.into()), memory: Some(format!("{now}>{w}")) },
        (Some(w), Some((before, made))) if made != w => Step { set: (w != now).then(|| w.into()), memory: Some(format!("{before}>{w}")) },
        (Some(_), _) => Step { set: None, memory: memory.map(Into::into) },
        // Turned by the user in between: that stays.
        (None, Some((before, made))) => Step { set: (now == made && before != made).then(|| before.into()), memory: None },
        (None, None) => Step { set: None, memory: None },
    }
}

fn turn(cx: &mut Cx) {
    let on: Vec<Scene> = ORDER.iter().filter(|i| cx.scenes.on[**i]).filter_map(|i| cx.settings.scenes.get(*i).cloned()).collect();
    let any = |f: fn(&Scene) -> bool| on.iter().any(f).then_some("on");
    // What the program in front wants for itself goes before.
    let (no_night, its_pace) = crate::keep::wishes(cx);
    let pace = std::iter::once(its_pace).chain(on.iter().map(|s| s.pace)).find_map(|p| match p { Pace::Same => None, Pace::Save => Some("save"), Pace::Fast => Some("fast") });
    let night = if no_night { Some("off") } else { any(|s| s.night) };
    let mut memory = cx.settings.scene_memory.clone();
    for (what, wanted) in [("quiet", any(|s| s.quiet)), ("night", night), ("dark", any(|s| s.dark)), ("pace", pace)] {
        if wanted.is_none() && !memory.contains_key(what) { continue; }
        let Some(now) = state(cx, what) else {
            // Windows has not said yet how it stands.
            if cx.services.look.is_none() && !cx.services.stage { cx.scenes.due = Some(Instant::now() + Duration::from_secs(1)); }
            continue;
        };
        let s = step(&now, wanted, memory.get(what).map(String::as_str));
        if let Some(to) = &s.set { set(cx, what, to); }
        match s.memory { Some(m) => { memory.insert(what.into(), m); } None => { memory.remove(what); } }
    }
    if memory != cx.settings.scene_memory { cx.settings.scene_memory = memory; cx.save(); }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(weekday: u32, hour: u32, minute: u32) -> Now { Now { year: 2026, month: 12, day: 26, weekday, hour, minute, second: 0, ms: 0 } }

    #[test]
    fn the_clock_the_sun_and_the_days() {
        let e = Scene { when: When::Hours, from: 22 * 60, to: 7 * 60, weekdays: true, ..Scene::usual(SceneKind::Evening) };
        assert!(by_itself(&e, &at(5, 23, 0), None, false), "Friday evening");
        assert!(by_itself(&e, &at(6, 6, 59), None, false), "which lasts until Saturday morning");
        assert!(!by_itself(&e, &at(6, 23, 0), None, false) && !by_itself(&e, &at(1, 6, 0), None, false) && !by_itself(&e, &at(2, 7, 0), None, false));
        let s = Scene { when: When::Sun, weekdays: false, ..e };
        assert!(by_itself(&s, &at(3, 17, 45), Some((8 * 60 + 26, 17 * 60 + 41)), false));
        assert!(!by_itself(&s, &at(3, 9, 0), Some((8 * 60 + 26, 17 * 60 + 41)), false));
        assert!(by_itself(&s, &at(3, 22, 30), None, false), "without a place its own hours count");
        assert!(!by_itself(&Scene::usual(SceneKind::Game), &at(3, 22, 30), None, true), "by hand unless asked for");
    }

    #[test]
    fn puts_back_what_it_turned_and_nothing_else() {
        let s = step("off", Some("on"), None);
        assert_eq!(s, Step { set: Some("on".into()), memory: Some("off>on".into()) });
        assert_eq!(step("on", Some("on"), Some("off>on")), Step { set: None, memory: Some("off>on".into()) });
        assert_eq!(step("on", None, Some("off>on")), Step { set: Some("off".into()), memory: None });
        // Off by hand in between, or on from the start: left alone.
        assert_eq!(step("off", None, Some("off>on")), Step { set: None, memory: None });
        assert_eq!(step("on", None, Some("on>on")), Step { set: None, memory: None });
        // From one scene into another the first state is kept.
        assert_eq!(step("save", Some("fast"), Some("even>save")), Step { set: Some("fast".into()), memory: Some("even>fast".into()) });
    }
}
