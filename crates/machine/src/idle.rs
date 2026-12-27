// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! How long nobody has touched the PC. Windows knows about the mouse and the keyboard but doesn't count a game
//! controller as input, so without this the always-on display would come up over a game played with one.
use std::{
    sync::{Arc, atomic::{AtomicU64, Ordering::Relaxed}, mpsc},
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        System::SystemInformation::{GetTickCount, GetTickCount64},
        UI::Input::{KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO}, XboxController::{XINPUT_GAMEPAD, XINPUT_STATE}},
    },
    core::{s, w},
};

use crate::os;

/// How closely controllers are watched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Watch {
    Off,
    /// While waiting for the PC to fall idle: every two seconds, if one is plugged in.
    Loosely,
    /// While something is showing that the first touch should take away.
    Closely,
}

pub struct Idle { tell: mpsc::Sender<Watch>, used: Arc<AtomicU64> }

impl Default for Idle { fn default() -> Idle { Idle::new() } }

impl Idle {
    /// Controllers are not watched until `watch` says so.
    pub fn new() -> Idle {
        let (tell, told) = mpsc::channel();
        let used = Arc::new(AtomicU64::new(0));
        let note = used.clone();
        os::spawn("idle", move || run(told, &note));
        Idle { tell, used }
    }

    pub fn watch(&self, how: Watch) { let _ = self.tell.send(how); }

    /// Since the last mouse, keyboard or (while watched) controller input. Instant.
    pub fn since_input(&self) -> Duration {
        let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        // The input first: asked the other way round, a key pressed in between would lie in the future.
        let known = unsafe { GetLastInputInfo(&mut last) }.as_bool();
        let hands = if known { unsafe { GetTickCount() }.wrapping_sub(last.dwTime) as u64 } else { 0 };
        let pad = self.used.load(Relaxed);
        let ms = if pad == 0 { hands } else { hands.min(unsafe { GetTickCount64() }.saturating_sub(pad)) };
        Duration::from_millis(ms)
    }
}

/// Seconds since the last key or move of the mouse.
pub fn still_for() -> u32 {
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    if unsafe { GetLastInputInfo(&mut last) }.as_bool() { unsafe { GetTickCount() }.wrapping_sub(last.dwTime) / 1000 } else { 0 }
}

type GetState = unsafe extern "system" fn(u32, *mut XINPUT_STATE) -> u32;

fn run(told: mpsc::Receiver<Watch>, used: &AtomicU64) {
    let mut pads = Pads::default();
    let mut library: Option<Option<GetState>> = None;
    let mut how = Watch::Off;
    loop {
        let every = match how {
            Watch::Off => None,
            Watch::Closely => Some(Duration::from_millis(250)),
            Watch::Loosely if pads.any() => Some(Duration::from_secs(2)),
            // Nothing plugged in: just notice when that changes.
            Watch::Loosely => Some(Duration::from_secs(30)),
        };
        let news = match every { Some(t) => told.recv_timeout(t), None => told.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected) };
        match news {
            Ok(now) => how = now,
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if how == Watch::Off { continue; }
        let get = *library.get_or_insert_with(|| unsafe { os::symbol(os::system_library(w!("xinput1_4.dll"))?, s!("XInputGetState")) });
        let Some(get) = get else { how = Watch::Off; continue }; // no XInput on this Windows
        let read = |slot| {
            let mut state = XINPUT_STATE::default();
            (unsafe { get(slot, &mut state) } == 0).then_some(state.Gamepad)
        };
        if pads.sample(Instant::now(), read) { used.store(unsafe { GetTickCount64() }, Relaxed); }
    }
}

const STICK_REST: i32 = 7849; // XINPUT_GAMEPAD_LEFT_THUMB_DEADZONE
const TRIGGER_REST: u8 = 30; // XINPUT_GAMEPAD_TRIGGER_THRESHOLD
const STICK_MOVE: i32 = 3000; // more than a resting stick's jitter

#[derive(Default)]
struct Pads { last: [Option<XINPUT_GAMEPAD>; 4], empty_seen: Option<Instant> }

impl Pads {
    fn any(&self) -> bool { self.last.iter().any(Option::is_some) }

    /// Whether a controller was used since the last look; one plugged in since then counts. Empty places are asked
    /// about every other second at most: Windows searches for a device each time.
    fn sample(&mut self, now: Instant, read: impl Fn(u32) -> Option<XINPUT_GAMEPAD>) -> bool {
        let first = self.empty_seen.is_none();
        let empties = self.empty_seen.is_none_or(|t| now.duration_since(t) >= Duration::from_secs(2));
        if empties { self.empty_seen = Some(now); }
        let mut used = false;
        for (slot, last) in self.last.iter_mut().enumerate() {
            if last.is_none() && !empties { continue; }
            let pad = read(slot as u32);
            if let Some(pad) = &pad { used |= !resting(pad) || last.as_ref().map_or(!first, |before| moved(before, pad)); }
            *last = pad;
        }
        used
    }
}

fn sticks(p: &XINPUT_GAMEPAD) -> [i32; 4] { [p.sThumbLX, p.sThumbLY, p.sThumbRX, p.sThumbRY].map(i32::from) }

fn resting(p: &XINPUT_GAMEPAD) -> bool {
    p.wButtons.0 == 0 && p.bLeftTrigger <= TRIGGER_REST && p.bRightTrigger <= TRIGGER_REST && sticks(p).iter().all(|v| v.abs() <= STICK_REST)
}

fn moved(a: &XINPUT_GAMEPAD, b: &XINPUT_GAMEPAD) -> bool {
    a.wButtons != b.wButtons || a.bLeftTrigger.abs_diff(b.bLeftTrigger) > TRIGGER_REST || a.bRightTrigger.abs_diff(b.bRightTrigger) > TRIGGER_REST
        || sticks(a).iter().zip(sticks(b)).any(|(a, b)| (a - b).abs() > STICK_MOVE)
}

#[cfg(test)]
mod tests {
    use windows::Win32::UI::Input::XboxController::XINPUT_GAMEPAD_A;

    use super::*;

    #[test]
    fn controllers() {
        let mut pads = Pads::default();
        let start = Instant::now();
        let at = |s: u64| start + Duration::from_secs(s);
        let rest = XINPUT_GAMEPAD { sThumbLX: 500, ..Default::default() };
        let only = |pad: Option<XINPUT_GAMEPAD>| move |slot| if slot == 1 { pad } else { None };
        assert!(!pads.sample(at(0), only(Some(rest))), "lying there when we first look");
        assert!(!pads.sample(at(1), only(Some(XINPUT_GAMEPAD { sThumbLX: -400, ..rest }))), "jitter");
        assert!(pads.sample(at(2), only(Some(XINPUT_GAMEPAD { sThumbLX: 5000, ..rest }))), "a stick moved");
        assert!(!pads.sample(at(3), only(Some(XINPUT_GAMEPAD { sThumbLX: 5000, ..rest }))));
        assert!(pads.sample(at(4), only(Some(XINPUT_GAMEPAD { wButtons: XINPUT_GAMEPAD_A, ..rest }))), "a button");
        assert!(pads.sample(at(5), only(Some(rest))), "let go again");
        assert!(!pads.sample(at(6), only(None)) && !pads.any(), "unplugged");
        assert!(!pads.sample(at(7), only(Some(rest))), "too soon to look at empty places");
        assert!(pads.sample(at(9), only(Some(rest))), "plugged in");
    }

    #[test]
    fn hands() { assert!(Idle::new().since_input() < Duration::from_secs(60 * 60 * 24 * 49)); }
}
