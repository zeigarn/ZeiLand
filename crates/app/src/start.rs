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
fn running() -> Option<HWND> { unsafe { FindWindowW(w!("ZeiLand"), WINDOW).ok() } }

/// What is asked for instead of the program itself. True: done, nothing more to start.
pub fn errands(args: &[String]) -> bool {
    let has = |a: &str| args.iter().any(|x| x == a);
    let program = std::env::current_exe().unwrap_or_default();
    match args.first().map(String::as_str) {
        Some("--guard-start") if args.len() == 3 => { taskbar::guard_start(&program, &args[1], &args[2]); return true; }
        Some("--guard") if args.len() == 3 => { if let Ok(pid) = args[1].parse() { taskbar::guard(&program, pid, &args[2]); } return true; }
        Some("--restore") => { taskbar::force_back(&note()); return true; }
        Some("--quit") => { quit_running(); return true; }
        _ => {}
    }
    if has("--enable-autostart") || has("--disable-autostart") {
        std::process::exit(if autostart::set_enabled(has("--enable-autostart")) { 0 } else { 1 });
    }
    false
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
