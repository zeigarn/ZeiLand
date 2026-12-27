// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Pressing Ctrl+V for the user in the window they came from.
use std::{thread::sleep, time::{Duration, Instant}};

use windows::Win32::{
    Foundation::HWND,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

/// Brings the window to the front, if it is not there, and presses the keys. False if it did not come.
pub fn into(window: HWND) -> bool {
    unsafe {
        let window = GetAncestor(window, GA_ROOT);
        if window.is_invalid() { return false; }
        let there = || GetForegroundWindow() == window;
        // Ours may be closing just now, in which case Windows is about to do it by itself.
        if !there() { let _ = SetForegroundWindow(window); }
        if !wait(Duration::from_millis(600), there) { return false; }
        // Held keys would make another shortcut of it: the user gets a moment to let go of theirs.
        let held = |k: &VIRTUAL_KEY| GetAsyncKeyState(k.0 as i32) < 0;
        const OTHERS: [VIRTUAL_KEY; 8] = [VK_LSHIFT, VK_RSHIFT, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN, VK_LCONTROL, VK_RCONTROL];
        wait(Duration::from_millis(400), || !OTHERS.iter().any(held));
        let mut keys: Vec<INPUT> = OTHERS.iter().filter(|k| held(k)).map(|k| key(*k, true)).collect();
        // The window has the front, its text field needs a moment more to have the focus.
        sleep(Duration::from_millis(20));
        keys.extend([key(VK_LCONTROL, false), key(VK_V, false), key(VK_V, true), key(VK_LCONTROL, true)]);
        there() && SendInput(&keys, size_of::<INPUT>() as i32) == keys.len() as u32
    }
}

fn wait(most: Duration, done: impl Fn() -> bool) -> bool {
    let end = Instant::now() + most;
    while !done() { if Instant::now() > end { return false; } sleep(Duration::from_millis(5)); }
    true
}

fn key(k: VIRTUAL_KEY, up: bool) -> INPUT {
    let extended = matches!(k, VK_RMENU | VK_RCONTROL | VK_LWIN | VK_RWIN);
    let mut flags = if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
    if extended { flags |= KEYEVENTF_EXTENDEDKEY; }
    // Remote desktops and some games look at the scan code only.
    let scan = unsafe { MapVirtualKeyW(k.0 as u32, MAPVK_VK_TO_VSC) } as u16;
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: k, wScan: scan, dwFlags: flags, ..Default::default() } } }
}
