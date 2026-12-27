// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Claude Code says how much of its limits is used when it is asked for /usage: here on this computer, with its own
//! sign-in and without a word to a model, so it costs nothing. We read no key of it and ask no server ourselves.
use std::{io::Read, os::windows::process::CommandExt, path::{Path, PathBuf}, process::{Command, Stdio}, sync::atomic::{AtomicI64, Ordering}, time::{Duration, Instant}};

use zei_brain::limits;

use crate::said::unix;

/// How old an answer may be while something shows it, and while somebody looks at it closely, in seconds.
pub const OFTEN: i64 = 10 * 60;
pub const CLOSELY: i64 = 2 * 60;
/// Not before this moment again.
static NEXT: AtomicI64 = AtomicI64::new(0);

/// The program for the terminal. What lies in WindowsApps opens the app with its window: never that one.
fn program() -> Option<PathBuf> {
    let own = PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(".local").join("bin");
    let path = std::env::var_os("PATH").unwrap_or_default();
    find(std::iter::once(own).chain(std::env::split_paths(&path)))
}
fn find(folders: impl Iterator<Item = PathBuf>) -> Option<PathBuf> {
    folders.filter(|d| d.is_absolute() && !d.to_string_lossy().to_lowercase().contains("windowsapps")).flat_map(|d| [d.join("claude.exe"), d.join("claude.cmd")]).find(|p| p.is_file())
}

/// Puts a new answer beside what the status line keeps. True if there is one.
pub fn ask(old: i64) -> bool {
    let (now, kept) = (unix(), crate::plans::folder().join("claude.json"));
    let last = std::fs::read_to_string(&kept).ok().and_then(|t| limits::of_any(&t, 0));
    // One of them has started over since: the answer is of no use any more.
    let over = last.iter().flat_map(|p| &p.limits).any(|l| l.resets.is_some_and(|r| r <= now));
    if now < NEXT.load(Ordering::Relaxed) || last.is_some_and(|p| (0..old).contains(&(now - p.at))) && !over { return false; }
    let Some(exe) = program() else { return false };
    // One that does not know the question would hand it to a model, and that costs. It is asked once and never again.
    let (costly, stamp) = (crate::start::data().join("claude-costs.txt"), stamp(&exe));
    if std::fs::read_to_string(&costly).is_ok_and(|t| t == stamp) { return false; }
    NEXT.store(now + CLOSELY, Ordering::Relaxed);
    let answer = limits::of_usage(&run(&exe).unwrap_or_default(), unix());
    if !answer.free { let _ = zei_core::write_own(&costly, &stamp); }
    let Some(p) = answer.plan else { NEXT.store(now + 30 * 60, Ordering::Relaxed); return false };
    let _ = std::fs::create_dir_all(crate::plans::folder());
    zei_core::write_own(&kept, &p.text()).is_ok()
}

fn stamp(exe: &Path) -> String {
    let m = std::fs::metadata(exe).ok();
    let changed = m.as_ref().and_then(|m| m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    format!("{} {} {changed}", exe.display(), m.map_or(0, |m| m.len()))
}

/// Without its hooks, plugins and servers, without a window, and without keeping a session of it.
fn run(exe: &Path) -> Option<String> {
    const QUIETLY: u32 = 0x0800_0000 | 0x4000; // CREATE_NO_WINDOW, BELOW_NORMAL_PRIORITY_CLASS
    let mut child = Command::new(exe).args(["-p", "/usage", "--output-format", "stream-json", "--verbose", "--safe-mode", "--no-session-persistence"])
        .current_dir(crate::start::data()).env("DISABLE_AUTOUPDATER", "1").env_remove("CLAUDECODE")
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(QUIETLY).spawn().ok()?;
    let out = child.stdout.take()?;
    // Read on the side: a full pipe would keep it from ending.
    let reader = std::thread::spawn(move || { let mut b = vec![]; let _ = out.take(1 << 20).read_to_end(&mut b); b });
    let end = Instant::now() + Duration::from_secs(40);
    while child.try_wait().ok()?.is_none() {
        if Instant::now() > end { let _ = child.kill(); let _ = child.wait(); return None; }
        std::thread::sleep(Duration::from_millis(100));
    }
    Some(String::from_utf8_lossy(&reader.join().ok()?).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_the_one_with_a_window() {
        let root = std::env::temp_dir().join(format!("zeiland-claude-{}", std::process::id()));
        let (app, npm) = (root.join("Microsoft").join("WindowsApps"), root.join("npm"));
        for d in [&app, &npm] { std::fs::create_dir_all(d).unwrap(); }
        std::fs::write(app.join("claude.exe"), "").unwrap();
        let dirs = || [PathBuf::from("."), app.clone(), npm.clone()].into_iter();
        assert_eq!(find(dirs()), None);
        std::fs::write(npm.join("claude.cmd"), "").unwrap();
        let found = find(dirs());
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(found, Some(npm.join("claude.cmd")));
    }

    /// Asks the one of this computer; says only the numbers.
    #[test]
    #[ignore]
    fn of_this_pc() {
        let t = Instant::now();
        let a = limits::of_usage(&run(&program().unwrap()).unwrap(), unix());
        println!("{:?} in {:?}", a, t.elapsed());
        assert!(a.free && a.plan.is_some());
    }

    /// To be run with folders of its own (LOCALAPPDATA, and USERPROFILE with a claude.cmd that costs something).
    #[test]
    #[ignore]
    fn asks_and_waits() {
        let round = || { NEXT.store(0, Ordering::Relaxed); let t = Instant::now(); (ask(OFTEN), t.elapsed().as_millis() > 20) };
        println!("asked: {:?}, again: {:?}, costly: {}", round(), round(), crate::start::data().join("claude-costs.txt").exists());
    }
}
