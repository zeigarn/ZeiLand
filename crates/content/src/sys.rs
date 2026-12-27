// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! What the modules share: threads with a hidden window, locks, Windows' strings, which program a window belongs to.
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use windows::{
    Win32::{
        Foundation::*,
        Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
        System::{Com::*, LibraryLoader::GetModuleHandleW, Threading::*},
        UI::{
            Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath},
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, GUID, HSTRING, PCWSTR, PWSTR, w},
};

pub fn hwnd(h: isize) -> HWND { HWND(h as _) }

/// A sink that panicked must not take the module with it: the data behind the lock is always whole.
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }

/// A thread set up for COM, free of Windows' message rules: waiting for an answer cannot lock it up.
pub fn thread(name: &str, work: impl FnOnce() + Send + 'static) { thread_in(COINIT_MULTITHREADED, name, work); }
/// The same the way the shell's own objects want it.
pub fn shell_thread(name: &str, work: impl FnOnce() + Send + 'static) { thread_in(COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE, name, work); }

fn thread_in(apartment: COINIT, name: &str, work: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new().name(format!("content: {name}")).spawn(move || {
        let _com = Com::new(apartment);
        work();
    }).expect("no thread left");
}

pub struct Com(bool);
impl Com { pub fn new(how: COINIT) -> Com { Com(unsafe { CoInitializeEx(None, how) }.is_ok()) } }
impl Drop for Com { fn drop(&mut self) { if self.0 { unsafe { CoUninitialize() } } } }

// ---- A thread with a hidden window -------------------------------------------------------------

/// Our own messages start here; what is below is Windows'.
pub const OURS: u32 = WM_APP + 1;
const ORDER: u32 = WM_APP;

/// What lives on a `Pump`'s thread: orders from the program and messages from Windows reach it one after the other.
pub trait Duty {
    type Order: Send + 'static;
    fn order(&mut self, order: Self::Order);
    fn message(&mut self, _message: u32, _w: WPARAM, _l: LPARAM) {}
}

/// The other end of that thread. Dropping it ends the thread, after the orders already given.
pub struct Pump<O> { mail: Arc<Mutex<Mail<O>>> }

struct Mail<O> { orders: VecDeque<O>, window: isize, closed: bool }

impl<O: Send + 'static> Pump<O> {
    pub fn start<D: Duty<Order = O>>(name: &str, make: impl FnOnce(HWND) -> D + Send + 'static) -> Pump<O> {
        let mail = Arc::new(Mutex::new(Mail { orders: VecDeque::new(), window: 0, closed: false }));
        let theirs = mail.clone();
        thread(name, move || unsafe { pump(&theirs, make) });
        Pump { mail }
    }

    pub fn send(&self, order: O) {
        let mut mail = lock(&self.mail);
        mail.orders.push_back(order);
        mail.wake();
    }
}

impl<O> Mail<O> {
    /// Without a window yet, the thread looks into the box by itself once it has one.
    fn wake(&self) { if self.window != 0 { let _ = unsafe { PostMessageW(Some(hwnd(self.window)), ORDER, WPARAM(0), LPARAM(0)) }; } }
}

impl<O> Drop for Pump<O> {
    fn drop(&mut self) {
        let mut mail = lock(&self.mail);
        mail.closed = true;
        mail.wake();
    }
}

unsafe fn pump<D: Duty>(mail: &Mutex<Mail<D::Order>>, make: impl FnOnce(HWND) -> D) {
    unsafe {
        let Some(window) = hidden_window() else { return };
        let mut duty = make(window);
        lock(mail).window = window.0 as isize;
        let mut msg = MSG { message: ORDER, hwnd: window, ..Default::default() };
        loop {
            if msg.hwnd != window { DispatchMessageW(&msg); }
            else if msg.message != ORDER { duty.message(msg.message, msg.wParam, msg.lParam); }
            else {
                loop {
                    let next = lock(mail).orders.pop_front();
                    let Some(order) = next else { break };
                    duty.order(order);
                }
                if lock(mail).closed { break; }
            }
            if GetMessageW(&mut msg, None, 0, 0).0 <= 0 { break; }
        }
        lock(mail).window = 0;
        drop(duty);
        let _ = DestroyWindow(window);
    }
}

fn hidden_window() -> Option<HWND> {
    /// Posted messages never get here, the loop has them. The few Windows sends instead are put in line with the others.
    unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe {
            if m == WM_CLIPBOARDUPDATE || m >= WM_APP { let _ = PostMessageW(Some(h), m, w, l); return LRESULT(0); }
            DefWindowProcW(h, m, w, l)
        }
    }
    unsafe {
        let class = w!("ZeiContent");
        let module = GetModuleHandleW(None).ok()?;
        // Fails for every thread but the first; the class is there then.
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: module.into(), lpszClassName: class, ..Default::default() });
        CreateWindowExW(WINDOW_EX_STYLE(0), class, None, WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(module.into()), None).ok()
    }
}

// ---- Windows' strings, windows and programs ----------------------------------------------------

/// A string COM allocated for us.
pub fn take(p: PWSTR) -> String {
    if p.is_null() { return String::new(); }
    unsafe {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0.cast()));
        s
    }
}

/// Text from a fixed buffer, up to its first zero.
pub fn text(buffer: &[u16]) -> String { String::from_utf16_lossy(&buffer[..buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len())]) }

pub fn known_folder(id: &GUID) -> Option<PathBuf> {
    unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }.ok().map(|p| PathBuf::from(take(p)))
}

pub fn class_name(h: HWND) -> String {
    let mut b = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

pub fn window_process(h: HWND) -> u32 { let mut pid = 0; unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) }; pid }

pub fn process_path(pid: u32) -> Option<PathBuf> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = [0u16; 1024];
        let mut n = buffer.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(process);
        ok.then(|| PathBuf::from(String::from_utf16_lossy(&buffer[..n as usize])))
    }
}

/// The program a window belongs to. Store apps sit in a frame of another program; what is inside counts.
pub fn window_program(h: HWND) -> Option<PathBuf> {
    unsafe extern "system" fn inside(h: HWND, found: LPARAM) -> BOOL {
        let (frame, other) = unsafe { &mut *(found.0 as *mut (u32, u32)) };
        let pid = window_process(h);
        if pid != *frame { *other = pid; }
        BOOL::from(*other == 0)
    }
    if h.is_invalid() { return None; }
    let pid = window_process(h);
    let path = process_path(pid)?;
    if !named(&path, "ApplicationFrameHost") { return Some(path); }
    let mut found = (pid, 0u32);
    let _ = unsafe { EnumChildWindows(Some(h), Some(inside), LPARAM(&raw mut found as isize)) };
    process_path(found.1).or(Some(path))
}

/// Whether a program file has this name, whatever its case and ending.
pub fn named(path: &Path, name: &str) -> bool { path.file_stem().is_some_and(|s| s.eq_ignore_ascii_case(name)) }

/// What a program calls itself ("Visual Studio Code"), else its file name.
pub fn program_name(path: &Path) -> String {
    let own = || unsafe {
        let file = HSTRING::from(path);
        let size = GetFileVersionInfoSizeW(&file, None);
        if size == 0 { return None; }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&file, None, size, data.as_mut_ptr().cast()).ok()?;
        let (mut p, mut n) = (std::ptr::null_mut(), 0);
        if !VerQueryValueW(data.as_ptr().cast(), w!(r"\VarFileInfo\Translation"), &mut p, &mut n).as_bool() || n < 4 { return None; }
        let lang = *p.cast::<[u16; 2]>();
        let query = HSTRING::from(format!(r"\StringFileInfo\{:04x}{:04x}\FileDescription", lang[0], lang[1]));
        if !VerQueryValueW(data.as_ptr().cast(), PCWSTR(query.as_ptr()), &mut p, &mut n).as_bool() { return None; }
        let name = text(std::slice::from_raw_parts(p.cast::<u16>(), n as usize)).trim().to_owned();
        (!name.is_empty()).then_some(name)
    };
    own().unwrap_or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default())
}

// ---- Time --------------------------------------------------------------------------------------

pub fn to_ms(t: SystemTime) -> u64 { t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64) }
pub fn from_ms(ms: u64) -> SystemTime { UNIX_EPOCH + Duration::from_millis(ms) }

/// Windows counts tenths of a microsecond since 1601.
pub fn from_filetime(ticks: u64) -> Option<SystemTime> {
    let since = ticks.checked_sub(116_444_736_000_000_000)?;
    Some(UNIX_EPOCH + Duration::new(since / 10_000_000, (since % 10_000_000) as u32 * 100))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{Sender, channel};

    struct Echo(Sender<String>, HWND);
    impl Duty for Echo {
        type Order = u32;
        fn order(&mut self, n: u32) {
            let _ = self.0.send(format!("order {n}"));
            // One in the queue, one the way another thread would send it.
            unsafe { let _ = PostMessageW(Some(self.1), OURS, WPARAM(n as usize), LPARAM(0)); }
        }
        fn message(&mut self, m: u32, w: WPARAM, _: LPARAM) { let _ = self.0.send(format!("message {} {}", m - OURS, w.0)); }
    }
    impl Drop for Echo { fn drop(&mut self) { let _ = self.0.send("end".into()); } }

    #[test]
    fn a_pump_takes_orders_and_messages() {
        let (tx, rx) = channel();
        let pump = Pump::start("test", move |h| Echo(tx, h));
        pump.send(1);
        let next = || rx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!((next(), next()), ("order 1".into(), "message 0 1".into()));
        pump.send(2);
        drop(pump);
        assert_eq!(next(), "order 2");
        assert_eq!(std::iter::from_fn(|| rx.recv_timeout(Duration::from_secs(3)).ok()).last().unwrap(), "end");
    }

    #[test]
    fn times() {
        assert_eq!(from_filetime(116_444_736_000_000_000), Some(UNIX_EPOCH));
        assert_eq!(from_filetime(0), None);
        assert_eq!(from_ms(to_ms(UNIX_EPOCH + Duration::from_millis(1234))), UNIX_EPOCH + Duration::from_millis(1234));
    }

    #[test]
    fn programs() {
        let explorer = Path::new(r"C:\Windows\explorer.exe");
        assert!(named(explorer, "Explorer") && !named(explorer, "explore"));
        assert!(!program_name(explorer).is_empty());
        assert_eq!(program_name(Path::new(r"C:\none\Some tool.exe")), "Some tool");
        assert!(process_path(std::process::id()).is_some());
    }
}
