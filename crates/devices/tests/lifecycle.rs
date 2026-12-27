// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Every module started and dropped at awkward moments, against whatever this PC has. Only looks.
use std::{
    sync::{Arc, atomic::{AtomicU32, Ordering::SeqCst}},
    time::{Duration, Instant},
};

use zei_core::Sink;
use zei_devices::*;

fn count<E: 'static>(n: &Arc<AtomicU32>) -> Sink<E> { let n = n.clone(); Arc::new(move |_| { n.fetch_add(1, SeqCst); }) }

#[test]
fn started_and_dropped() {
    let n = Arc::new(AtomicU32::new(0));
    for pause in [0, 5, 60, 400, 0, 1500] {
        let begun = Instant::now();
        let all = (Drives::start(count(&n)), Downloads::start(count(&n)), LockKeys::start(count(&n)), Bluetooth::start(count(&n)), Wifi::start(count(&n)), Brightness::start(count(&n)));
        let wireless = Wireless::start(count(&n));
        wireless.enable(true);
        wireless.enable(false);
        wireless.enable(true);
        // Nothing keeps the caller waiting, not even right after the start.
        let _ = (all.0.list(), all.3.state(), all.4.state(), all.5.list(), wireless.devices(), wireless.settled());
        all.0.refresh();
        all.5.refresh();
        all.5.set("no such monitor", 50);
        wireless.refresh_if_stale();
        assert!(begun.elapsed() < Duration::from_millis(100), "kept waiting for {:?}", begun.elapsed());
        std::thread::sleep(Duration::from_millis(pause));
        let dropping = Instant::now();
        drop((all, wireless));
        assert!(dropping.elapsed() < Duration::from_millis(100), "kept waiting for {:?}", dropping.elapsed());
    }
    std::thread::sleep(Duration::from_millis(2500));
    let quiet = n.load(SeqCst);
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(n.load(SeqCst), quiet, "news from a module that was dropped");
}

#[test]
fn a_wrong_answer_for_every_wrong_request() {
    // Refused before anything is asked of a device or a network.
    let (tx, rx) = std::sync::mpsc::channel();
    let drives = Drives::start(Arc::new(move |e| { let _ = tx.send(format!("{e:?}")); }));
    let nothing = ('D'..='Z').map(|c| format!("{c}:\\")).find(|root| !std::path::Path::new(root).exists()).unwrap();
    drives.eject(&nothing);
    assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), format!("{:?}", drives::Event::Ejected(nothing, drives::Ejected::Failed)));

    let (tx, rx) = std::sync::mpsc::channel();
    let bluetooth = Bluetooth::start(Arc::new(move |e| if let bluetooth::Event::Failed(id) = e { let _ = tx.send(id); }));
    bluetooth.connect("{00000000-0000-0000-0000-000000000000}");
    assert_eq!(rx.recv_timeout(Duration::from_secs(20)).unwrap(), "{00000000-0000-0000-0000-000000000000}");
}
