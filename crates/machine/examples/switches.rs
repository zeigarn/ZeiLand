// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Presses the switches of Windows itself, one after the other, looks whether Windows took them, and puts each back:
//!   cargo run -p zei-machine --example switches [night] [quiet] [dark] [power]
use std::{sync::mpsc, thread::sleep, time::Duration};
use zei_machine::{appearance::{do_not_disturb, look, night_light, set_dark, set_do_not_disturb, set_night_light}, power::{self, Mode}};

fn main() {
    let wanted: Vec<String> = std::env::args().skip(1).collect();
    let on = |name: &str| wanted.is_empty() || wanted.iter().any(|w| w == name);
    let heard = |f: &dyn Fn(Box<dyn FnOnce(bool) + Send>)| { let (tell, told) = mpsc::channel(); f(Box::new(move |ok| { let _ = tell.send(ok); })); told.recv_timeout(Duration::from_secs(5)) };
    if on("night") {
        let was = night_light();
        println!("night light: {was:?}");
        if let Some(was) = was {
            println!("  switched: {:?}", heard(&|done| set_night_light(!was, done)));
            sleep(Duration::from_secs(4));
            println!("  now {:?}; back: {:?}", night_light(), heard(&|done| set_night_light(was, done)));
            sleep(Duration::from_secs(1));
            println!("  at the end {:?}", night_light());
        }
    }
    if on("quiet") {
        let was = do_not_disturb();
        println!("do not disturb: {was:?}");
        if let Some(was) = was {
            println!("  switched: {:?}", heard(&|done| set_do_not_disturb(!was, done)));
            sleep(Duration::from_secs(1));
            println!("  now {:?}; back: {:?}", do_not_disturb(), heard(&|done| set_do_not_disturb(was, done)));
            sleep(Duration::from_secs(1));
            println!("  at the end {:?}", do_not_disturb());
        }
    }
    if on("dark") {
        let was = look().dark;
        println!("dark: {was}");
        set_dark(!was);
        sleep(Duration::from_secs(3));
        println!("  now {}", look().dark);
        set_dark(was);
        sleep(Duration::from_secs(2));
        println!("  at the end {}", look().dark);
    }
    if on("power") {
        let was = power::mode();
        println!("power mode: {was:?}");
        if let Some(was) = was {
            for mode in [Mode::Efficiency, Mode::Balanced, Mode::Performance, was] {
                let taken = power::set_mode(mode).is_ok();
                sleep(Duration::from_millis(500));
                println!("  asked {mode:?}: {taken}, now {:?}", power::mode());
            }
        }
    }
}
