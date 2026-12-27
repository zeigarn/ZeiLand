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
        Some("--guard-start") if args.len() == 3 => std::process::exit(if taskbar::guard_start(&program, &args[1], &args[2]) { 0 } else { 1 }),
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
    std::thread::spawn(|| { std::thread::sleep(Duration::from_secs(40)); std::process::exit(4); });
    let runs = crate::app::run(&["--do=w 400".into(), "--fresh".into()]).is_ok();
    // A card that does not draw is no reason to stay with the old version: then the processor does it, here as there.
    if !runs && std::env::var_os(crate::app::SOFT).is_none() {
        let again = std::env::current_exe().and_then(|p| std::process::Command::new(p).arg("--check").env(crate::app::SOFT, "1").status());
        std::process::exit(again.ok().and_then(|s| s.code()).unwrap_or(3));
    }
    std::process::exit(if runs { 0 } else { 3 });
}

/// The version before this one, kept by the setup beside the program.
const OLD: &str = "ZeiLand.before.exe";
fn healthy(data: &std::path::Path) -> PathBuf { data.join("runs.txt") }
fn note_back(data: &std::path::Path) -> PathBuf { data.join("went-back.txt") }

/// This version has run for a minute: from now on a crash is a crash and no reason to go back.
pub fn runs_well(data: &std::path::Path) { let _ = std::fs::write(healthy(data), env!("CARGO_PKG_VERSION")); }
/// The version that did not start here and was replaced by the one before it.
/// Noted by the guard, or by the setup beside the program.
pub fn went_back() -> Option<String> {
    let beside = std::env::current_exe().ok().map(|p| p.with_file_name("ZeiLand.failed.txt"));
    [Some(note_back(&data())), beside].into_iter().flatten().filter_map(|f| std::fs::read_to_string(f).ok()).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty() && v != env!("CARGO_PKG_VERSION")).max_by_key(|v| v.split('.').map(|n| n.parse().unwrap_or(0)).collect::<Vec<u32>>())
}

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
        match OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            Ok(p) => { WaitForSingleObject(p, 5000); let _ = CloseHandle(p); }
            // Another user's (the setup runs as the administrator whose password was typed): seen by its window instead.
            Err(_) => { for _ in 0..50 { if running().is_none() { break; } std::thread::sleep(Duration::from_millis(100)); } std::thread::sleep(Duration::from_millis(500)); }
        }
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
    if elevation::is_elevated() || !elevation::can_elevate() || !settings.wants_cpu_temperature() || !cpu_temp::driver_installed() || args.iter().any(|a| a == elevation::RESTART || a == "--after-crash") { return false; }
    let (tell, told) = std::sync::mpsc::channel();
    elevation::restart_elevated(move |ok| { let _ = tell.send(ok); });
    told.recv_timeout(Duration::from_secs(120)).unwrap_or(false)
}

fn write_down(what: &str) {
    let file = data().join("crash.txt");
    // The last few are enough.
    let before = std::fs::read_to_string(&file).unwrap_or_default();
    let kept: String = before.lines().rev().take(40).collect::<Vec<_>>().into_iter().rev().map(|l| format!("{l}\n")).collect();
    let _ = std::fs::write(&file, format!("{kept}{} {what}\n", env!("CARGO_PKG_VERSION")));
}

/// What went wrong without ending the program, for whoever has to find out why something is missing on their screen.
pub fn jot(what: &str) {
    eprintln!("{what}");
    static LAST: std::sync::Mutex<(String, u32)> = std::sync::Mutex::new((String::new(), 0));
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    // The same again and again is written down once, and not without end.
    if crate::host::on_stage() || last.0 == what || last.1 >= 20 { return; }
    *last = (what.to_owned(), last.1 + 1);
    write_down(what);
}

/// What somebody who looks for a fault has to know about this PC; nothing about its user. Copied when asked for, sent nowhere.
pub fn report(cx: &crate::cx::Cx) -> String {
    let (card, soft) = cx.gpu.name();
    let yes = |b: bool| if b { crate::tr("evet", "yes") } else { crate::tr("hayır", "no") };
    let screens: Vec<String> = cx.screens.iter().map(|s| format!("{}x{} @ {}, {:.0}% · {} Hz", s.info.area.w, s.info.area.h, format_args!("{},{}", s.info.area.x, s.info.area.y), s.info.scale * 100.0, s.info.hz)).collect();
    let past = std::fs::read_to_string(data().join("crash.txt")).unwrap_or_default();
    let mut past: Vec<&str> = past.lines().rev().take(12).collect();
    past.reverse();
    let mut lines = vec![
        format!("ZeiLand {}", env!("CARGO_PKG_VERSION")),
        elevation::windows_version(),
        format!("{}: {card}{}", crate::tr("Ekran kartı", "Graphics card"), if soft { crate::tr(" (işlemci çiziyor)", " (the processor draws)") } else { "" }),
        format!("{}: {}", crate::tr("Ekranlar", "Screens"), screens.join(" | ")),
        format!("{}: {} · {}: {}", crate::tr("Görev çubuğunun yeri istendi", "Taskbar's place wanted"), yes(cx.settings.shell), crate::tr("alındı", "taken"), yes(cx.standing)),
        format!("{}: {} · {}: {}", crate::tr("Boş kalan yer", "Free part"), cx.screens.iter().map(|s| { let f = zei_shell::places::free_area_of(s.info.handle); format!("{},{} {}x{}", f.x, f.y, f.w, f.h) }).collect::<Vec<_>>().join(" | "),
            crate::tr("Explorer ile aynı kullanıcı", "Same user as Explorer"), zei_shell::taskbar::same_user().map_or("?", yes)),
        format!("{}: {} · dock: {:?}", crate::tr("Üst çubuk", "Menu bar"), yes(cx.settings.bar), cx.settings.dock_hide),
        format!("{}: {}", crate::tr("Yönetici", "Administrator"), yes(cx.elevated)),
    ];
    if !past.is_empty() { lines.push(crate::tr("Son hatalar:", "Last faults:").into()); lines.extend(past.into_iter().map(|l| l.chars().take(300).collect())); }
    lines.join("\r\n")
}

/// It cannot start. The card may be what does not work: then once more without it; if that fails too, the user is told.
pub fn cannot(args: &[String], why: &str) -> ! {
    eprintln!("ZeiLand: {why}");
    if !args.iter().any(|a| a.starts_with("--do=") || a == "--try" || a == "--real") {
        write_down(&format!("start: {why}"));
        if std::env::var_os(crate::app::SOFT).is_none() && let Ok(program) = std::env::current_exe() {
            let again = std::process::Command::new(program).args(args.iter().filter(|a| *a != "--after-crash")).arg("--after-crash").env(crate::app::SOFT, "1").env(crate::app::FELL_BACK, "1").spawn();
            if again.is_ok() { std::process::exit(1); }
        }
        let text = windows::core::HSTRING::from(crate::tr("ZeiLand başlatılamadı: Windows'un çizim bölümü yanıt vermiyor. Bilgisayarı yeniden başlatmak ya da ekran kartının sürücüsünü güncellemek yardımcı olabilir.",
            "ZeiLand could not start: the part of Windows that draws does not answer. Restarting the PC or a newer driver for the graphics card may help."));
        unsafe { MessageBoxW(None, &text, w!("ZeiLand"), MB_OK | MB_ICONWARNING); }
    }
    std::process::exit(1)
}

/// A crash leaves a word about where it happened; nothing of what was on the screen.
pub fn note_crashes() {
    let old = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        write_down(&format!("{} {p}", std::thread::current().name().unwrap_or("?")));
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
