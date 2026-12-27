// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Screen time: how long each program was in front today and before. Counted and kept on this computer only, and only
//! while the user wants it.
use std::time::{Duration, Instant};

use zei_brain::{usage::Usage, when::Date};
use zei_core::settings::Program;

use crate::{agenda::now, cx::Cx, island::{Face, Notice}, tr};

#[derive(Default)]
pub struct Counter {
    pub all: Usage, read: bool,
    /// Who was in front since when; what was counted of it already lies before.
    front: Option<(String, Instant)>,
    unsaved: u32, told: Vec<(Date, String)>,
    pub sitting: Sitting,
}

/// How long somebody has been at the PC without getting up.
#[derive(Default)]
pub struct Sitting { since: Option<Instant>, said: Option<Instant> }

impl Sitting {
    /// Whether it is time to say so: after `most`, and again a while later if nobody got up. Not into a game or a film.
    fn due(&mut self, now: Instant, still: Duration, most: Duration, busy: bool) -> Option<Duration> {
        if still >= REST { *self = Sitting::default(); return None; }
        let long = now.duration_since(*self.since.get_or_insert(now - still));
        if busy || long < most || self.said.is_some_and(|t| now.duration_since(t) < AGAIN) { return None; }
        self.said = Some(now);
        Some(long)
    }
}

const EVERY: Duration = Duration::from_secs(60);
/// So long without a key or a move and nothing running that is watched: nobody is there.
const AWAY: u32 = 5 * 60;

/// So long without touching the PC is a rest.
const REST: Duration = Duration::from_secs(4 * 60);
const AGAIN: Duration = Duration::from_secs(15 * 60);

/// Reminds of a rest, if the user wants that.
pub fn rest(cx: &mut Cx) -> Option<Instant> {
    if cx.settings.break_after == 0 || cx.services.stage { cx.usage.sitting = Sitting::default(); return None; }
    let still = Duration::from_secs(zei_machine::idle::still_for() as u64);
    if let Some(long) = cx.usage.sitting.due(Instant::now(), still, EVERY * cx.settings.break_after, cx.full) {
        let long = length(long.as_secs() as u32);
        cx.island.tell(Notice::long("rest", Face::Glyph(zei_gfx::icon::COFFEE, crate::widgets::ORANGE), if crate::english() { format!("{long} without a break") } else { format!("{long} ara vermeden") }).sub(tr("Kalk, biraz uzağa bak", "Get up and look into the distance")).seconds(12.0));
    }
    Some(Instant::now() + EVERY / 2)
}

/// Whether someone sees what is in front.
fn seen(cx: &Cx) -> bool {
    let still = zei_machine::idle::still_for();
    still < AWAY || still < 3 * 3600 && (cx.full || cx.services.player.as_ref().is_some_and(|p| p.playing))
}

pub fn read(cx: &mut Cx) {
    if std::mem::replace(&mut cx.usage.read, true) || cx.services.stage { return; }
    let (text, _) = zei_core::read_own(&cx.data.join("usage.json"), |t| Usage::load(t).is_some());
    cx.usage.all = text.and_then(|t| Usage::load(&t)).unwrap_or_default();
}
pub fn save(cx: &mut Cx) {
    if cx.services.stage || cx.trying || std::mem::take(&mut cx.usage.unsaved) == 0 { return; }
    zei_core::write_later(&cx.data.join("usage.json"), cx.usage.all.text());
}
/// All of it is gone at once, on the disk too.
pub fn forget(cx: &mut Cx) { (cx.usage.all, cx.usage.unsaved) = (Usage::default(), 1); save(cx); }

/// Counts for whoever was in front since the last time. Says when to look again.
pub fn tick(cx: &mut Cx) -> Option<Instant> {
    if !cx.settings.screen_time || cx.services.stage { cx.usage.front = None; return None; }
    read(cx);
    let front = cx.windows.get(cx.windows.active).map(|w| w.app.clone());
    let same = cx.usage.front.as_ref().map(|f| &f.0) == front.as_ref();
    if let Some((app, since)) = cx.usage.front.clone() {
        let gone = since.elapsed();
        if same && gone < EVERY { return Some(since + EVERY); }
        // After a sleep a long time has gone by that nobody saw.
        if gone < EVERY * 3 && seen(cx) {
            let today = now().date;
            cx.usage.all.add(today, &app, gone.as_secs_f32().round() as u32);
            cx.usage.unsaved += 1;
            enough(cx, today, &app);
        }
        if cx.usage.unsaved >= 5 { save(cx); }
    }
    cx.usage.front = front.map(|a| (a, Instant::now()));
    cx.usage.front.is_some().then(|| Instant::now() + EVERY)
}

/// Says it once a day when a program has had the time the user gave it.
fn enough(cx: &mut Cx, today: Date, app: &str) {
    let Some(most) = cx.settings.programs.get(app).map(|p: &Program| p.minutes).filter(|m| *m > 0) else { return };
    let gone = cx.usage.all.of(today, app);
    let key = (today, app.to_owned());
    if gone < most * 60 || cx.usage.told.contains(&key) { return; }
    cx.usage.told.push(key);
    let name = cx.app_name(app);
    cx.island.tell(Notice::long("enough", Face::App(app.into()), if crate::english() { format!("{} in {name} today", length(gone)) } else { format!("Bugün {name}: {}", length(gone)) }).sub(tr("Kendine koyduğun süre doldu", "The time you gave yourself is up")).seconds(12.0));
}

pub fn length(s: u32) -> String {
    let m = (s + 30) / 60;
    if m >= 60 { format!("{} {} {} {}", m / 60, tr("sa", "h"), m % 60, tr("dk", "min")) } else { format!("{m} {}", tr("dk", "min")) }
}

pub fn pretend(cx: &mut Cx) {
    let today = now().date;
    for d in 0..7i64 { for (i, a) in ["Brave", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "Microsoft.Windows.Explorer"].iter().enumerate() { cx.usage.all.add(today.plus(-d), a, (5400 / (i as u32 + 1)) + 1700 * ((d as u32 * 5 + i as u32) % 4)); } }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rest_is_due() {
        let (start, min) = (Instant::now(), Duration::from_secs(60));
        let mut s = Sitting::default();
        let mut ask = |m: u32, still: u32, busy| s.due(start + min * m, min * still, min * 45, busy).is_some();
        assert!(!ask(0, 0, false) && !ask(44, 0, false) && !ask(45, 0, true));
        assert!(ask(46, 0, false) && !ask(47, 0, false) && !ask(60, 1, false) && ask(61, 0, false));
        // Got up: it starts anew.
        assert!(!ask(70, 5, false) && !ask(75, 0, false) && !ask(110, 0, false) && ask(120, 0, false));
    }
}
