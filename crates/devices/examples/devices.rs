// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! What every module sees, for a few seconds: cargo run -p zei-devices --example devices -- [seconds] [module...]
//! Only looks: nothing is switched, connected or ejected. The names of Wi-Fi networks are left out. Two words do a
//! little more: "watch" asks a Corsair headset every second, "same" sets each monitor to the brightness it has, "step" to three percent beside it
//! and back. "flip" turns Wi-Fi and Bluetooth off and on again, those with a connection excepted.
use std::{
    fmt::Debug,
    sync::{Arc, LazyLock, OnceLock},
    time::{Duration, Instant},
};

use windows::{
    Win32::{Foundation::*, System::{LibraryLoader::GetModuleHandleW, Threading::{GetCurrentProcess, GetProcessTimes}}, UI::WindowsAndMessaging::*},
    core::{Result, w},
};
use zei_core::Sink;
use zei_devices::*;

static START: LazyLock<Instant> = LazyLock::new(Instant::now);

fn say(name: &str, what: impl Debug) { println!("{:6.2} {name}: {what:?}", START.elapsed().as_secs_f32()); }
fn sink<E: Debug + 'static>(name: &'static str) -> Sink<E> { Arc::new(move |e| say(name, e)) }

/// The modules that want the messages of the program's hidden window.
static FORWARD: OnceLock<(Option<Drives>, Option<LockKeys>, Option<Brightness>)> = OnceLock::new();

unsafe extern "system" fn procedure(window: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if let Some((drives, keys, brightness)) = FORWARD.get() {
        if let Some(m) = drives { m.message(msg, wparam.0, lparam.0); }
        if let Some(m) = keys { m.message(msg, wparam.0, lparam.0); }
        if let Some(m) = brightness { m.message(msg, wparam.0, lparam.0); }
    }
    unsafe { DefWindowProcW(window, msg, wparam, lparam) }
}

fn main() -> Result<()> {
    LazyLock::force(&START);
    let mut args = std::env::args().skip(1).peekable();
    let seconds: u64 = args.next_if(|a| a.parse::<u64>().is_ok()).map_or(8, |a| a.parse().unwrap());
    let words: Vec<String> = args.collect();
    let said = |word: &str| words.iter().any(|w| w == word);
    let wants = |name: &str| words.iter().all(|w| w == "watch" || ["same", "step", "flip"].contains(&w.as_str())) || said(name);

    let wireless = wants("wireless").then(|| Wireless::start(sink("wireless")));
    if let Some(w) = &wireless { w.watch_connections(said("watch")); w.enable(true); }
    let _downloads = wants("downloads").then(|| Downloads::start(sink("downloads")));
    let bluetooth = wants("bluetooth").then(|| Bluetooth::start(sink("bluetooth")));
    let wifi = wants("wifi").then(|| Wifi::start(Arc::new(|e| match e {
        wifi::Event::Joined(_) => say("wifi", "Joined"),
        wifi::Event::Failed(_, why) => say("wifi", why),
        e => say("wifi", e),
    })));
    let _ = FORWARD.set((
        wants("drives").then(|| Drives::start(sink("drives"))),
        wants("lock_keys").then(|| LockKeys::start(sink("lock keys"))),
        wants("brightness").then(|| Brightness::start(sink("brightness"))),
    ));
    let (drives, keys, brightness) = FORWARD.get().unwrap();
    say("started", "all, without waiting");

    unsafe {
        let class = WNDCLASSW { lpfnWndProc: Some(procedure), hInstance: GetModuleHandleW(None)?.into(), lpszClassName: w!("zei-devices"), ..Default::default() };
        RegisterClassW(&class);
        let window = CreateWindowExW(WS_EX_TOOLWINDOW, class.lpszClassName, w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(class.hInstance), None)?;
        if let Some(k) = keys { say("lock keys attached", k.attach(window.0 as isize)); }
        if let Some(w) = &wifi { w.scan(); }
        let (mut msg, mut same, mut step, mut flip) = (MSG::default(), said("same"), said("step"), said("flip"));
        while START.elapsed() < Duration::from_secs(seconds) {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() { DispatchMessageW(&msg); }
            if let Some(b) = brightness && same && START.elapsed() > Duration::from_secs(3) {
                same = false;
                for m in b.list() { for _ in 0..50 { b.set(&m.id, m.percent); } say("set to what it was, 50 times", m.percent); }
                b.refresh();
            }
            if flip && START.elapsed() > Duration::from_secs(4) {
                flip = false;
                let wait = || std::thread::sleep(Duration::from_millis(2500));
                if let Some(w) = &wifi && w.state().current.is_none() {
                    for on in [false, true] { w.set_power(on); wait(); say("Wi-Fi asked, and what it is", (on, w.state().power)); }
                }
                if let Some(b) = &bluetooth && !b.state().devices.iter().any(|d| d.connected) {
                    for on in [false, true] { b.set_power(on); wait(); say("Bluetooth asked, and what it is", (on, b.state().power)); }
                }
            }
            if let Some(b) = brightness && step && START.elapsed() > Duration::from_secs(4) {
                step = false;
                for was in b.list() {
                    let other = if was.percent > 50 { was.percent - 3 } else { was.percent + 3 };
                    for percent in [other, was.percent] {
                        b.set(&was.id, percent);
                        std::thread::sleep(Duration::from_millis(1200));
                        b.refresh();
                        std::thread::sleep(Duration::from_millis(1200));
                        say("asked, and what the monitor says", (percent, b.list().iter().find(|m| m.id == was.id).map(|m| m.percent)));
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    let (mut at, mut kernel, mut user) = <(FILETIME, FILETIME, FILETIME)>::default();
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut at, &mut FILETIME::default(), &mut kernel, &mut user)? };
    println!("\nafter {seconds} s, {} ms of processor time", (kernel.dwLowDateTime + user.dwLowDateTime) / 10_000);
    if let Some(w) = &wireless { println!("wireless, settled {}:", w.settled()); for d in w.devices() { println!("  {d:?}"); } }
    if let Some(d) = drives { println!("drives: {:?}", d.list()); }
    println!("downloads folder known: {}", downloads::folder().is_some_and(|f| f.is_dir()));
    if let Some(b) = &bluetooth { let s = b.state(); println!("bluetooth {:?}:", s.power); for d in s.devices { println!("  {d:?}"); } }
    if let Some(b) = brightness { println!("brightness:"); for m in b.list() { println!("  {:?} internal {} {}%", m.name, m.internal, m.percent); } }
    if let Some(w) = &wifi {
        let s = w.state();
        println!("wifi {:?}, {:?}, access {:?}, scanning {}, on a network: {:?}", s.adapter, s.power, s.access, s.scanning, s.current.map(|c| c.signal));
        println!("  {} networks: {:?}", s.networks.len(), s.networks.iter().map(|n| (n.signal, n.lock, n.known, n.connected)).collect::<Vec<_>>());
        println!("wired {:?}", s.wired);
    }
    if let Some(k) = keys { k.attach(0); }
    Ok(())
}
