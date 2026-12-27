// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Presses the sound switches of Windows, looks whether Windows took them, and puts each back. The microphone is left
//! alone during a call:
//!   cargo run -p zei-audio --example presses
use std::{sync::{Arc, mpsc}, thread::sleep, time::Duration};
use zei_audio::{Audio, AudioEvent};

fn main() {
    let (tx, events) = mpsc::channel();
    let audio = Audio::start(Arc::new(move |e| { let _ = tx.send(e); }));
    if !matches!(events.recv_timeout(Duration::from_secs(5)), Ok(AudioEvent::Ready)) { return println!("no answer from the sound service"); }
    let rest = || sleep(Duration::from_millis(400));

    let was = audio.volume();
    println!("sound: {was:?}");
    let other = if was.level > 0.5 { was.level - 0.02 } else { was.level + 0.02 };
    audio.set_volume(other); rest();
    println!("  asked {other:.2}, now {:?}", audio.volume());
    audio.set_volume(was.level); rest();
    println!("  at the end {:?}", audio.volume());

    let outputs = audio.outputs();
    println!("{} outputs, {} inputs", outputs.len(), audio.inputs().len());
    if let Some(d) = outputs.iter().find(|d| d.default) { audio.set_default(&d.id); rest(); println!("  the same output again: {}", audio.outputs().iter().any(|o| o.id == d.id && o.default)); }

    audio.watch_privacy(true); sleep(Duration::from_secs(1));
    let (was, privacy) = (audio.microphone(), audio.privacy());
    println!("microphone: {was:?}, a call: {}", privacy.call.is_some());
    if privacy.call.is_none() {
        audio.toggle_microphone(); rest();
        println!("  now {:?}", audio.microphone());
        audio.toggle_microphone(); rest();
        println!("  at the end {:?}", audio.microphone());
    }
}
