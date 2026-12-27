// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! How the program starts and ends: what the setup asks of it, one copy at a time, the guard of the taskbar.
use std::{path::PathBuf, time::Duration};

use windows::{Win32::{Foundation::*, System::Threading::*, UI::WindowsAndMessaging::*}, core::{PCWSTR, w}};
use zei_machine::{autostart, cpu_temp, elevation};
use zei_shell::taskbar;

const WINDOW: PCWSTR = w!("ZeiLand Host");

pub fn data() -> PathBuf { PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("ZeiLand") }
fn note() -> PathBuf { data().join("taskbar.txt") }

/// Said by another copy of the program: open the settings, or leave.
pub fn show_message() -> u32 { static M: std::sync::OnceLock<u32> = std::sync::OnceLock::new(); *M.get_or_init(|| unsafe { RegisterWindowMessageW(w!("ZeiLand.Show")) }) }
pub fn running() -> Option<HWND> { unsafe { FindWindowW(w!("ZeiLand"), WINDOW).ok() } }

/// What is asked for instead of the program itself. True: done, nothing more to start.
pub fn errands(args: &[String]) -> bool {
    let has = |a: &str| args.iter().any(|x| x == a);
    let program = std::env::current_exe().unwrap_or_default();
    match args.first().map(String::as_str) {
        Some("--guard-start") if args.len() == 3 => { taskbar::guard_start(&program, &args[1], &args[2]); return true; }
        Some("--guard") if args.len() == 3 => { if let Ok(pid) = args[1].parse() && taskbar::guard(&program, pid, &args[2]) && back_to_the_old(&program, &data()) { taskbar::start_again(&program); } return true; }
        Some("--check") => check(),
        Some("--say") => { std::process::exit(if crate::said::say(args) { 0 } else { 1 }); }
        Some("--claude") => { speak_as_set(); crate::said::claude(); return true; }
        Some("--status-line") => { crate::said::status_line(args, &crate::plans::folder()); return true; }
        Some("--restore") => { taskbar::force_back(&note()); return true; }
        Some("--quit") => { quit_running(); return true; }
        _ => {}
    }
    if has("--enable-autostart") || has("--disable-autostart") {
        std::process::exit(if autostart::set_enabled(has("--enable-autostart")) { 0 } else { 1 });
    }
    false
}

// ---- A new version that does not run ----

/// The setup asks whether the program runs on this computer at all: a few pictures of it are drawn that nobody sees.
fn check() -> ! {
    std::thread::spawn(|| { std::thread::sleep(Duration::from_secs(25)); std::process::exit(4); });
    std::process::exit(if crate::app::run(&["--do=w 400".into(), "--fresh".into()]).is_ok() { 0 } else { 3 });
}

/// The version before this one, kept by the setup beside the program.
const OLD: &str = "ZeiLand.before.exe";
fn healthy(data: &std::path::Path) -> PathBuf { data.join("runs.txt") }
fn note_back(data: &std::path::Path) -> PathBuf { data.join("went-back.txt") }

/// This version has run for a minute: from now on a crash is a crash and no reason to go back.
pub fn runs_well(data: &std::path::Path) { let _ = std::fs::write(healthy(data), env!("CARGO_PKG_VERSION")); }
/// The version that did not start here and was replaced by the one before it.
pub fn went_back() -> Option<String> { std::fs::read_to_string(note_back(&data())).ok().map(|v| v.trim().to_owned()).filter(|v| !v.is_empty() && v != env!("CARGO_PKG_VERSION")) }

/// It crashed right after it was put there: the one before takes its place again.
fn back_to_the_old(program: &std::path::Path, data: &std::path::Path) -> bool {
    let ran = std::fs::read_to_string(healthy(data)).unwrap_or_default();
    let old = program.with_file_name(OLD);
    if ran.trim() == env!("CARGO_PKG_VERSION") || !old.is_file() { return false; }
    let failed = program.with_file_name("ZeiLand.failed.exe");
    let _ = std::fs::remove_file(&failed);
    // A running program can be renamed, not written over.
    if std::fs::rename(program, &failed).is_err() { return false; }
    if std::fs::rename(&old, program).is_err() { let _ = std::fs::rename(&failed, program); return false; }
    let _ = std::fs::write(note_back(data), env!("CARGO_PKG_VERSION"));
    true
}

/// The language of the settings, for a word said by a copy that is not the running one.
fn speak_as_set() {
    let s = std::fs::read_to_string(data().join("settings.json")).map(|t| zei_core::Settings::parse(&t)).unwrap_or_default();
    crate::set_english(s.language.map_or_else(|| !crate::app::windows_speaks_turkish(), |l| l == "en"));
}

/// Asks the running copy to end, so that it gives the taskbar back itself, and waits a moment for it.
fn quit_running() {
    let Some(h) = running() else { return };
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
        if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) { WaitForSingleObject(p, 5000); let _ = CloseHandle(p); }
    }
}

/// Holds the place of the one running copy. None: there is one already, which now shows its settings.
pub struct Only(HANDLE);
impl Drop for Only { fn drop(&mut self) { unsafe { let _ = ReleaseMutex(self.0); let _ = CloseHandle(self.0); } } }

pub fn only(args: &[String]) -> Option<Only> {
    unsafe {
        // Started to take the place of one that is just leaving.
        let ms = if args.iter().any(|a| a == elevation::RESTART || a == "--after-crash") { 10_000 } else { 0 };
        let since = std::time::Instant::now();
        loop {
            match CreateMutexW(None, true, w!("Local\\ZeiLand")) {
                Ok(h) => {
                    if GetLastError() != ERROR_ALREADY_EXISTS || matches!(WaitForSingleObject(h, ms), WAIT_OBJECT_0 | WAIT_ABANDONED) { return Some(Only(h)); }
                    let _ = CloseHandle(h);
                    break;
                }
                // It runs as administrator and we do not.
                Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() => if since.elapsed().as_millis() > ms as u128 { break; } else { std::thread::sleep(Duration::from_millis(100)); },
                Err(_) => return None,
            }
        }
        if let Some(h) = running() {
            // It may take the front: we were started by the user just now.
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            let _ = AllowSetForegroundWindow(pid);
            let _ = PostMessageW(Some(h), show_message(), WPARAM(0), LPARAM(0));
        }
        None
    }
}

/// The processor's temperature needs administrator rights. The task at sign-in has them; started by hand, Windows asks
/// once and we start again. True: the other copy is on its way.
pub fn elevate(args: &[String], settings: &zei_core::Settings) -> bool {
    if elevation::is_elevated() || !settings.wants_cpu_temperature() || !cpu_temp::driver_installed() || args.iter().any(|a| a == elevation::RESTART || a == "--after-crash") { return false; }
    let (tell, told) = std::sync::mpsc::channel();
    elevation::restart_elevated(move |ok| { let _ = tell.send(ok); });
    told.recv_timeout(Duration::from_secs(120)).unwrap_or(false)
}

/// A crash leaves a word about where it happened; nothing of what was on the screen.
pub fn note_crashes() {
    let old = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        let line = format!("{} {} {}\n", env!("CARGO_PKG_VERSION"), std::thread::current().name().unwrap_or("?"), p);
        let file = data().join("crash.txt");
        // The last few are enough.
        let before = std::fs::read_to_string(&file).unwrap_or_default();
        let kept: String = before.lines().rev().take(40).collect::<Vec<_>>().into_iter().rev().map(|l| format!("{l}\n")).collect();
        let _ = std::fs::write(&file, kept + &line);
        old(p);
        // A dead helper thread would leave something silently broken; the guard starts us again.
        if std::thread::current().name() == Some("main") { std::process::exit(101); }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_one_comes_back() {
        let d = std::env::temp_dir().join(format!("zeiland-back-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (program, old) = (d.join("ZeiLand.exe"), d.join(OLD));
        let read = |p: &PathBuf| std::fs::read_to_string(p).unwrap_or_default();
        std::fs::write(&program, "new").unwrap();
        assert!(!back_to_the_old(&program, &d), "nothing to go back to");
        std::fs::write(&old, "old").unwrap();
        runs_well(&d);
        assert!(!back_to_the_old(&program, &d) && read(&program) == "new", "it has run well");
        std::fs::remove_file(healthy(&d)).unwrap();
        assert!(back_to_the_old(&program, &d));
        assert_eq!((read(&program).as_str(), read(&d.join("ZeiLand.failed.exe")).as_str(), old.exists(), read(&note_back(&d)).as_str()), ("old", "new", false, env!("CARGO_PKG_VERSION")));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
