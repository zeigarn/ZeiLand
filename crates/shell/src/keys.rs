// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The keys Windows keeps for itself: the Windows key, Alt+Tab, the volume keys, and whatever combinations the user
//! gave to us. A keyboard hook on a thread of its own watches for exactly these and lets everything else through
//! untouched. While a game fills the screen there is no hook at all.
use std::sync::{Mutex, RwLock, atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::Relaxed}};

use ::windows::Win32::{
    Foundation::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::*},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
use zei_core::Sink;

use crate::drag::{self, News, Zone};

/// What is held, and the key pressed with it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Combo { pub ctrl: bool, pub alt: bool, pub shift: bool, pub win: bool, pub key: u16 }

/// Keys by the names they have in the settings. Letters, digits and F1…F24 are not in it.
const NAMES: &[(&str, u16)] = &[
    ("Tab", 0x09), ("Enter", 0x0D), ("Pause", 0x13), ("Space", 0x20), ("PageUp", 0x21), ("PageDown", 0x22), ("End", 0x23), ("Home", 0x24), ("Left", 0x25), ("Up", 0x26), ("Right", 0x27), ("Down", 0x28),
    ("PrintScreen", 0x2C), ("Insert", 0x2D), ("Delete", 0x2E), ("Plus", 0xBB), ("Comma", 0xBC), ("Minus", 0xBD), ("Period", 0xBE), ("Backquote", 0xC0),
];

impl Combo {
    /// "Ctrl+Alt+K"
    pub fn parse(text: &str) -> Option<Combo> {
        let mut c = Combo::default();
        for part in text.split('+').map(str::trim) {
            let b = part.as_bytes();
            match part.to_ascii_lowercase().as_str() {
                "ctrl" => c.ctrl = true, "alt" => c.alt = true, "shift" => c.shift = true, "win" => c.win = true,
                _ if b.len() == 1 && b[0].is_ascii_alphanumeric() => c.key = b[0].to_ascii_uppercase() as u16,
                // The first ZeiLand wrote digits as "D1".
                k if k.starts_with('d') && b.len() == 2 && b[1].is_ascii_digit() => c.key = b[1] as u16,
                k => c.key = match NAMES.iter().find(|n| n.0.eq_ignore_ascii_case(k)) {
                    Some(n) => n.1,
                    None => k.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()).filter(|n| (1..=24).contains(n)).map(|n| 0x6F + n)?,
                },
            }
        }
        (c.key != 0).then_some(c)
    }

    pub fn name(&self) -> String {
        let key = match self.key {
            0x30..=0x39 | 0x41..=0x5A => (self.key as u8 as char).to_string(),
            0x70..=0x87 => format!("F{}", self.key - 0x6F),
            k => NAMES.iter().find(|n| n.1 == k).map_or_else(|| format!("#{k:02X}"), |n| n.0.to_owned()),
        };
        [(self.ctrl, "Ctrl"), (self.alt, "Alt"), (self.shift, "Shift"), (self.win, "Win")].iter().filter(|h| h.0).map(|h| h.1).chain([key.as_str()]).collect::<Vec<_>>().join("+")
    }

    /// A letter alone would be taken away from every program; so would what every program needs.
    pub fn may_be_taken(&self) -> bool {
        let named = matches!(self.key, 0x30..=0x39 | 0x41..=0x5A | 0x70..=0x87) || NAMES.iter().any(|n| n.1 == self.key);
        let free = self.win || self.ctrl && self.alt || self.ctrl && self.shift || self.alt && self.shift || matches!(self.key, 0x70..=0x87 | 0x13 | 0x2C) || self.alt && !matches!(self.key, 0x09 | 0x20 | 0x73);
        let windows_own = self.win && !self.ctrl && !self.alt && !self.shift && self.key == 0x4C;
        named && free && !windows_own && !(self.alt && self.key == 0x73)
    }

    pub fn windows(&self) -> (HOT_KEY_MODIFIERS, u32) {
        let mut m = HOT_KEY_MODIFIERS(0);
        for (on, bit) in [(self.ctrl, MOD_CONTROL), (self.alt, MOD_ALT), (self.shift, MOD_SHIFT), (self.win, MOD_WIN)] { if on { m |= bit; } }
        (m, self.key as u32)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    /// The Windows key alone, pressed and let go.
    Start,
    /// It is held down and nothing else is; false once that is over.
    Held(bool),
    /// The next or previous window; held until `SwitchEnd`.
    Switch { back: bool },
    SwitchEnd,
    SwitchCancel,
    Number { n: u8, shift: bool },
    /// One of the combinations given to `set`, by its number.
    Combo(u16),
    /// What was pressed while `record` was on.
    Recorded(Combo),
    /// Louder, softer, mute.
    Louder, Softer, Mute,
    /// Caps Lock or Num Lock, by its code, was let go of.
    Lock(u16),
    /// A window was taken with the Windows key held; it comes to the front.
    Taken(isize),
    /// The place on the screen it would fill if it were let go now.
    Zone(Option<Zone>),
    /// Space, over a list of files: look into the chosen one, or end that.
    Look,
    /// Something else may be chosen now; the look is over.
    LookAgain, LookEnd,
    /// Windows is about to take a picture of the screen; the key goes on to it.
    Picture,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wanted { pub start: bool, pub switch: bool, pub numbers: bool, pub volume: bool, /** Windows can be dragged with the Windows key held. */ pub drag: bool, /** Space in a list of files. */ pub look: bool, pub combos: Vec<Combo> }

pub fn shift_held() -> bool { unsafe { GetAsyncKeyState(VK_SHIFT.0 as i32) < 0 } }

/// Marks what we type ourselves.
const OURS: usize = 0x5A45_4931;
/// A key no keyboard has. Pressed by us together with the held Windows or Alt key it arrives as a hotkey, and Windows
/// lets the program that receives a hotkey come to the front.
static SIGNAL: AtomicU32 = AtomicU32::new(VK_F24.0 as u32);
/// A copy that is only being tried has a key of its own, or it would take this one from the copy in use.
/// (A key without a name: Windows has given F21 to F23 with Win meanings of their own.)
pub fn try_out() { SIGNAL.store(0x8B, Relaxed); }
fn signal() -> VIRTUAL_KEY { VIRTUAL_KEY(SIGNAL.load(Relaxed) as u16) }

static WANTED: RwLock<Wanted> = RwLock::new(Wanted { start: false, switch: false, numbers: false, volume: false, drag: false, look: false, combos: vec![] });

static LOOKING: AtomicBool = AtomicBool::new(false);
/// While a file is being looked into, Escape ends that and the arrows are told.
pub fn looking(on: bool) { LOOKING.store(on, Relaxed); }
/// When a letter was last typed: Space soon after it is part of a name being looked for.
static LETTER: AtomicU32 = AtomicU32::new(0);
static THREAD: AtomicU32 = AtomicU32::new(0);
static HOOK: AtomicIsize = AtomicIsize::new(0);
/// The hook of the pointer, only there while the Windows key is held.
static MOUSE: AtomicIsize = AtomicIsize::new(0);
static WIN: AtomicBool = AtomicBool::new(false);
static WIN_USED: AtomicBool = AtomicBool::new(false);
static SWITCHING: AtomicBool = AtomicBool::new(false);
/// Keys whose press we took: their release is ours too, whatever is held by then.
static TAKEN: [AtomicU32; 8] = [const { AtomicU32::new(0) }; 8];
static PENDING: Mutex<Vec<Key>> = Mutex::new(vec![]);
static HOTKEY: AtomicBool = AtomicBool::new(false);
/// Gets a key that can be done at once, or None: something is pending and its hotkey is on the way.
static SINK: Mutex<Option<Sink<Option<Key>>>> = Mutex::new(None);
/// The held key showed something of ours: Windows saw it alone, but must not open Start for it.
static SHOWN: AtomicBool = AtomicBool::new(false);

static RECORD: AtomicBool = AtomicBool::new(false);
/// While on, the next combination is told instead of done, whoever it belongs to.
pub fn record(on: bool) { RECORD.store(on && HOOK.load(Relaxed) != 0, Relaxed); }
pub fn records() -> bool { RECORD.load(Relaxed) }

fn note(k: Key) { if let Ok(mut p) = PENDING.lock() { p.push(k); } }

/// Tells without typing anything: for what needs no window of ours in front.
fn mention(k: Key) { if let Ok(s) = SINK.lock() && let Some(s) = &*s { s(Some(k)); } }

fn typed(k: VIRTUAL_KEY, up: bool) -> INPUT {
    let far = matches!(k, VK_LWIN | VK_RWIN | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN);
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT {
            wVk: k, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) } | if far { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) },
            time: 0, dwExtraInfo: OURS } },
    }
}

fn tell(k: Key, then: &[(VIRTUAL_KEY, bool)]) {
    note(k);
    let mut keys = vec![typed(signal(), false), typed(signal(), true)];
    keys.extend(then.iter().map(|(k, up)| typed(*k, *up)));
    unsafe { SendInput(&keys, size_of::<INPUT>() as i32); }
    // Told in both ways: should the hotkey get lost (the key was let go of too soon), it is still done a moment later,
    // and never waits for the next press.
    if let Ok(s) = SINK.lock() && let Some(s) = &*s { s(None); }
}

/// Presses keys one after the other and lets go of them in reverse, as if typed. Our own hook leaves them alone.
pub fn press(keys: &[u16]) {
    let mut all: Vec<INPUT> = keys.iter().map(|k| typed(VIRTUAL_KEY(*k), false)).collect();
    all.extend(keys.iter().rev().map(|k| typed(VIRTUAL_KEY(*k), true)));
    unsafe { SendInput(&all, size_of::<INPUT>() as i32); }
}

/// Types a text into the window in front, letter by letter, whatever the keyboard has.
pub fn write(text: &str) {
    let one = |unit: u16, up: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: unit, dwFlags: KEYEVENTF_UNICODE | if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, time: 0, dwExtraInfo: OURS } } };
    let all: Vec<INPUT> = text.encode_utf16().flat_map(|u| [one(u, false), one(u, true)]).collect();
    unsafe { SendInput(&all, size_of::<INPUT>() as i32); }
}

/// No hotkey will come: what is pending has to be done now.
pub fn at_once() -> bool { !HOTKEY.load(Relaxed) }

/// The held Windows key has done something: letting go of it opens nothing.
pub fn use_up() { WIN_USED.store(true, Relaxed); SHOWN.store(true, Relaxed); }

/// Whether a Windows key is down as Windows sees it: news of its release may be kept back by another program.
pub fn win_down() -> bool { unsafe { GetAsyncKeyState(VK_LWIN.0 as i32) < 0 || GetAsyncKeyState(VK_RWIN.0 as i32) < 0 } }

/// For the stage: as if it had been pressed.
pub fn pretend(k: Key) { note(k); }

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
        let Ok(wanted) = WANTED.try_read() else { return next() };
        let (cell, bit) = (&TAKEN[(key.0 as usize >> 5) & 7], 1u32 << (key.0 & 31));

        if key == VK_LWIN || key == VK_RWIN {
            if !up {
                // Not down until now: a new press, even if the last release was missed (the lock screen).
                if !WIN.swap(true, Relaxed) || !down(VK_LWIN) && !down(VK_RWIN) { WIN_USED.store(false, Relaxed); SHOWN.store(false, Relaxed); if !RECORD.load(Relaxed) { mention(Key::Held(true)); } if wanted.drag { follow(true); } }
                return next();
            }
            let alone = WIN.swap(false, Relaxed) && !WIN_USED.load(Relaxed);
            mention(Key::Held(false));
            follow(false);
            if alone && wanted.start && !down(VK_CONTROL) && !down(VK_SHIFT) && !down(VK_MENU) {
                // Another key inside the press keeps Windows' own Start closed; the release is typed after it.
                tell(Key::Start, &[(key, true)]);
                return stop;
            }
            // (On trial always: the copy in use would take what is left of it for a press of its own.)
            if SHOWN.swap(false, Relaxed) || signal() != VK_F24 { let keys = [typed(signal(), false), typed(signal(), true), typed(key, true)]; SendInput(&keys, size_of::<INPUT>() as i32); return stop; }
            return next();
        }
        if up && cell.fetch_and(!bit, Relaxed) & bit != 0 { return stop; }
        if up && (key == VK_CAPITAL || key == VK_NUMLOCK) { mention(Key::Lock(key.0)); }
        if RECORD.load(Relaxed) && !matches!(key, VK_SHIFT | VK_LSHIFT | VK_RSHIFT | VK_CONTROL | VK_LCONTROL | VK_RCONTROL | VK_MENU | VK_LMENU | VK_RMENU) {
            if !up {
                RECORD.store(false, Relaxed);
                cell.fetch_or(bit, Relaxed);
                if WIN.load(Relaxed) { use_up(); }
                mention(Key::Recorded(Combo { ctrl: down(VK_CONTROL), alt: down(VK_MENU), shift: down(VK_SHIFT), win: WIN.load(Relaxed), key: key.0 }));
            }
            return stop;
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
        if key == VK_TAB && k.flags.0 & LLKHF_ALTDOWN.0 != 0 && wanted.switch && !down(VK_CONTROL) && !WIN.load(Relaxed) {
            if !up { SWITCHING.store(true, Relaxed); tell(Key::Switch { back: down(VK_SHIFT) }, &[]); }
            return stop;
        }
        if wanted.volume && let Some(k) = match key { VK_VOLUME_UP => Some(Key::Louder), VK_VOLUME_DOWN => Some(Key::Softer), VK_VOLUME_MUTE => Some(Key::Mute), _ => None } {
            if !up { mention(k); }
            return stop;
        }

        // The release may have been missed (the lock screen takes the keyboard away).
        if WIN.load(Relaxed) && !down(VK_LWIN) && !down(VK_RWIN) { WIN.store(false, Relaxed); mention(Key::Held(false)); follow(false); }
        let win = WIN.load(Relaxed);
        if up { return next(); }
        if win && !WIN_USED.swap(true, Relaxed) { mention(Key::Held(false)); }

        if wanted.look && !win && !down(VK_CONTROL) && !down(VK_MENU) && !down(VK_SHIFT) {
            let looking = LOOKING.load(Relaxed);
            match key {
                VK_SPACE if looking || k.time.wrapping_sub(LETTER.load(Relaxed)) > 1000 && crate::explorer::has_keys() => {
                    if cell.fetch_or(bit, Relaxed) & bit == 0 { mention(Key::Look); }
                    return stop;
                }
                VK_ESCAPE if looking => { cell.fetch_or(bit, Relaxed); mention(Key::LookEnd); return stop; }
                VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_HOME | VK_END | VK_PRIOR | VK_NEXT if looking => mention(Key::LookAgain),
                _ if (0x30..=0x5A).contains(&key.0) => LETTER.store(k.time, Relaxed),
                _ => {}
            }
        }

        let held = Combo { ctrl: down(VK_CONTROL), alt: down(VK_MENU), shift: down(VK_SHIFT), win, key: key.0 };
        let ours = match wanted.combos.iter().position(|c| *c == held) {
            Some(i) => Some(Key::Combo(i as u16)),
            None if win && wanted.numbers && !held.ctrl && !held.alt && (0x31..=0x39).contains(&key.0) => Some(Key::Number { n: (key.0 - 0x30) as u8, shift: held.shift }),
            None => None,
        };
        if let Some(k) = ours {
            // Held down it repeats itself; once is enough.
            if cell.fetch_or(bit, Relaxed) & bit == 0 { tell(k, &[]); }
            return stop;
        }
        if key == VK_SNAPSHOT || key.0 == 0x53 && win && held.shift { mention(Key::Picture); }
        next()
    }
}

/// Asks the hook's own thread to listen to the pointer, or to stop.
fn follow(on: bool) { if on || MOUSE.load(Relaxed) != 0 { unsafe { let _ = PostThreadMessageW(THREAD.load(Relaxed), FOLLOW, WPARAM(on as usize), LPARAM(0)); } } }

thread_local! { /** Where the pointer was when the key went down. */ static REST: std::cell::Cell<Option<POINT>> = const { std::cell::Cell::new(None) }; }

unsafe extern "system" fn mouse(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if code != HC_ACTION as i32 { return CallNextHookEx(None, code, wp, lp); }
        let m = &*(lp.0 as *const MSLLHOOKSTRUCT);
        // Someone who moves the pointer is about to do something, not waiting for the list of keys.
        if let Some(r) = REST.get() && (m.pt.x - r.x).abs().max((m.pt.y - r.y).abs()) > 40 { REST.set(None); if !SHOWN.load(Relaxed) { mention(Key::Held(false)); } }
        let held = WIN.load(Relaxed) && (GetAsyncKeyState(VK_LWIN.0 as i32) < 0 || GetAsyncKeyState(VK_RWIN.0 as i32) < 0);
        let ours = drag::pointer(wp.0 as u32, m.pt, held, &heard);
        if ours { return LRESULT(1); }
        CallNextHookEx(None, code, wp, lp)
    }
}

fn heard(n: News) {
    match n {
        News::Taken(w) => { mention(Key::Held(false)); use_up(); tell(Key::Taken(w), &[]); }
        News::Zone(z) => mention(Key::Zone(z)),
        News::Done => { mention(Key::Zone(None)); if !WIN.load(Relaxed) { follow(false); } }
    }
}

const SET: u32 = WM_APP + 1;
const FOLLOW: u32 = WM_APP + 2;

pub struct Keys;

impl Keys {
    /// `sink` gets what can be done at once, or None: look at what is `pending`; the hotkey may say that too.
    pub fn start(sink: Sink<Option<Key>>) -> Keys {
        if let Ok(mut s) = SINK.lock() { *s = Some(sink); }
        if let Ok(mut w) = WANTED.write() { *w = Wanted::default(); } // the first `set` has to hook anew
        let (ready, wait) = std::sync::mpsc::channel();
        crate::util::worker("keys", move || unsafe {
            let mut m = MSG::default();
            let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE); // makes the queue
            THREAD.store(GetCurrentThreadId(), Relaxed);
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
            let _ = ready.send(());
            let unhook = || { let h = HOOK.swap(0, Relaxed); if h != 0 { let _ = UnhookWindowsHookEx(HHOOK(h as _)); } };
            let hook = || if let Ok(module) = GetModuleHandleW(None) && let Ok(h) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), Some(module.into()), 0) { HOOK.store(h.0 as isize, Relaxed); };
            let leave = || { drag::give_up(&heard); let h = MOUSE.swap(0, Relaxed); if h != 0 { let _ = UnhookWindowsHookEx(HHOOK(h as _)); } };
            // Windows quietly drops a hook that once answered too late (the PC was busy, or asleep) and tells nobody:
            // it is made anew now and then.
            // (A copy on trial stays before the one in use, which does the same.)
            SetTimer(None, 0, if signal() == VK_F24 { 30_000 } else { 400 }, None);
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                if m.message == WM_TIMER {
                    let busy = WIN.load(Relaxed) || SWITCHING.load(Relaxed) || TAKEN.iter().any(|t| t.load(Relaxed) != 0);
                    if MOUSE.load(Relaxed) != 0 && GetAsyncKeyState(VK_LBUTTON.0 as i32) >= 0 && GetAsyncKeyState(VK_RBUTTON.0 as i32) >= 0 && GetAsyncKeyState(VK_LWIN.0 as i32) >= 0 && GetAsyncKeyState(VK_RWIN.0 as i32) >= 0 { leave(); }
                    let stuck = GetAsyncKeyState(VK_LWIN.0 as i32) >= 0 && GetAsyncKeyState(VK_RWIN.0 as i32) >= 0 && GetAsyncKeyState(VK_MENU.0 as i32) >= 0;
                    if HOOK.load(Relaxed) != 0 && (!busy || stuck) { unhook(); hook(); }
                    continue;
                }
                if m.message == FOLLOW {
                    // A window in hand is held on to until the button is let go of.
                    if m.wParam.0 == 0 { if !drag::going() { leave(); } }
                    else if MOUSE.load(Relaxed) == 0 && WIN.load(Relaxed) && let Ok(module) = GetModuleHandleW(None) && let Ok(h) = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), Some(module.into()), 0) {
                        MOUSE.store(h.0 as isize, Relaxed);
                        let mut p = POINT::default();
                        REST.set(GetCursorPos(&mut p).ok().map(|_| p));
                    }
                    continue;
                }
                if m.message != SET { continue; }
                unhook();
                leave();
                WIN.store(false, Relaxed);
                SWITCHING.store(false, Relaxed);
                for t in &TAKEN { t.store(0, Relaxed); }
                if m.wParam.0 != 0 { hook(); }
            }
            unhook();
            leave();
        });
        let _ = wait.recv();
        Keys
    }

    /// Which keys to take; none at all takes the hook away.
    pub fn set(&self, w: Wanted) {
        let any = |w: &Wanted| *w != Wanted::default();
        let Ok(mut now) = WANTED.write() else { return };
        let (before, after) = (any(&now), any(&w));
        *now = w;
        drop(now);
        if before != after { self.post(after); }
    }
    fn post(&self, on: bool) { unsafe { let _ = PostThreadMessageW(THREAD.load(Relaxed), SET, WPARAM(on as usize), LPARAM(0)); } }

    /// After a sleep or the lock screen: whatever was held then is not held now, and the hook may be gone.
    pub fn again(&self) { let on = WANTED.read().is_ok_and(|w| *w != Wanted::default()); self.post(on); }

    /// The window that gets WM_HOTKEY when something was pressed.
    pub fn attach(&self, h: isize) {
        let mut all = true;
        for i in 0..16 { all &= unsafe { RegisterHotKey(Some(HWND(h as _)), 0x5A00 + i, HOT_KEY_MODIFIERS(i as u32), signal().0 as u32).is_ok() }; }
        HOTKEY.store(all, Relaxed);
    }
    pub fn is_ours(id: usize) -> bool { (0x5A00..0x5A10).contains(&id) }
}

impl Drop for Keys {
    fn drop(&mut self) { unsafe { let _ = PostThreadMessageW(THREAD.load(Relaxed), WM_QUIT, WPARAM(0), LPARAM(0)); } }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combos_by_name() {
        let c = Combo { ctrl: true, alt: true, key: 0x4B, ..Default::default() };
        assert_eq!((Combo::parse("Ctrl+Alt+K"), c.name().as_str()), (Some(c), "Ctrl+Alt+K"));
        assert_eq!(Combo::parse("F13").map(|c| c.key), Some(0x7C));
        assert_eq!(Combo::parse("win + shift+tab").map(|c| c.name()).as_deref(), Some("Shift+Win+Tab"));
        assert_eq!((Combo::parse("Alt+D3").map(|c| c.key), Combo::parse("Alt+D").map(|c| c.key)), (Some(0x33), Some(0x44)));
        for bad in ["", "Ctrl+", "Ctrl", "Win+Nothing", "F25"] { assert_eq!(Combo::parse(bad), None, "{bad}"); }
        for n in NAMES { let c = Combo { win: true, key: n.1, ..Default::default() }; assert_eq!(Combo::parse(&c.name()), Some(c)); }
    }

    #[test]
    fn nothing_everybody_needs() {
        for bad in ["K", "Shift+K", "Ctrl+C", "Alt+Tab", "Alt+F4", "Win+L", "Enter", "Tab"] { assert!(!Combo::parse(bad).unwrap().may_be_taken(), "{bad}"); }
        for good in ["Win+Tab", "F13", "Pause", "Ctrl+Shift+K", "Win+Period", "PrintScreen", "Alt+Backquote"] { assert!(Combo::parse(good).unwrap().may_be_taken(), "{good}"); }
    }
}
