// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The apps using the most memory and processor, so they can be closed. Looked at only between `begin` and `end`.
//! Services, other people's sessions and what Windows itself needs are never listed.
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};

use windows::{
    Wdk::System::SystemInformation::{NtQuerySystemInformation, SystemProcessInformation},
    Win32::{
        Foundation::*,
        Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
        System::{RemoteDesktop::ProcessIdToSessionId, Threading::*},
        UI::WindowsAndMessaging::*,
    },
    core::{BOOL, HSTRING, Owned, PWSTR, w},
};
use zei_core::Sink;

use crate::{os, stats::{self, Memory}};

/// Closing any of these breaks the session or its security.
const PROTECTED: &[&str] = &[
    "idle", "system", "registry", "smss", "csrss", "wininit", "winlogon", "services", "lsass", "svchost", "dwm", "explorer",
    "fontdrvhost", "memory compression", "sihost", "ctfmon", "audiodg", "conhost", "runtimebroker", "shellexperiencehost",
    "startmenuexperiencehost", "searchhost", "searchindexer", "textinputhost", "lockapp", "applicationframehost", "taskhostw",
    "dllhost", "wmiprvse", "spoolsv", "securityhealthsystray", "securityhealthservice", "msmpeng", "nissrv", "smartscreen",
    "useroobebroker", "shellhost", "widgetservice", "dashost", "wudfhost", "unsecapp", "sgrmbroker", "zeiland",
];

/// One app: every process of the same name in this session (all of chrome.exe), and the windowless helpers they
/// started (Steam's steamwebhelper, an app's WebView2, ...).
#[derive(Clone, Debug, PartialEq)]
pub struct App {
    /// The process name without ".exe"; tells the rows apart.
    pub name: String,
    /// "Google Chrome" rather than "chrome", when the program says.
    pub title: String,
    pub path: Option<PathBuf>,
    pub memory: u64,
    /// Share of the whole processor, 0..1.
    pub cpu: f32,
    pub has_window: bool,
    /// Asked to close, and still here: time to offer ending it.
    pub closing: bool,
    pub members: Vec<Member>,
}

/// A process, told from a later one with the same number by when it started.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Member { pub id: u32, pub started: u64 }

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The list, the heaviest first, and the memory in use.
    List { apps: Vec<App>, memory: Memory },
    /// An app that was closed or ended from here is gone; `freed` is what it held.
    Gone { name: String, title: String, freed: u64 },
}

/// The first list waits for a short stretch to measure the processor over.
const FIRST: Duration = Duration::from_millis(600);
const EVERY: Duration = Duration::from_secs(2);
/// After a close, the app gets a moment to go away before the list shows the new picture.
const AFTER_CLOSE: Duration = Duration::from_millis(1500);

enum Command { Begin(usize), End, Close(App, bool) }

pub struct Monitor(mpsc::Sender<Command>);

impl Monitor {
    pub fn new(sink: Sink<Event>) -> Monitor {
        let (tell, told) = mpsc::channel();
        os::spawn("processes", move || run(told, sink));
        Monitor(tell)
    }

    /// Starts sending the `top` heaviest apps, every two seconds.
    pub fn begin(&self, top: usize) { let _ = self.0.send(Command::Begin(top)); }
    pub fn end(&self) { let _ = self.0.send(Command::End); }

    /// Asks the app's windows to close, so that it can ask about unsaved work.
    pub fn close(&self, app: &App) { let _ = self.0.send(Command::Close(app.clone(), false)); }

    /// Ends it outright: for apps without a window, or ones that stayed after `close`.
    pub fn end_task(&self, app: &App) { let _ = self.0.send(Command::Close(app.clone(), true)); }
}

fn run(told: mpsc::Receiver<Command>, sink: Sink<Event>) {
    let mut names = HashMap::new();
    loop {
        let mut top = match told.recv() {
            Ok(Command::Begin(top)) => top,
            Ok(Command::Close(app, force)) => { close(&app, force); continue; }
            Ok(Command::End) => continue,
            Err(_) => return,
        };
        let mut before = Snapshot::take();
        // The apps we are waiting to see gone.
        let mut closing: Vec<App> = Vec::new();
        let mut next = Instant::now() + FIRST;
        loop {
            match told.recv_timeout(next.saturating_duration_since(Instant::now())) {
                Ok(Command::Begin(n)) => { top = n; continue; }
                Ok(Command::End) => break,
                Ok(Command::Close(app, force)) => {
                    close(&app, force);
                    closing.retain(|a| a.name != app.name);
                    closing.push(app);
                    next = Instant::now() + AFTER_CLOSE;
                    continue;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            let now = Snapshot::take();
            closing.retain(|app| {
                if now.processes.iter().any(|p| p.name.eq_ignore_ascii_case(&app.name)) { return true; }
                sink(Event::Gone { name: app.name.clone(), title: app.title.clone(), freed: app.memory });
                false
            });
            let groups = group(&now, &before, &windowed());
            let apps = groups.into_iter().take(top).map(|g| {
                // Reading a program's description takes a while, so only for the ones shown, and once.
                let (title, path) = names.entry(g.name.to_lowercase()).or_insert_with(|| describe(g.root)).clone();
                App {
                    closing: closing.iter().any(|a| a.name == g.name),
                    title: title.unwrap_or_else(|| g.name.clone()),
                    path, name: g.name, memory: g.memory, cpu: g.cpu.min(1.0) as f32, has_window: g.has_window, members: g.members,
                }
            }).collect();
            sink(Event::List { apps, memory: stats::memory() });
            before = now;
            next = Instant::now() + EVERY;
        }
    }
}

#[derive(Clone, Debug)]
struct Process { id: u32, parent: u32, name: String, started: u64, cpu: u64, memory: u64 }

struct Snapshot { at: Instant, processors: f64, processes: Vec<Process> }

/// One entry of what `NtQuerySystemInformation` tells about every process in a single call, without opening any of
/// them. Task Manager and .NET read the same; the windows crate hides half of the fields.
#[repr(C)]
struct Entry {
    next: u32, threads: u32, _private_set: i64, _faults: u32, _threads_peak: u32, _cycles: u64,
    created: i64, user: i64, kernel: i64,
    name: UNICODE_STRING, _priority: i32, id: usize, parent: usize, _handles: u32, session: u32, _key: usize,
    _peak_virtual: usize, _virtual: usize, _page_faults: u32, _peak_working: usize, _working: usize,
    _paged: [usize; 4], _pagefile: usize, _peak_pagefile: usize, private: usize,
    _io: [i64; 6],
}
const _: () = assert!(size_of::<Entry>() == 256);

impl Snapshot {
    /// This session's processes that may be listed.
    fn take() -> Snapshot {
        let own = std::process::id();
        let mut session = 0;
        unsafe { let _ = ProcessIdToSessionId(own, &mut session); }
        let mut all = every_process();
        all.retain(|(s, p)| *s == session && p.id != own && !PROTECTED.contains(&p.name.to_lowercase().as_str()));
        let processors = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
        Snapshot { at: Instant::now(), processors, processes: all.into_iter().map(|(_, p)| p).collect() }
    }
}

/// What runs now, in every session, without ".exe".
pub(crate) fn names() -> Vec<String> { every_process().into_iter().map(|(_, p)| p.name).collect() }

/// With the session each belongs to.
fn every_process() -> Vec<(u32, Process)> {
    let mut found = Vec::new();
    // In u64 for the alignment the entries want.
    let mut buffer = vec![0u64; 64 << 10];
    unsafe {
        loop {
            let mut needed = 0;
            let size = (buffer.len() * 8) as u32;
            let status = NtQuerySystemInformation(SystemProcessInformation, buffer.as_mut_ptr().cast(), size, &mut needed);
            if status == STATUS_INFO_LENGTH_MISMATCH && size < 256 << 20 {
                // More may start before the next try.
                buffer = vec![0; (needed.max(size) as usize + (64 << 10)) / 8];
                continue;
            }
            if status.is_err() { return found; }
            break;
        }
        let mut at = buffer.as_ptr().cast::<u8>();
        loop {
            let e = &*at.cast::<Entry>();
            let image = if e.name.Buffer.is_null() { String::new() } else {
                String::from_utf16_lossy(std::slice::from_raw_parts(e.name.Buffer.0, e.name.Length as usize / 2))
            };
            let name = if e.id == 0 { "Idle" } else { without_exe(&image) };
            found.push((e.session, Process {
                id: e.id as u32, parent: e.parent as u32, name: name.to_owned(), started: e.created as u64,
                cpu: (e.user + e.kernel) as u64, memory: e.private as u64,
            }));
            if e.next == 0 { return found; }
            at = at.add(e.next as usize);
        }
    }
}

fn without_exe(image: &str) -> &str {
    match image.len().checked_sub(4) { Some(at) if image.is_char_boundary(at) && image[at..].eq_ignore_ascii_case(".exe") => &image[..at], _ => image }
}

struct Group { name: String, root: u32, memory: u64, cpu: f64, has_window: bool, members: Vec<Member> }

/// Puts the processes together to apps, the heaviest first.
fn group(now: &Snapshot, before: &Snapshot, windowed: &HashSet<u32>) -> Vec<Group> {
    let by_id: HashMap<u32, &Process> = now.processes.iter().map(|p| (p.id, p)).collect();
    let earlier: HashMap<Member, u64> = before.processes.iter().map(|p| (Member { id: p.id, started: p.started }, p.cpu)).collect();
    // In the kernel's unit, 100 ns, over all processors.
    let span = now.at.saturating_duration_since(before.at).as_secs_f64() * 1e7 * now.processors;
    let mut groups: HashMap<String, Group> = HashMap::new();
    for p in &now.processes {
        let member = Member { id: p.id, started: p.started };
        let cpu = match earlier.get(&member) { Some(then) if span > 0.0 => p.cpu.saturating_sub(*then) as f64 / span, _ => 0.0 };
        let root = root_of(p, &by_id, windowed);
        let g = groups.entry(root.name.to_lowercase()).or_insert_with(|| Group {
            name: root.name.clone(), root: root.id, memory: 0, cpu: 0.0, has_window: false, members: Vec::new(),
        });
        g.memory += p.memory;
        g.cpu += cpu;
        g.has_window |= windowed.contains(&p.id);
        g.members.push(member);
    }
    let mut groups: Vec<Group> = groups.into_values().collect();
    // A tenth of the processor weighs like 400 MB.
    let weight = |g: &Group| g.memory as f64 + g.cpu * 4e9;
    groups.sort_by(|a, b| weight(b).total_cmp(&weight(a)));
    groups
}

/// The process a helper belongs to: up through the parents, as long as there is no window on the way and the parent
/// may be listed. An app with a window stays on its own (a game that Steam started).
fn root_of<'a>(process: &'a Process, by_id: &HashMap<u32, &'a Process>, windowed: &HashSet<u32>) -> &'a Process {
    let mut current = process;
    for _ in 0..16 {
        if windowed.contains(&current.id) { break; }
        match by_id.get(&current.parent) {
            // One that started later only has the number of a parent long gone.
            Some(parent) if parent.id != current.id && parent.started <= current.started => current = parent,
            _ => break,
        }
    }
    current
}

/// Every window that stands for an app: visible, and not belonging to another window.
fn app_windows() -> Vec<(HWND, u32)> {
    unsafe extern "system" fn each(window: HWND, found: LPARAM) -> BOOL {
        unsafe {
            if IsWindowVisible(window).as_bool() && GetWindow(window, GW_OWNER).is_err() {
                let mut id = 0;
                GetWindowThreadProcessId(window, Some(&mut id));
                (*(found.0 as *mut Vec<(HWND, u32)>)).push((window, id));
            }
        }
        true.into()
    }
    let mut found = Vec::new();
    unsafe { let _ = EnumWindows(Some(each), LPARAM(&raw mut found as isize)); }
    found
}

fn windowed() -> HashSet<u32> { app_windows().into_iter().map(|(_, id)| id).collect() }

fn close(app: &App, force: bool) {
    unsafe {
        if force {
            for m in &app.members {
                let Ok(process) = OpenProcess(PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, false, m.id) else { continue };
                let process = Owned::new(process);
                // The list may be seconds old; a new process may have got the number since.
                if started(*process) == Some(m.started) { let _ = TerminateProcess(*process, u32::MAX); }
            }
            return;
        }
        for (window, id) in app_windows() {
            let Some(m) = app.members.iter().find(|m| m.id == id) else { continue };
            // A window behind its own dialog is disabled; closing it from under the dialog would lose the answer.
            if WINDOW_STYLE(GetWindowLongW(window, GWL_STYLE) as u32).contains(WS_DISABLED) { continue; }
            let same = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, m.id).is_ok_and(|p| started(*Owned::new(p)) == Some(m.started));
            if same { let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)); }
        }
    }
}

fn started(process: HANDLE) -> Option<u64> {
    let (mut created, mut other) = (FILETIME::default(), [FILETIME::default(); 3]);
    let [exited, kernel, user] = &mut other;
    unsafe { GetProcessTimes(process, &mut created, exited, kernel, user).ok()?; }
    Some(os::ticks(created))
}

/// The program's own name for itself, and its file.
fn describe(id: u32) -> (Option<String>, Option<PathBuf>) {
    let path = image(id);
    (path.as_ref().and_then(|p| description(&HSTRING::from(p.as_path()))), path)
}

/// The file a process runs, if it may be asked.
pub fn image(id: u32) -> Option<PathBuf> {
    unsafe {
        let process = Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?);
        let mut path = [0u16; 1024];
        let mut size = path.len() as u32;
        QueryFullProcessImageNameW(*process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut size).ok()?;
        Some(PathBuf::from(HSTRING::from_wide(&path[..size as usize]).to_os_string()))
    }
}

fn description(path: &HSTRING) -> Option<String> {
    unsafe {
        let size = GetFileVersionInfoSizeW(path, None);
        if size == 0 { return None; }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(path, None, size, data.as_mut_ptr().cast()).ok()?;
        let (mut at, mut len) = (std::ptr::null_mut(), 0u32);
        // The languages the file says it has, then the usual ones for files that don't say.
        let mut tables = Vec::new();
        if VerQueryValueW(data.as_ptr().cast(), w!(r"\VarFileInfo\Translation"), &mut at, &mut len).as_bool() && len >= 4 {
            let pair = std::slice::from_raw_parts(at.cast::<u16>(), 2);
            tables.push(format!("{:04X}{:04X}", pair[0], pair[1]));
        }
        tables.extend(["040904B0", "040904E4", "04090000"].map(String::from));
        tables.iter().find_map(|table| {
            let name = HSTRING::from(format!(r"\StringFileInfo\{table}\FileDescription"));
            if !VerQueryValueW(data.as_ptr().cast(), &name, &mut at, &mut len).as_bool() || len == 0 { return None; }
            let text = String::from_utf16_lossy(std::slice::from_raw_parts(at.cast::<u16>(), len as usize));
            let text = text.trim_end_matches('\0').trim();
            (!text.is_empty()).then(|| text.to_owned())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(id: u32, parent: u32, name: &str, cpu: u64, megabytes: u64) -> Process {
        Process { id, parent, name: name.into(), started: id as u64, cpu, memory: megabytes << 20 }
    }
    fn snapshot(at: Instant, processes: Vec<Process>) -> Snapshot { Snapshot { at, processors: 4.0, processes } }

    #[test]
    fn helpers_go_with_their_app() {
        let at = Instant::now();
        let before = snapshot(at, vec![process(10, 1, "Steam", 0, 0), process(30, 10, "Game", 0, 0)]);
        let now = snapshot(at + Duration::from_secs(1), vec![
            process(10, 1, "Steam", 0, 100), process(20, 10, "steamwebhelper", 5_000_000, 200), process(21, 20, "steamwebhelper", 0, 50),
            process(30, 10, "Game", 4_000_000, 600), process(40, 99, "Tool", 0, 10), process(41, 1, "tool", 0, 10),
        ]);
        let groups = group(&now, &before, &HashSet::from([10, 30]));
        let rows: Vec<_> = groups.iter().map(|g| (g.name.as_str(), g.memory >> 20, g.members.len(), g.has_window)).collect();
        assert_eq!(rows, [("Game", 600, 1, true), ("Steam", 350, 3, true), ("Tool", 20, 2, false)]);
        assert!((groups[0].cpu - 0.1).abs() < 1e-9);
        assert_eq!(groups[1].cpu, 0.0, "a process that wasn't there before has no share yet");
    }

    #[test]
    fn a_reused_number_is_no_parent() {
        let processes = [process(50, 60, "Orphan", 0, 0), process(60, 1, "Newcomer", 0, 0)];
        let by_id = processes.iter().map(|p| (p.id, p)).collect();
        assert_eq!(root_of(&processes[0], &by_id, &HashSet::new()).name, "Orphan");
    }

    #[test]
    fn names() {
        assert_eq!([without_exe("chrome.exe"), without_exe("A.EXE"), without_exe("Registry"), without_exe("ü.x"), without_exe(".exe")],
            ["chrome", "A", "Registry", "ü.x", ""]);
    }

    #[test]
    fn this_process_is_seen_right() {
        let own = std::process::id();
        let all = every_process();
        let me = &all.iter().find(|(_, p)| p.id == own).expect("this process").1;
        assert!(me.memory > 0 && me.parent != 0);
        unsafe { assert_eq!(started(GetCurrentProcess()), Some(me.started)); }
        assert!(Snapshot::take().processes.iter().all(|p| p.id != own && !p.name.eq_ignore_ascii_case("explorer")));
    }

    /// On a program the test itself has started; nothing else is ever touched.
    #[test]
    fn ending_a_task() {
        use std::{os::windows::process::CommandExt, process::Command};
        let mut child = Command::new("ping").args(["-n", "60", "127.0.0.1"]).creation_flags(CREATE_NO_WINDOW.0)
            .stdout(std::process::Stdio::null()).spawn().unwrap();
        let seen = every_process().into_iter().find(|(_, p)| p.id == child.id()).unwrap().1;
        assert_eq!((seen.parent, seen.name.to_lowercase().as_str()), (std::process::id(), "ping"));
        let app = |started| App {
            name: seen.name.clone(), title: String::new(), path: None, memory: 0, cpu: 0.0, has_window: false, closing: false,
            members: vec![Member { id: seen.id, started }],
        };
        close(&app(seen.started - 1), true);
        assert_eq!(child.try_wait().unwrap(), None, "another process with the number of the one meant");
        close(&app(seen.started), true);
        assert!(!child.wait().unwrap().success());
    }

    #[test]
    fn closing_asks_the_windows() {
        let (open, hidden, busy) = (os::test_window::open(WS_VISIBLE), os::test_window::open(WINDOW_STYLE(0)), os::test_window::open(WS_VISIBLE | WS_DISABLED));
        let own = std::process::id();
        let ours: Vec<HWND> = app_windows().into_iter().filter(|(_, id)| *id == own).map(|(w, _)| w).collect();
        assert!(ours.contains(&open) && ours.contains(&busy) && !ours.contains(&hidden));
        let started = unsafe { started(GetCurrentProcess()) }.unwrap();
        close(&App {
            name: String::new(), title: String::new(), path: None, memory: 0, cpu: 0.0, has_window: true, closing: false,
            members: vec![Member { id: own, started }],
        }, false);
        let closed: Vec<HWND> = os::test_window::posted(Duration::from_millis(50)).into_iter().filter(|m| m.1 == WM_CLOSE).map(|m| m.0).collect();
        assert_eq!(closed, [open]);
    }

    #[test]
    fn descriptions() {
        let explorer = std::path::Path::new(&std::env::var_os("windir").unwrap()).join("explorer.exe");
        assert!(description(&HSTRING::from(explorer.as_path())).is_some());
        assert_eq!(description(&HSTRING::from("C:/no/such.exe")), None);
    }
}
