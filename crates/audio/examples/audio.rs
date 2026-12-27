// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Prints what the crate sees, then what happens for some seconds (10, or the first argument). Changes nothing.

use std::{
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

use zei_audio::{Audio, AudioEvent, LevelMeter};

fn main() {
    let seconds = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(10.0);
    let (tx, events) = mpsc::channel();
    let began = Instant::now();
    let audio = Audio::start(Arc::new(move |e| { let _ = tx.send((began.elapsed(), e)); }));
    println!("start took {:?}", began.elapsed());
    match events.recv_timeout(Duration::from_secs(5)) {
        Ok((at, AudioEvent::Ready)) => println!("ready after {at:?}"),
        other => println!("no Ready: {other:?}"),
    }
    print(&audio);

    audio.meter_on();
    let (mut meter, mut peaks, mut loudest) = (LevelMeter::new([0.4, 0.8, 0.6, 0.3]), [0f32; 2], 0f32);
    meter.start();
    let (mut last, mut shown) = (Instant::now(), 0);
    while began.elapsed().as_secs_f32() < seconds {
        while let Ok((at, event)) = events.try_recv() {
            println!("{:7.3}  {event:?}", at.as_secs_f32());
            if matches!(event, AudioEvent::Media) { players(&audio); }
        }
        std::thread::sleep(Duration::from_millis(16));
        audio.peaks(&mut peaks);
        loudest = loudest.max(peaks[0]).max(peaks[1]);
        meter.step(last.elapsed().as_secs_f32(), peaks);
        last = Instant::now();
        if began.elapsed().as_secs() > shown {
            shown += 1;
            println!("{:7.3}  peaks {:.3} {:.3}  bars {:.2?}", began.elapsed().as_secs_f32(), peaks[0], peaks[1], meter.bars);
        }
    }
    audio.meter_off();
    println!("loudest {loudest:.3}\n");
    print(&audio);
    let end = Instant::now();
    drop(audio);
    println!("stop took {:?}", end.elapsed());
}

fn print(audio: &Audio) {
    println!("volume      {:?}\nmicrophone  {:?}\nprivacy     {:?}", audio.volume(), audio.microphone(), audio.privacy());
    for (what, list) in [("output", audio.outputs()), ("input", audio.inputs())] {
        for d in list.iter() {
            println!("{what:<7} {} {:<44} {:<28} headphones {:<5} bluetooth {:<5} battery {:?}", if d.default { "*" } else { " " }, d.name, d.description, d.headphones, d.bluetooth, d.battery);
        }
    }
    for a in audio.mixer().iter() {
        println!("mixer   {} {:<44} {:>4.0}% muted {:<5} system {:<5} app id {:?}\n          {}", if a.playing { "*" } else { " " }, a.name, a.level * 100.0, a.muted, a.system, a.app_id, a.id);
    }
    players(audio);
}

fn players(audio: &Audio) {
    let shown = audio.player().map(|p| p.id);
    for p in audio.players().iter() {
        println!(
            "player  {} #{} {:?}: {:?} by {:?} on {:?}, cover {:?} (#{}), playing {}, seek {} next {} previous {}, at {:?}",
            if Some(p.id) == shown { "*" } else { " " }, p.id, p.app, p.title, p.artist, p.album, p.cover.as_ref().map(|c| c.len()), p.cover_generation,
            p.playing, p.can_seek, p.can_next, p.can_previous, p.position(),
        );
    }
}
