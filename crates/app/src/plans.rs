// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! What is left of the limits of AI plans, from what other programs keep on this computer: Codex writes it into its
//! sessions, Claude Code tells its status line and answers when asked, and anything else may write a file or answer at an
//! address.
use std::{collections::HashMap, path::{Path, PathBuf}, sync::Arc, time::{Duration, Instant, SystemTime}};

use zei_brain::{limits::{self, Limit, Pace, Plan}, spent::Sums};
use zei_gfx::icon;

use crate::{cx::Cx, island::{Face, Notice}, said::unix, services::News, tr, widgets::*};

#[derive(Default)]
pub struct Plans { pub list: Arc<[Plan]>, /** What Claude Code used by our own count; None while it is not connected. */ pub spent: Option<Sums>, /** Whether that was looked for yet. */ pub looked: bool, asked: Option<Instant>, web: HashMap<String, (Instant, Option<Plan>)>, warned: Vec<(String, Option<i64>)> }

/// Where our own status line and any other program puts its numbers.
pub fn folder() -> PathBuf { crate::start::data().join("limits") }
pub fn codex() -> PathBuf { std::env::var_os("CODEX_HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(".codex")).join("sessions") }

const WEB: Duration = Duration::from_secs(5 * 60);

/// Whoever shows them asks; twice a minute it is looked for news.
pub fn want(cx: &mut Cx) { look(cx, crate::claude::OFTEN); }
/// Somebody looks at nothing else.
pub fn want_closely(cx: &mut Cx) { look(cx, crate::claude::CLOSELY); }
fn look(cx: &mut Cx, old: i64) {
    if cx.services.stage { return; }
    let (own, sources, post) = (cx.settings.plans_codex, cx.settings.plans_from.clone(), cx.services.mail());
    let p = &mut cx.services.plans;
    if let Some(t) = p.asked && t.elapsed() < Duration::from_secs(30) { return cx.redraw_in(30_100 - t.elapsed().as_millis() as u64); }
    p.asked = Some(Instant::now());
    let web: Vec<String> = sources.iter().filter(|s| s.starts_with("https://") && p.web.get(*s).is_none_or(|w| w.0.elapsed() > WEB)).cloned().collect();
    for u in web {
        p.web.entry(u.clone()).or_insert((Instant::now(), None)).0 = Instant::now();
        let post = post.clone();
        zei_machine::http::fetch(zei_machine::http::Request { limit: 256 << 10, ..zei_machine::http::Request::new(&u) }, move |r| post(News::Plan(u, r.ok().and_then(|b| limits::of_any(&String::from_utf8_lossy(&b), unix())))));
    }
    zei_shell::util::worker("plans", move || {
        let gather = || {
            let mut all: Vec<Plan> = files_of(&folder());
            if own && let Some(c) = newest_codex(&codex()) { all.push(c); }
            all.extend(sources.iter().filter(|s| !s.starts_with("https://")).filter_map(|s| of_file(Path::new(s))));
            all
        };
        post(News::Plans(gather()));
        let sums = crate::agents::state().limits.then(|| {
            let (now, wall) = (unix(), crate::agenda::now());
            // To the quarter of an hour, as the clocks of the world are.
            let ahead = ((wall.date.days() * 86_400 + wall.seconds() as i64 - now) as f64 / 900.0).round() as i64 * 900;
            crate::spent::look(&crate::agents::folder().join("projects"), &crate::start::data().join("claude-spent.bin"), now, ahead)
        });
        let wanted = sums.is_some();
        post(News::Spent(sums));
        // This takes some seconds, so it comes last.
        if wanted && crate::claude::ask(old) { post(News::Plans(gather())); }
    });
}

/// "1,2 milyon", "340 bin".
pub fn amount(n: u64) -> String {
    let (v, small, large) = (n as f64, tr(" bin", "K"), tr(" milyon", "M"));
    let one = |v: f64| { let s = format!("{v:.1}"); let s = s.strip_suffix(".0").map(str::to_owned).unwrap_or(s); if crate::english() { s } else { s.replace('.', ",") } };
    if n < 1000 { n.to_string() } else if v < 999_500.0 { if v < 9950.0 { format!("{}{small}", one(v / 1e3)) } else { format!("{:.0}{small}", v / 1e3) } } else if v < 99.5e6 { format!("{}{large}", one(v / 1e6)) } else { format!("{:.0}{large}", v / 1e6) }
}
/// Whether Claude itself said what is left.
pub fn claude_told(cx: &Cx) -> bool { cx.services.plans.list.iter().any(|p| p.name == "Claude") }

fn seconds(t: SystemTime) -> i64 { t.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64) }
fn of_file(p: &Path) -> Option<Plan> {
    let m = std::fs::metadata(p).ok().filter(|m| m.len() < 256 << 10)?;
    limits::of_any(&std::fs::read_to_string(p).ok()?, m.modified().map_or(0, seconds))
}
fn files_of(folder: &Path) -> Vec<Plan> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).take(12).collect();
    all.sort();
    all.iter().filter_map(|p| of_file(p)).collect()
}

/// The sessions lie in folders of year, month and day. Of the last few the newest that says something counts; of each
/// only the end is read, and of that only the lines about limits.
fn newest_codex(sessions: &Path) -> Option<Plan> {
    let sorted = |p: &Path| { let mut v: Vec<PathBuf> = std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect(); v.sort(); v.reverse(); v };
    let mut files: Vec<(SystemTime, PathBuf)> = vec![];
    'all: for year in sorted(sessions).into_iter().take(2) { for month in sorted(&year).into_iter().take(3) { for day in sorted(&month) {
        files.extend(sorted(&day).into_iter().filter(|f| f.extension().is_some_and(|e| e == "jsonl")).filter_map(|f| Some((std::fs::metadata(&f).ok()?.modified().ok()?, f))));
        if files.len() >= 12 { break 'all; }
    } } }
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    files.iter().take(6).find_map(|f| limits::of_codex(&tail(&f.1, 512 << 10)?))
}
fn tail(p: &Path, most: u64) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(p).ok()?;
    let n = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(n.saturating_sub(most))).ok()?;
    let mut b = vec![];
    f.read_to_end(&mut b).ok()?;
    Some(String::from_utf8_lossy(&b).into_owned())
}

pub fn heard(cx: &mut Cx, mut all: Vec<Plan>) {
    all.extend(cx.settings.plans_from.iter().filter_map(|u| cx.services.plans.web.get(u)?.1.clone()));
    all.truncate(8);
    cx.services.plans.list = all.into();
    warn(cx);
}
pub fn heard_one(cx: &mut Cx, from: String, p: Option<Plan>) {
    // One that did not answer keeps its last numbers.
    if let Some(p) = p { cx.services.plans.web.insert(from, (Instant::now(), Some(p))); cx.services.plans.asked = None; }
}

/// Once for each limit that is nearly gone.
fn warn(cx: &mut Cx) {
    let now = unix();
    for p in cx.services.plans.list.clone().iter() { for l in &p.limits {
        // The same moment is told a second earlier or later.
        let key = (format!("{} {}", p.name, name(l)), l.resets.map(|r| (r + 300) / 600));
        if l.left(now) > 0.1 || cx.services.plans.warned.contains(&key) { continue; }
        cx.services.plans.warned.push(key);
        // What was low before we looked is no news.
        if !cx.settings.plans_warn || now - p.at > 600 { continue; }
        let sub = [format!("{} {}", percent(l.left(now) * 100.0), tr("kaldı", "left")), again(l, now).unwrap_or_default()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
        cx.island.tell(Notice::long("plan low", Face::Glyph(icon::GAUGE, ORANGE), format!("{} · {}", p.name, name(l))).sub(sub).seconds(6.0));
    } }
}

/// "5 saat", "Hafta", or what the file calls it.
pub fn name(l: &Limit) -> String {
    if !l.label.is_empty() { return if l.label == "$" { tr("Harcama", "Spending").into() } else { l.label.clone() }; }
    match l.minutes {
        None => tr("Sınır", "Limit").into(), Some(10_080) => tr("Hafta", "Week").into(), Some(1440) => tr("Gün", "Day").into(), Some(m) if (40_000..46_000).contains(&m) => tr("Ay", "Month").into(),
        Some(m) if m % 1440 == 0 => format!("{} {}", m / 1440, tr("gün", "days")), Some(m) if m >= 60 => format!("{} {}", m / 60, tr("saat", "hours")), Some(m) => format!("{m} {}", tr("dk", "min")),
    }
}
fn span(s: i64) -> String {
    let (d, h, m) = (s / 86_400, s / 3600 % 24, s / 60 % 60);
    if d > 0 { format!("{d} {} {h} {}", tr("gün", "d"), tr("sa", "h")) } else if h > 0 { format!("{h} {} {m} {}", tr("sa", "h"), tr("dk", "min")) } else { format!("{} {}", m.max(1), tr("dk", "min")) }
}
/// When it starts over.
pub fn again(l: &Limit, now: i64) -> Option<String> { let s = l.resets? - now; Some(if s <= 0 { tr("yenilendi", "started over").into() } else if crate::english() { format!("starts over in {}", span(s)) } else { format!("{} sonra yenilenir", span(s)) }) }
/// The same in few letters.
pub fn soon(l: &Limit, now: i64) -> Option<String> { let s = l.resets? - now; Some(if s <= 0 { tr("yenilendi", "started over").into() } else if crate::english() { format!("in {}", span(s)) } else { format!("{} sonra", span(s)) }) }
/// Whether it lasts.
pub fn outlook(p: &Plan, l: &Limit, now: i64) -> Option<(String, bool)> {
    Some(match l.pace(p.at, now)? {
        Pace::Lasts => (tr("bu hızla yeter", "lasts at this pace").into(), true),
        Pace::Out(t) => (if crate::english() { format!("enough for {}", span(t - now)) } else { format!("{} yeter", span(t - now)) }, false),
    })
}
pub fn colour(left: f32) -> zei_core::Color { if left <= 0.1 { RED } else if left <= 0.25 { ORANGE } else { GREEN } }

pub fn pretend() -> Plans {
    let now = unix();
    let l = |used, minutes: u32, gone: f64| Limit { label: String::new(), used, resets: Some(now + (minutes as f64 * 60.0 * (1.0 - gone)) as i64), minutes: Some(minutes) };
    Plans { list: Arc::new([Plan { name: "Claude".into(), limits: vec![l(0.34, 300, 0.62), l(0.71, 10_080, 0.55)], at: now }, Plan { name: "Codex".into(), limits: vec![l(0.08, 300, 0.3), l(0.35, 10_080, 0.4)], at: now }]), ..Default::default() }
}
/// Claude alone, with what is left and what was used.
pub fn pretend_one() -> Plans { Plans { list: pretend().list.iter().take(1).cloned().collect(), spent: pretend_spent().spent, ..Default::default() } }

/// As it is for whoever works with Claude's own app: no word of what is left, only what was used.
pub fn pretend_spent() -> Plans { Plans { spent: Some(Sums { five_hours: 412_300, days: [820_000, 1_310_000, 260_000, 0, 1_740_000, 930_000, 1_240_000], answers: 186 }), ..Default::default() } }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_in_few_letters() {
        crate::set_english(false);
        assert_eq!([0, 999, 1500, 9999, 340_400, 999_600, 1_240_000, 12_000_000, 230_000_000].map(amount), ["0", "999", "1,5 bin", "10 bin", "340 bin", "1 milyon", "1,2 milyon", "12 milyon", "230 milyon"]);
    }

    #[test]
    fn the_newest_session_that_says_something() {
        let root = std::env::temp_dir().join(format!("zeiland-codex-{}", std::process::id()));
        let day = root.join("2026").join("12").join("26");
        std::fs::create_dir_all(&day).unwrap();
        let line = |a: u32| format!("{{\"timestamp\":\"2026-12-26T22:00:00Z\",\"payload\":{{\"rate_limits\":{{\"primary\":{{\"used_percent\":{a},\"window_minutes\":300,\"resets_at\":1798330360}}}}}}}}\n");
        std::fs::write(day.join("rollout-1.jsonl"), line(8)).unwrap();
        std::thread::sleep(Duration::from_millis(30));
        std::fs::write(day.join("rollout-2.jsonl"), "{\"nothing\":1}\n").unwrap();
        let p = newest_codex(&root).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!((p.name.as_str(), p.limits[0].used), ("Codex", 0.08));
        assert!(newest_codex(&root).is_none());
    }

    /// With what is really there; says only how much is left.
    #[test]
    #[ignore]
    fn of_this_pc() {
        let t = Instant::now();
        let p = newest_codex(&codex());
        println!("{:?} in {:?}", p.map(|p| p.limits.iter().map(|l| (name(l), l.left(unix()), again(l, unix()))).collect::<Vec<_>>()), t.elapsed());
        let t = Instant::now();
        let page = zei_machine::http::get(&zei_machine::http::Request { limit: 4 << 20, ..zei_machine::http::Request::new(zei_brain::github::address("torvalds")) }).unwrap();
        let d = zei_brain::github::days(&String::from_utf8_lossy(&page));
        println!("{} days, {} of them empty, {} in all, in {:?}", d.len(), d.iter().filter(|d| d.count == 0).count(), d.iter().map(|d| d.count).sum::<u32>(), t.elapsed());
        assert!(d.len() > 300);
    }
}
