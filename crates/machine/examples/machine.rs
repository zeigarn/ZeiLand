// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Prints what every module reads on this PC. It only looks: no setting is changed, no program closed, nothing
//! downloaded, and ZEI's pipe is left to the ZeiLand that is running.
//!   cargo run -p zei-machine --example machine [seconds of watching]
use std::{
    sync::{Arc, Mutex},
    thread::sleep,
    time::{Duration, Instant},
};

use zei_core::Sink;
use zei_machine::{appearance, autostart, cpu_temp, elevation, http, idle, power, processes, stats, update};

fn sink<E: std::fmt::Debug + Send + 'static>(name: &'static str) -> Sink<E> {
    let start = Instant::now();
    Arc::new(move |e: E| println!("  {:5.2}s {name}: {e:?}", start.elapsed().as_secs_f32()))
}

/// How long a call the UI thread may make really takes.
fn timed<T>(what: &str, f: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let value = f();
    println!("  ({what}: {:.3} ms)", start.elapsed().as_secs_f64() * 1e3);
    value
}

fn main() {
    let watch = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(5);
    println!("elevation: {}", timed("is_elevated", elevation::is_elevated));
    println!("cpu_temp: driver {}, in the way: {:?}", cpu_temp::driver_installed(), timed("obstacle", cpu_temp::obstacle));

    println!("power: {:?}", timed("status", power::status));
    println!("  mode {:?}", timed("mode", power::mode));
    for action in [power::Action::Sleep, power::Action::Hibernate] { println!("  {action:?} available: {}", timed("available", || power::available(action))); }

    println!("appearance: {:?}", timed("look", appearance::look));
    println!("  night light {:?}", timed("night_light", appearance::night_light));
    println!("  do not disturb {:?}", timed("do_not_disturb, blocks", appearance::do_not_disturb));

    println!("autostart: {}", timed("is_enabled, blocks", autostart::is_enabled));

    let build = update::Build { version: "0.0.1".into(), commit: None, skip: None };
    println!("update: {:?}", timed("find, blocks", || update::find(&build)));
    // A version nothing is newer than, so that this ends at "up to date" and never downloads.
    let host = update::Host { quiet: Box::new(|| false), before_exit: Box::new(|| unreachable!()) };
    let updater = update::Updater::new(update::Build { version: "999.0.0".into(), commit: None, skip: None }, false, host, sink("updater"));
    updater.check(false);
    sleep(Duration::from_secs(2));
    let weather = "https://api.open-meteo.com/v1/forecast?latitude=41&longitude=29&current=temperature_2m";
    println!("http: {:?}", timed("get, blocks", || http::get(&http::Request::new(weather))).map(|b| String::from_utf8_lossy(&b).into_owned()));
    let small = http::Request { limit: 1000, ..http::Request::new(update::RELEASES_PAGE) };
    println!("  too long: {:?}", http::get(&small).err());
    println!("  not there: {:?}", http::get(&http::Request::new("https://api.github.com/no-such-thing")).err());

    println!("watching for {watch} s");
    let look = timed("Watcher::new", || appearance::Watcher::new(sink("appearance")));
    let sampler = timed("Sampler::new", || stats::Sampler::new(stats::Parts::ALL, sink("stats")));
    timed("begin", || sampler.begin());
    let rows = Arc::new(Mutex::new(Vec::new()));
    let into = rows.clone();
    let monitor = processes::Monitor::new(Arc::new(move |e| into.lock().unwrap().push(e)));
    timed("begin", || monitor.begin(8));
    let idle = idle::Idle::new();
    idle.watch(idle::Watch::Closely);
    sleep(Duration::from_secs(watch));
    println!("idle: {:?}", timed("since_input", || idle.since_input()));
    timed("end", || sampler.end());
    monitor.end();
    let rows = rows.lock().unwrap();
    println!("processes: {} lists, the last:", rows.len());
    if let Some(processes::Event::List { apps, memory }) = rows.last() {
        for a in apps {
            println!("  {:28} x{:<3} {:6} MB {:5.1}% window {:5} {}", a.title, a.members.len(), a.memory >> 20, a.cpu * 100.0, a.has_window,
                a.path.as_ref().map_or("?".into(), |p| p.display().to_string()));
        }
        println!("  memory {:.1} GB, {:.0}%", memory.used_gb(), memory.share() * 100.0);
    }
    drop(look);
    sleep(Duration::from_millis(1500));
    println!("done; nothing should have been reported after the end");
}
