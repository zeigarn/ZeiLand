//! The keys Windows keeps for itself: the Windows key, Alt+Tab and some of its combinations. A keyboard hook on a
//! thread of its own watches for exactly these and lets everything else through untouched. While a game fills the
//! screen there is no hook at all.
use std::sync::{Mutex, atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::Relaxed}};

use ::windows::Win32::{
    Foundation::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::*},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
use zei_core::Sink;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    Start,
    /// The next or previous window; held until `SwitchEnd`.
    Switch { back: bool },
    SwitchEnd,
    SwitchCancel,
    Clipboard,
    Control,
    Centre,
    Search,
    Number { n: u8, shift: bool },
    /// Windows is about to take a picture of the screen; the key goes on to it.
    Picture,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wanted { pub start: bool, pub switch: bool, pub clipboard: bool, pub control: bool, pub centre: bool, pub numbers: bool }

/// Marks what we type ourselves.
const OURS: usize = 0x5A45_4931;
/// A key no keyboard has. Pressed by us together with the held Windows or Alt key it arrives as a hotkey, and Windows
/// lets the program that receives a hotkey come to the front.
const SIGNAL: VIRTUAL_KEY = VK_F24;

static WANTED: AtomicU32 = AtomicU32::new(0);
static THREAD: AtomicU32 = AtomicU32::new(0);
static HOOK: AtomicIsize = AtomicIsize::new(0);
static WIN: AtomicBool = AtomicBool::new(false);
static WIN_USED: AtomicBool = AtomicBool::new(false);
static SWITCHING: AtomicBool = AtomicBool::new(false);
static PENDING: Mutex<Vec<Key>> = Mutex::new(vec![]);
static HOTKEY: AtomicBool = AtomicBool::new(false);
static SINK: Mutex<Option<Sink<()>>> = Mutex::new(None);
/// No hotkey will follow: what is pending has to be done at once.
static NOW: AtomicBool = AtomicBool::new(false);

fn wants(bit: u32) -> bool { WANTED.load(Relaxed) & 1 << bit != 0 }

fn tell(k: Key, then: &[(VIRTUAL_KEY, bool)]) {
    if let Ok(mut p) = PENDING.lock() { p.push(k); }
    let key = |k: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT {
            wVk: k, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) } | if k == VK_LWIN || k == VK_RWIN { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) },
            time: 0, dwExtraInfo: OURS } },
    };
    let mut typed = vec![key(SIGNAL, false), key(SIGNAL, true)];
    typed.extend(then.iter().map(|(k, up)| key(*k, *up)));
    unsafe { SendInput(&typed, size_of::<INPUT>() as i32); }
    // Held together with other keys it is no hotkey of ours.
    let held = |k: VIRTUAL_KEY| unsafe { GetAsyncKeyState(k.0 as i32) } < 0;
    let odd = held(VK_CONTROL) || held(VK_MENU) && (held(VK_LWIN) || held(VK_RWIN));
    // Told in both ways: should the hotkey get lost (the key was let go of too soon), it is still done a moment later,
    // and never waits for the next press.
    if odd || !HOTKEY.load(Relaxed) { NOW.store(true, Relaxed); }
    if let Ok(s) = SINK.lock() && let Some(s) = &*s { s(()); }
}

/// Whether to do what is pending now, or to give the hotkey a moment to arrive.
pub fn at_once() -> bool { NOW.swap(false, Relaxed) }

/// For the stage: as if it had been pressed.
pub fn pretend(k: Key) { if let Ok(mut p) = PENDING.lock() { p.push(k); } }

/// What was pressed since the last call; asked for when the hotkey (or the sink) says so.
pub fn pending() -> Vec<Key> { PENDING.lock().map(|mut p| std::mem::take(&mut *p)).unwrap_or_default() }

unsafe extern "system" fn hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let next = || CallNextHookEx(None, code, wp, lp);
        if code != HC_ACTION as i32 { return next(); }
        let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
        if k.dwExtraInfo == OURS { return next(); }
        let key = VIRTUAL_KEY(k.vkCode as u16);
        let up = wp.0 as u32 == WM_KEYUP || wp.0 as u32 == WM_SYSKEYUP;
        let down = |k: VIRTUAL_KEY| GetAsyncKeyState(k.0 as i32) < 0;
        let stop = LRESULT(1);

        if !up && (key == VK_SNAPSHOT || key.0 == 0x53 && WIN.load(Relaxed) && down(VK_SHIFT)) {
            if let Ok(mut p) = PENDING.lock() { p.push(Key::Picture); }
            NOW.store(true, Relaxed);
            if let Ok(s) = SINK.lock() && let Some(s) = &*s { s(()); }
        }
        if key == VK_LWIN || key == VK_RWIN {
            if !up {
                // Not down until now: a new press, even if the last release was missed (the lock screen).
                if !WIN.swap(true, Relaxed) || !down(VK_LWIN) && !down(VK_RWIN) { WIN_USED.store(false, Relaxed); }
                return next();
            }
            let alone = WIN.swap(false, Relaxed) && !WIN_USED.load(Relaxed);
            if alone && wants(0) && !down(VK_CONTROL) && !down(VK_SHIFT) && !down(VK_MENU) {
                // Another key inside the press keeps Windows' own Start closed; the release is typed after it.
                tell(Key::Start, &[(key, true)]);
                return stop;
            }
            return next();
        }

        if SWITCHING.load(Relaxed) {
            if key == VK_LMENU || key == VK_MENU || key == VK_RMENU {
                if up {
                    SWITCHING.store(false, Relaxed);
                    tell(Key::SwitchEnd, &[(key, true)]);
                    return stop;
                }
            } else if !down(VK_MENU) {
                // The release was missed: Ctrl+Alt+Del or a question of Windows came in between.
                SWITCHING.store(false, Relaxed);
                tell(Key::SwitchCancel, &[]);
            } else if key == VK_ESCAPE { if !up { tell(Key::SwitchCancel, &[]); } return stop; }
        }
        if key == VK_TAB && k.flags.0 & LLKHF_ALTDOWN.0 != 0 && wants(1) && !down(VK_CONTROL) && !WIN.load(Relaxed) {
            if !up { SWITCHING.store(true, Relaxed); tell(Key::Switch { back: down(VK_SHIFT) }, &[]); }
            return stop;
        }

        if WIN.load(Relaxed) {
            // The release may have been missed (the lock screen takes the keyboard away).
            if !down(VK_LWIN) && !down(VK_RWIN) { WIN.store(false, Relaxed); return next(); }
            let plain = !down(VK_CONTROL) && !down(VK_MENU);
            let ours = match key.0 {
                0x56 if wants(2) && plain && !down(VK_SHIFT) => Some(Key::Clipboard),
                0x41 if wants(3) && plain && !down(VK_SHIFT) => Some(Key::Control),
                0x4E if wants(4) && plain && !down(VK_SHIFT) => Some(Key::Centre),
                0x53 | 0x51 if wants(0) && plain && !down(VK_SHIFT) => Some(Key::Search),
                n @ 0x31..=0x39 if wants(5) && plain => Some(Key::Number { n: (n - 0x30) as u8, shift: down(VK_SHIFT) }),
                _ => None,
            };
            if !up { WIN_USED.store(true, Relaxed); }
            if let Some(k) = ours { if !up { tell(k, &[]); } return stop; }
        }
        next()
    }
}

const SET: u32 = WM_APP + 1;

pub struct Keys;

impl Keys {
    /// `sink` is only used when the hotkey could not be had.
    pub fn start(sink: Sink<()>) -> Keys {
        if let Ok(mut s) = SINK.lock() { *s = Some(sink); }
        WANTED.store(0, Relaxed); // the first `set` has to hook anew
        let (ready, wait) = std::sync::mpsc::channel();
        crate::util::worker("keys", move || unsafe {
            let mut m = MSG::default();
            let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE); // makes the queue
            THREAD.store(GetCurrentThreadId(), Relaxed);
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
            let _ = ready.send(());
            let unhook = || { let h = HOOK.swap(0, Relaxed); if h != 0 { let _ = UnhookWindowsHookEx(HHOOK(h as _)); } };
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                if m.message != SET { continue; }
                unhook();
                WIN.store(false, Relaxed);
                SWITCHING.store(false, Relaxed);
                if m.wParam.0 != 0 && let Ok(module) = GetModuleHandleW(None)
                    && let Ok(h) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), Some(module.into()), 0) { HOOK.store(h.0 as isize, Relaxed); }
            }
            unhook();
        });
        let _ = wait.recv();
        Keys
    }

    /// Which keys to take; none at all takes the hook away.
    pub fn set(&self, w: Wanted) {
        let bits = [w.start, w.switch, w.clipboard, w.control, w.centre, w.numbers].iter().enumerate().fold(0, |b, (i, on)| b | (*on as u32) << i);
        let before = WANTED.swap(bits, Relaxed);
        if (before == 0) != (bits == 0) { unsafe { let _ = PostThreadMessageW(THREAD.load(Relaxed), SET, WPARAM(bits as usize), LPARAM(0)); } }
    }

    /// The window that gets WM_HOTKEY when something was pressed.
    pub fn attach(&self, h: isize) {
        let mut all = true;
        for (i, held) in [MOD_WIN, MOD_ALT, MOD_WIN | MOD_SHIFT, MOD_ALT | MOD_SHIFT].into_iter().enumerate() {
            all &= unsafe { RegisterHotKey(Some(HWND(h as _)), 0x5A00 + i as i32, held, SIGNAL.0 as u32).is_ok() };
        }
        HOTKEY.store(all, Relaxed);
    }
    pub fn is_ours(id: usize) -> bool { (0x5A00..0x5A04).contains(&id) }
}

impl Drop for Keys {
    fn drop(&mut self) { unsafe { let _ = PostThreadMessageW(THREAD.load(Relaxed), WM_QUIT, WPARAM(0), LPARAM(0)); } }
}
