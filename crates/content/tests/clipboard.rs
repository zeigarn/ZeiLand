// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The clipboard for real, but not the user's: every window station of Windows has one of its own, and this test makes
//! itself a station nobody sees. Should that fail, it stops before anything is copied.
use std::{
    path::PathBuf,
    process::Command,
    sync::{Arc, Mutex, mpsc::{Receiver, RecvTimeoutError, Sender, channel}},
    time::Duration,
};

use windows::{
    Win32::{
        Foundation::{HANDLE, HWND},
        System::{
            DataExchange::*,
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
        },
        UI::WindowsAndMessaging::*,
    },
    core::{BOOL, HSTRING, PCWSTR, w},
};
use zei_content::*;

windows_core::link!("user32.dll" "system" fn CreateWindowStationW(name: PCWSTR, flags: u32, access: u32, security: *const u8) -> HANDLE);
windows_core::link!("user32.dll" "system" fn SetProcessWindowStation(station: HANDLE) -> BOOL);
windows_core::link!("user32.dll" "system" fn GetProcessWindowStation() -> HANDLE);
windows_core::link!("user32.dll" "system" fn CreateDesktopW(name: PCWSTR, device: PCWSTR, mode: *const u8, flags: u32, access: u32, security: *const u8) -> HANDLE);
windows_core::link!("user32.dll" "system" fn SetThreadDesktop(desktop: HANDLE) -> BOOL);
windows_core::link!("user32.dll" "system" fn GetUserObjectInformationW(object: HANDLE, index: i32, info: *mut u16, size: u32, needed: *mut u32) -> BOOL);

const EVERYTHING: u32 = 0x1000_0000; // GENERIC_ALL

fn station() -> String {
    let mut b = [0u16; 128];
    unsafe { assert!(GetUserObjectInformationW(GetProcessWindowStation(), 2, b.as_mut_ptr(), 256, std::ptr::null_mut()).as_bool()); }
    String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap()])
}

fn leave_the_users_station() {
    unsafe {
        let theirs = station();
        let ours = CreateWindowStationW(PCWSTR::null(), 0, EVERYTHING, std::ptr::null());
        assert!(!ours.is_invalid() && SetProcessWindowStation(ours).as_bool(), "no station of our own");
        let desktop = CreateDesktopW(w!("Default"), PCWSTR::null(), std::ptr::null(), 0, EVERYTHING, std::ptr::null());
        assert!(!desktop.is_invalid() && SetThreadDesktop(desktop).as_bool(), "no desktop of our own");
        assert!(station() != theirs && station() != "WinSta0");
    }
}

type Things = Vec<(u32, Vec<u8>)>;

/// Another program, in which things are copied: a thread with a window that answers.
struct Program { orders: Sender<Things>, done: Receiver<()> }
impl Program {
    fn start() -> Program {
        let ((orders, take), (tell, done)) = (channel::<Things>(), channel());
        std::thread::spawn(move || unsafe {
            let window = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), None, WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None).unwrap();
            loop {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() { DispatchMessageW(&msg); }
                match take.recv_timeout(Duration::from_millis(5)) {
                    Ok(things) => { put(window, &things); let _ = tell.send(()); }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        });
        Program { orders, done }
    }
    fn copy(&self, things: &[(u32, Vec<u8>)]) { self.orders.send(things.to_vec()).unwrap(); self.done.recv().unwrap(); }
}

fn put(window: HWND, things: &[(u32, Vec<u8>)]) {
    unsafe {
        while OpenClipboard(Some(window)).is_err() { std::thread::sleep(Duration::from_millis(1)); }
        EmptyClipboard().unwrap();
        for (format, bytes) in things {
            let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).unwrap();
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), GlobalLock(memory).cast(), bytes.len());
            let _ = GlobalUnlock(memory);
            SetClipboardData(*format, Some(HANDLE(memory.0))).unwrap();
        }
        CloseClipboard().unwrap();
    }
}

fn there(format: u32) -> Option<Vec<u8>> {
    unsafe {
        while OpenClipboard(None).is_err() { std::thread::sleep(Duration::from_millis(1)); }
        let data = GetClipboardData(format).ok().map(|h| {
            let h = windows::Win32::Foundation::HGLOBAL(h.0);
            let v = std::slice::from_raw_parts(GlobalLock(h).cast::<u8>(), GlobalSize(h)).to_vec();
            let _ = GlobalUnlock(h);
            v
        });
        CloseClipboard().unwrap();
        data
    }
}

fn utf16(s: &str) -> Vec<u8> { s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect() }
fn format(name: &str) -> u32 { unsafe { RegisterClipboardFormatW(&HSTRING::from(name)) } }
const TEXT: u32 = 13;
const DIB: u32 = 8;
const DROP: u32 = 15;

fn copied(rx: &Receiver<ClipboardEvent>) -> Arc<Item> {
    loop { if let ClipboardEvent::Copied(item) = rx.recv_timeout(Duration::from_secs(5)).expect("nothing noticed") { return item; } }
}
fn silent(rx: &Receiver<ClipboardEvent>) { assert!(rx.recv_timeout(Duration::from_millis(250)).is_err(), "noticed what it should not"); }
fn text_of(i: &Item) -> &str { let Kind::Text { text, .. } = &i.kind else { panic!("not a text") }; text }

/// Runs a test again in a process with a station of its own, where no window has been made yet, and under the name of
/// the program it plays. True in that process.
fn alone(test: &str, program: &str) -> bool {
    if std::env::var_os("ZEI_OWN_STATION").is_some() { leave_the_users_station(); return true; }
    // Windows gives every process of the same user the same hidden station.
    static ONE: Mutex<()> = Mutex::new(());
    let _turn = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let folder = std::env::temp_dir().join(format!("zei-content-{test}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let exe = folder.join(program);
    std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
    let done = Command::new(&exe).args(["--exact", test, "--nocapture"]).env("ZEI_OWN_STATION", "1").env("TMP", &folder).env("TEMP", &folder).output().unwrap();
    let _ = std::fs::remove_dir_all(&folder);
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
    false
}

/// A bitmap of two pixels of 24 bits.
fn dib(second: [u8; 3]) -> Vec<u8> {
    let mut dib: Vec<u8> = [40u32, 2, 1, 1 | 24 << 16, 0, 0, 0, 0, 0, 0].into_iter().flat_map(u32::to_le_bytes).collect();
    dib.extend([1, 2, 3, second[0], second[1], second[2], 0, 0]);
    dib
}

#[test]
fn screenshots() {
    if !alone("screenshots", "SnippingTool.exe") { return; }
    let (tx, rx) = channel();
    let shots = Screenshots::start(Arc::new(move |e| { let _ = tx.send(e); }));
    std::thread::sleep(Duration::from_millis(200));
    let program = Program::start();
    let taken = |colour| {
        program.copy(&[(DIB, dib(colour))]);
        let Ok(ScreenshotEvent::Taken(shot)) = rx.recv_timeout(Duration::from_secs(5)) else { panic!("nothing noticed") };
        assert!(shot.file.is_file() && (shot.w, shot.h) == (2, 1) && shot.picture.at(1, 0) == [colour[0], colour[1], colour[2], 255]);
        shot
    };
    let first = taken([4, 5, 6]);
    program.copy(&[(DIB, dib([4, 5, 6]))]);
    assert!(rx.recv_timeout(Duration::from_millis(250)).is_err(), "the same one in two steps is one");
    program.copy(&[(TEXT, utf16("text from the tool"))]);
    assert!(rx.recv_timeout(Duration::from_millis(250)).is_err());
    let second = taken([7, 8, 9]);
    assert!(second.file != first.file && !first.file.exists());
    drop(shots);
}

#[test]
fn history() {
    if !alone("history", "Some tool.exe") { return; }
    let folder: PathBuf = std::env::temp_dir().join(format!("zei-content-clipboard-{}", std::process::id()));
    let program = Program::start();
    let (tx, rx) = channel();
    let sink = move |e| { let _ = tx.send(e); };
    let clips = Clipboard::start(folder.clone(), Limits::default(), Arc::new(sink));
    assert!(matches!(rx.recv_timeout(Duration::from_secs(5)), Ok(ClipboardEvent::Ready)));

    // Text with its looks, from a program that is found out.
    let html = b"Version:0.9\r\nStartFragment:0\r\n<b>ilk</b>".to_vec();
    program.copy(&[(TEXT, utf16("ilk ışık")), (format("HTML Format"), html.clone())]);
    let first = copied(&rx);
    assert_eq!(text_of(&first), "ilk ışık");
    assert!(matches!(first.kind, Kind::Text { styled: true, .. }) && first.source == "Some tool" && first.program == std::env::current_exe().ok());

    // What password managers mark, each in its way; and what Windows' own mark allows.
    for (mark, value) in [("ExcludeClipboardContentFromMonitorProcessing", 0u32), ("Clipboard Viewer Ignore", 0), ("CanIncludeInClipboardHistory", 0)] {
        program.copy(&[(TEXT, utf16("a password")), (format(mark), value.to_le_bytes().to_vec())]);
        silent(&rx);
    }
    program.copy(&[(TEXT, utf16("second")), (format("CanIncludeInClipboardHistory"), 1u32.to_le_bytes().to_vec())]);
    let second = copied(&rx);

    program.copy(&[(DIB, dib([4, 5, 6]))]);
    let picture = copied(&rx);
    let Kind::Picture { file, w: 2, h: 1, thumb } = &picture.kind else { panic!("not a picture") };
    assert!(file.is_file() && thumb.at(1, 0) == [4, 5, 6, 255]);

    // Files.
    let mut names: Vec<u8> = [20u32, 0, 0, 0, 1].into_iter().flat_map(u32::to_le_bytes).collect();
    names.extend(utf16("C:\\a b.txt\0C:\\ş.txt\0"));
    program.copy(&[(DROP, names.clone())]);
    let files = copied(&rx);
    assert!(matches!(&files.kind, Kind::Files(f) if **f == [PathBuf::from("C:\\a b.txt"), "C:\\ş.txt".into()]));
    assert_eq!(clips.list().iter().map(|i| i.id).collect::<Vec<_>>(), [files.id, picture.id, second.id, first.id]);

    // Back on the clipboard, with and without its looks, and not taken for something new.
    clips.copy(first.id, false);
    silent(&rx);
    assert_eq!((there(TEXT).unwrap()[..18].to_vec(), there(format("HTML Format")).unwrap()[..html.len()].to_vec()), (utf16("ilk ışık"), html));
    clips.copy(first.id, true);
    silent(&rx);
    assert!(there(TEXT).is_some() && there(format("HTML Format")).is_none());
    clips.copy(picture.id, false);
    silent(&rx);
    assert!(there(format("PNG")).is_some_and(|p| p.starts_with(b"\x89PNG")) && there(DIB).is_some());
    clips.copy(files.id, false);
    silent(&rx);
    assert_eq!(there(DROP).unwrap()[20..names.len()], names[20..]);
    clips.copy(files.id, true);
    silent(&rx);
    assert!(there(DROP).is_none() && there(TEXT).unwrap().starts_with(&utf16("C:\\a b.txt\r\nC:\\ş.txt")));
    assert_eq!(clips.list().len(), 4);

    // The same text again comes to the top; paused, nothing does.
    program.copy(&[(TEXT, utf16("second"))]);
    assert_eq!((copied(&rx).id, clips.list()[0].id, clips.list().len()), (second.id, second.id, 4));
    clips.pause(true);
    program.copy(&[(TEXT, utf16("unseen"))]);
    silent(&rx);
    clips.pause(false);

    // Somebody holds it for a while.
    unsafe { OpenClipboard(None).unwrap(); }
    clips.copy(second.id, false);
    std::thread::sleep(Duration::from_millis(200));
    unsafe { CloseClipboard().unwrap(); }
    silent(&rx);
    assert!(there(TEXT).unwrap().starts_with(&utf16("second")));
    unsafe { OpenClipboard(None).unwrap(); }
    clips.copy(first.id, false);
    assert!(matches!(rx.recv_timeout(Duration::from_secs(3)), Ok(ClipboardEvent::Failed { why: Failure::Busy, .. })));
    unsafe { CloseClipboard().unwrap(); }

    // Finding, pinning, clearing, and all of it still there the next time.
    assert_eq!(clips.search("ISIK ilk").iter().map(|i| i.id).collect::<Vec<_>>(), [first.id]);
    assert_eq!(clips.search("ş.txt").len(), 1);
    clips.pin(first.id, true);
    clips.remove(picture.id);
    for _ in 0..2 { assert!(matches!(rx.recv_timeout(Duration::from_secs(3)), Ok(ClipboardEvent::Changed))); }
    assert!(!file.exists());
    let before = clips.list();
    drop(clips);
    let (tx, rx) = channel();
    let sink = move |e| { let _ = tx.send(e); };
    let clips = Clipboard::start(folder.clone(), Limits::default(), Arc::new(sink));
    assert!(matches!(rx.recv_timeout(Duration::from_secs(5)), Ok(ClipboardEvent::Ready)));
    assert!(*clips.list() == *before && before.len() == 3);
    clips.clear(false);
    assert!(matches!(rx.recv_timeout(Duration::from_secs(3)), Ok(ClipboardEvent::Changed)));
    assert_eq!(clips.list().iter().map(|i| i.id).collect::<Vec<_>>(), [first.id]);
    clips.paste(12345, 0, false);
    assert!(matches!(rx.recv_timeout(Duration::from_secs(3)), Ok(ClipboardEvent::Failed { id: 12345, why: Failure::Gone })));
    clips.paste(first.id, 0, false);
    assert!(matches!(rx.recv_timeout(Duration::from_secs(3)), Ok(ClipboardEvent::Failed { why: Failure::NoWindow, .. })));
    std::fs::remove_dir_all(&folder).unwrap();
}
