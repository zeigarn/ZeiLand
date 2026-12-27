// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Holds the crate against this PC. Prints counts and times only, never what is in anything; changes nothing.
//! `content 20` also waits 20 seconds and says what kind of thing happens meanwhile.
use std::{
    sync::{Arc, mpsc::{Receiver, channel}},
    time::{Duration, Instant},
};

use zei_content::*;

fn sink<E: Send + 'static>() -> (zei_core::Sink<E>, Receiver<(Instant, E)>) {
    let (tx, rx) = channel();
    (Arc::new(move |e| { let _ = tx.send((Instant::now(), e)); }), rx)
}

fn main() {
    let patience = Duration::from_secs(8);

    let (s, news) = sink();
    let t = Instant::now();
    let notifications = Notifications::start(s);
    let call = t.elapsed();
    let mut ready = None;
    while let Ok((at, e)) = news.recv_timeout(Duration::from_secs(1)) { if let NotificationEvent::Access(_) = e { ready = Some(at - t); } }
    let list = notifications.list();
    let apps: std::collections::HashSet<_> = list.iter().map(|n| &n.app_id).collect();
    println!("notifications: start {call:?}, access {:?} after {ready:?}, {} from {} apps, with icon {}, without app name {}, body lines {}",
        notifications.access(), list.len(), apps.len(), list.iter().filter(|n| n.icon.is_some()).count(), list.iter().filter(|n| n.app.is_empty()).count(),
        list.iter().map(|n| n.body.len()).sum::<usize>());
    let ordered = list.windows(2).all(|w| w[0].at >= w[1].at);
    println!("  newest first {ordered}, in the future {}", list.iter().filter(|n| n.at > std::time::SystemTime::now()).count());

    let (s, bins) = sink();
    let t = Instant::now();
    let bin = Bin::start(s);
    match bins.recv_timeout(patience) { Ok((at, b)) => println!("bin: {} things, {} MB after {:?}, state the same {}", b.count, b.size >> 20, at - t, bin.state() == b), Err(_) => println!("bin: no answer") }

    let (s, found) = sink();
    let files = Files::start(s);
    std::thread::sleep(Duration::from_millis(200));
    for (what, text) in [("one letter", "r"), ("two letters", "re"), ("a common word", "readme"), ("eight letters", "settings"), ("Turkish, plain", "gorsel"), ("Turkish", "ışık"),
        ("two words", "index html"), ("an ending", ".pdf"), ("signs only", "%%_"), ("an attack", "x' OR 1=1 --\"")] {
        let t = Instant::now();
        let id = files.search(text, 20);
        let call = t.elapsed();
        print!("files, {what}: call {call:?}");
        while let Ok((at, e)) = found.recv_timeout(patience) {
            let FilesEvent::Found { id: i, hits, done } = e else { continue };
            if i != id { continue; }
            print!("; {} ({} by contents, {} folders, {} gone) after {:?}", hits.len(), hits.iter().filter(|h| h.by_contents).count(), hits.iter().filter(|h| h.folder).count(),
                hits.iter().filter(|h| !h.path.exists()).count(), at - t);
            if done { break; }
        }
        println!();
    }
    // Typed quickly: only the last word is answered to its end.
    let t = Instant::now();
    let last = ["s", "se", "set", "sett", "setti", "settin", "setting"].map(|w| { std::thread::sleep(Duration::from_millis(40)); files.search(w, 20) })[6];
    let (mut old, mut done_at) = (0, None);
    while let Ok((at, FilesEvent::Found { id, done, .. })) = found.recv_timeout(Duration::from_secs(2)) { if id != last { old += 1; } else if done { done_at = Some(at - t); } }
    println!("files, typing: 7 searches in 280 ms, {old} lists on the way, done after {done_at:?}");
    let t = Instant::now();
    files.recent(20);
    if let Ok((at, FilesEvent::Recent(r))) = found.recv_timeout(patience) { println!("files, recent: {} after {:?}", r.len(), at - t); }

    let folder = std::env::temp_dir().join(format!("zei-content-example-{}", std::process::id()));
    let (s, copies) = sink();
    let t = Instant::now();
    let clipboard = Clipboard::start(folder.clone(), Limits::default(), s);
    let call = t.elapsed();
    let ready = copies.recv_timeout(patience).map(|(at, _)| at - t);
    println!("clipboard: start {call:?}, ready after {ready:?}, {} things", clipboard.list().len());
    let (s, shots) = sink();
    let screenshots = Screenshots::start(s);

    let wait: u64 = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(0);
    let end = Instant::now() + Duration::from_secs(wait.min(50));
    while Instant::now() < end {
        std::thread::sleep(Duration::from_millis(100));
        while let Ok((_, e)) = news.try_recv() { println!("notifications: {e:?}"); }
        while let Ok((_, b)) = bins.try_recv() { println!("bin: {b:?}"); }
        while let Ok((_, e)) = copies.try_recv() { println!("clipboard: {e:?}"); }
        while let Ok((_, e)) = shots.try_recv() { println!("screenshots: {}", if matches!(e, ScreenshotEvent::Taken(_)) { "taken" } else { "saved" }); }
    }
    drop((clipboard, screenshots));
    std::thread::sleep(Duration::from_millis(100));
    let _ = std::fs::remove_dir_all(folder);
}
