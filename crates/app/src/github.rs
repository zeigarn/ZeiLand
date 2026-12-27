// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! What the user did on GitHub, from the public page: no key, no sign-in, only the name is asked for.
use std::{sync::Arc, time::{Duration, Instant}};

use zei_brain::github::{self, Day};

use crate::{cx::Cx, services::News};

#[derive(Default)]
pub struct Work { pub days: Arc<[Day]>, /** The name could not be found, or nobody answered. */ pub failed: bool, of: String, asked: Option<Instant> }

/// Whoever shows it asks; the page is read again twice an hour.
pub fn want(cx: &mut Cx) {
    let name = cx.settings.github.clone();
    if cx.services.stage || !github::is_name(&name) { return; }
    let w = &mut cx.services.work;
    if w.of != name { *w = Work { of: name.clone(), ..Default::default() }; }
    let wait = Duration::from_secs(if w.failed { 120 } else { 30 * 60 });
    if let Some(t) = w.asked && t.elapsed() < wait { return cx.redraw_in((wait - t.elapsed()).as_millis() as u64 + 100); }
    w.asked = Some(Instant::now());
    let post = cx.services.mail();
    zei_machine::http::fetch(zei_machine::http::Request { limit: 4 << 20, ..zei_machine::http::Request::new(github::address(&name)) }, move |r| post(News::Work(name, r.map(|b| github::days(&String::from_utf8_lossy(&b))).unwrap_or_default())));
}

pub fn heard(cx: &mut Cx, name: String, days: Vec<Day>) {
    let w = &mut cx.services.work;
    if w.of != name { return; }
    w.failed = days.is_empty();
    // Offline for a while: what was known stays.
    if !days.is_empty() { w.days = days.into(); }
}

pub fn pretend() -> Work {
    let today = crate::agenda::now().date;
    let days = (0..365i64).rev().map(|i| { let n = (i * 7919 + i * i * 31) % 23; let count = if n < 7 { 0 } else { (n - 6) as u32 }; Day { date: today.plus(-i), count, level: (count as u8).div_ceil(4).min(4) } }).collect::<Vec<_>>();
    Work { days: days.into(), ..Default::default() }
}
