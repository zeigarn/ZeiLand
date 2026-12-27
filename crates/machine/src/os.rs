// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Small wrappers the other modules share.
use std::{
    sync::{OnceLock, mpsc},
    thread,
    time::Duration,
};

use windows::{
    Win32::{
        Foundation::{FILETIME, HANDLE, HMODULE, WAIT_OBJECT_0},
        System::{LibraryLoader::*, Registry::*, Threading::*},
    },
    core::{HSTRING, Owned, PCSTR, PCWSTR, PWSTR, Result},
};

/// Starts a named thread. Windows refusing one means it is out of memory; nothing sensible is left to do then.
pub fn spawn(name: &str, work: impl FnOnce() + Send + 'static) -> thread::JoinHandle<()> {
    thread::Builder::new().name(format!("zei-{name}")).spawn(work).expect("a thread")
}

/// Runs a short job off the caller's thread, one after the other in the order given, so that switching something
/// off and on again quickly ends the way it was asked last.
pub fn later(job: impl FnOnce() + Send + 'static) {
    type Job = Box<dyn FnOnce() + Send>;
    static QUEUE: OnceLock<mpsc::Sender<Job>> = OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Job>();
        spawn("jobs", move || {
            for job in rx {
                // One job's bug must not take the ones after it along.
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
            }
        });
        tx
    });
    let _ = queue.send(Box::new(job));
}

/// An auto-reset event, shared between the thread that waits and the ones that wake it.
pub struct Event(Owned<HANDLE>);

// A handle is a number the kernel looks up; any thread may use it.
unsafe impl Send for Event {}
unsafe impl Sync for Event {}

impl Event {
    pub fn new() -> Result<Event> { unsafe { Ok(Event(Owned::new(CreateEventW(None, false, false, None)?))) } }
    pub fn set(&self) { unsafe { let _ = SetEvent(*self.0); } }
    pub fn handle(&self) -> HANDLE { *self.0 }
}

/// Which of the handles became ready first; none when the time ran out.
pub fn wait_any(handles: &[HANDLE], timeout: Option<Duration>) -> Option<usize> {
    let ms = timeout.map_or(INFINITE, |t| t.as_millis().min(INFINITE as u128 - 1) as u32);
    let at = unsafe { WaitForMultipleObjects(handles, false, ms) }.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
    (at < handles.len()).then_some(at)
}

pub fn ticks(t: FILETIME) -> u64 { (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64 }

/// The time now, as Windows writes it down.
pub fn now_ticks() -> u64 { ticks(unsafe { windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime() }) }
/// How long the PC has been running, sleep included.
pub fn up_ms() -> u64 { unsafe { windows::Win32::System::SystemInformation::GetTickCount64() } }

/// A library from System32, for functions that are undocumented or not on every Windows.
pub fn system_library(name: PCWSTR) -> Option<HMODULE> {
    unsafe { LoadLibraryExW(name, None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok() }
}

/// A function by name, as the type the caller knows it to have.
///
/// # Safety
/// `F` must be the function pointer type of what the library exports under that name.
pub unsafe fn symbol<F: Copy>(library: HMODULE, name: PCSTR) -> Option<F> {
    const { assert!(size_of::<F>() == size_of::<usize>()) };
    unsafe { GetProcAddress(library, name).map(|f| std::mem::transmute_copy(&f)) }
}

/// A window that only a test sees: 1x1, far off the screen, never in front.
#[cfg(test)]
pub mod test_window {
    use windows::Win32::{Foundation::*, UI::WindowsAndMessaging::*};

    use super::*;

    /// Goes away with the test's thread.
    pub fn open(style: WINDOW_STYLE) -> HWND {
        unsafe {
            let extended = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            CreateWindowExW(extended, windows::core::w!("Static"), None, WS_POPUP | style, -32000, -32000, 1, 1, None, None, None, None).unwrap()
        }
    }

    /// What was posted to this thread's windows.
    pub fn posted(during: Duration) -> Vec<(HWND, u32)> {
        let end = std::time::Instant::now() + during;
        let (mut all, mut message) = (Vec::new(), MSG::default());
        while std::time::Instant::now() < end {
            while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() { all.push((message.hwnd, message.message)); }
            thread::sleep(Duration::from_millis(5));
        }
        all
    }
}

/// Registry values, read and written in one call each.
pub mod reg {
    use super::*;

    pub fn dword(root: HKEY, key: &str, value: &str) -> Option<u32> {
        let (mut data, mut size) = (0u32, 4u32);
        let done = unsafe {
            RegGetValueW(root, &HSTRING::from(key), &HSTRING::from(value), RRF_RT_REG_DWORD, None, Some((&raw mut data).cast()), Some(&mut size))
        };
        done.is_ok().then_some(data)
    }

    pub fn qword(root: HKEY, key: &str, value: &str) -> Option<u64> {
        Some(u64::from_le_bytes(bytes(root, key, value, RRF_RT_REG_QWORD)?.try_into().ok()?))
    }

    pub fn binary(root: HKEY, key: &str, value: &str) -> Option<Vec<u8>> { bytes(root, key, value, RRF_RT_REG_BINARY) }

    pub fn string(root: HKEY, key: &str, value: &str) -> Option<String> {
        let data = bytes(root, key, value, RRF_RT_REG_SZ)?;
        let wide: Vec<u16> = data.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|c| *c != 0).collect();
        Some(String::from_utf16_lossy(&wide))
    }

    fn bytes(root: HKEY, key: &str, value: &str, kind: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
        let (key, value) = (HSTRING::from(key), HSTRING::from(value));
        let mut size = 0u32;
        unsafe {
            RegGetValueW(root, &key, &value, kind, None, None, Some(&mut size)).ok().ok()?;
            let mut data = vec![0u8; size as usize];
            RegGetValueW(root, &key, &value, kind, None, Some(data.as_mut_ptr().cast()), Some(&mut size)).ok().ok()?;
            data.truncate(size as usize);
            Some(data)
        }
    }

    pub fn set_dword(root: HKEY, key: &str, value: &str, data: u32) -> Result<()> { set(root, key, value, REG_DWORD, &data.to_le_bytes()) }
    pub fn set_binary(root: HKEY, key: &str, value: &str, data: &[u8]) -> Result<()> { set(root, key, value, REG_BINARY, data) }

    fn set(root: HKEY, key: &str, value: &str, kind: REG_VALUE_TYPE, data: &[u8]) -> Result<()> {
        unsafe { RegSetKeyValueW(root, &HSTRING::from(key), &HSTRING::from(value), kind.0, Some(data.as_ptr().cast()), data.len() as u32).ok() }
    }

    pub fn open(root: HKEY, key: &str, access: REG_SAM_FLAGS) -> Option<Owned<HKEY>> {
        let mut found = HKEY::default();
        unsafe {
            RegOpenKeyExW(root, &HSTRING::from(key), None, access, &mut found).ok().ok()?;
            Some(Owned::new(found))
        }
    }

    pub fn exists(root: HKEY, key: &str) -> bool { open(root, key, KEY_READ).is_some() }

    pub fn subkeys(root: HKEY, key: &str) -> Vec<String> {
        let Some(key) = open(root, key, KEY_READ) else { return Vec::new() };
        let mut name = [0u16; 256]; // a key's name is 255 characters at most
        (0..).map_while(|i| {
            let mut len = name.len() as u32;
            unsafe { RegEnumKeyExW(*key, i, Some(PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None).ok().ok()?; }
            Some(String::from_utf16_lossy(&name[..len as usize]))
        }).collect()
    }

    /// Tells an event when something in a key (or below it) changes. Each change has to be asked for anew with `arm`.
    pub struct Watched { key: Owned<HKEY>, pub changed: super::Event }

    impl Watched {
        pub fn new(root: HKEY, key: &str) -> Option<Watched> {
            let watched = Watched { key: open(root, key, KEY_NOTIFY)?, changed: super::Event::new().ok()? };
            watched.arm().then_some(watched)
        }
        pub fn arm(&self) -> bool {
            let what = REG_NOTIFY_CHANGE_LAST_SET | REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_THREAD_AGNOSTIC;
            unsafe { RegNotifyChangeKeyValue(*self.key, true, what, Some(self.changed.handle()), true).is_ok() }
        }
    }
}
