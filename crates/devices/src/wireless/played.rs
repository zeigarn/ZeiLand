// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The receivers' conversations, with a named pipe in the receiver's place: it is opened, read and written the same
//! way as a HID collection.
use std::{
    fs::File,
    os::windows::io::FromRawHandle,
    sync::{Arc, Mutex, atomic::{AtomicU32, Ordering::SeqCst}, mpsc::{Receiver, Sender, TryRecvError, channel}},
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::WAIT_OBJECT_0,
        Storage::FileSystem::{FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX},
        System::{Pipes::*, Threading::WaitForSingleObject},
    },
    core::HSTRING,
};

use super::{link::{self, Order}, *};
use crate::hid::Channel;

/// The far end of one collection.
struct Played { path: String, pipe: File, length: usize }

impl Played {
    fn new(length: usize) -> Played {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let path = format!(r"\\.\pipe\zei-devices-{}-{}", std::process::id(), NEXT.fetch_add(1, SeqCst));
        let pipe = unsafe { CreateNamedPipeW(&HSTRING::from(&path), PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE, 1, 4096, 4096, 0, None) };
        assert!(!pipe.is_invalid());
        Played { path, pipe: unsafe { File::from_raw_handle(pipe.0) }, length }
    }

    /// Waits until the near end is open; before that there is nobody to read from.
    fn open(self) -> Channel {
        for _ in 0..1000 {
            if let Some(channel) = Channel::on(self.pipe.try_clone().unwrap(), self.length, self.length) { return channel; }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("nobody opened the pipe");
    }
}

fn hid(vendor: u16, page: u16, usage: u16, length: usize, name: &str, path: &str) -> Interface {
    Interface { path: path.into(), vendor, product: 0xC54D, page, usage, input: length, output: length, output_id: 2, name: name.into(), ..Default::default() }
}

struct Game { mail: Arc<Mail<Order>>, events: Receiver<Device>, from: Instant }

impl Game {
    /// Runs the receiver on its thread, as the manager does.
    fn begin(interfaces: Vec<Interface>, orders: Vec<Order>) -> Game {
        let (tx, events): (Sender<Device>, _) = channel();
        let shared = Arc::new(Shared { state: Mutex::default(), sink: Arc::new(move |e| if let Event::Device { device, .. } = e { let _ = tx.send(device); }) });
        let mail = Arc::new(Mail::new());
        for order in orders { mail.send(order); }
        let reporter = Reporter { shared, owner: Owner { key: "played".into(), usb: "".into() }, closed: Arc::default() };
        let m = mail.clone();
        std::thread::spawn(move || { let mut p = protocol(&interfaces, m, reporter).expect("not opened"); link::run(&mut *p, || {}) });
        Game { mail, events, from: Instant::now() }
    }

    fn next(&self) -> (Option<u8>, bool, bool, String) {
        let d = self.events.recv_timeout(Duration::from_secs(8)).expect("no news");
        println!("{:.2} {d:?}", self.from.elapsed().as_secs_f32());
        (d.battery, d.connected, d.charging, d.name)
    }
}

impl Drop for Game { fn drop(&mut self) { self.mail.send(Order::Close); } }

/// Answers what comes on the first pipe with `reply`, and says what `said` tells it to, until that is hung up.
fn play(long: Played, short: Option<Played>, reply: impl Fn(&[u8]) -> Vec<(usize, Vec<u8>)> + Send + 'static) -> Sender<(usize, Vec<u8>)> {
    let (say, said) = channel::<(usize, Vec<u8>)>();
    std::thread::spawn(move || {
        let (mut long, short) = (long.open(), short.map(Played::open));
        loop {
            let mut reports = match said.try_recv() {
                Ok(report) => vec![report],
                Err(TryRecvError::Disconnected) => return,
                Err(TryRecvError::Empty) => vec![],
            };
            if unsafe { WaitForSingleObject(long.ready.raw(), 5) } == WAIT_OBJECT_0 {
                let Some(request) = long.take() else { return };
                reports.extend(reply(&request));
            }
            for (to, report) in reports { if let (1, Some(short)) = (to, &short) { short.write(&report) } else { long.write(&report) }; }
        }
    });
    say
}

#[test]
fn a_mouse_on_a_lightspeed_receiver() {
    let (long, short) = (Played::new(20), Played::new(7));
    let interfaces = vec![hid(LOGITECH, 0xFF00, 2, 20, "USB Receiver", &long.path), hid(LOGITECH, 0xFF00, 1, 7, "USB Receiver", &short.path)];
    let say = play(long, Some(short), |r| {
        let (index, feature, call) = (r[1], r[2], r[3]);
        let answer = |data: &[u8]| { let mut a = vec![0x11, index, feature, call]; a.extend(data); vec![(0, a)] };
        if index != 1 { return vec![(1, vec![0x10, index, 0x8F, feature, call, 8, 0])]; }
        match (feature, call >> 4) {
            (0, 0) => answer(&[match [r[4], r[5]] { [0, 5] => 3, [0x10, 4] => 6, _ => 0 }]),
            (3, 0) => answer(&[19]),
            (3, 1) => answer(&b"PRO X SUPERLIGHT 2\0"[r[4] as usize..(r[4] as usize + 16).min(19)]),
            (3, 2) => answer(&[3]),
            // Another program's answer comes first.
            (6, 1) => [vec![(0, vec![0x11, 1, 6, 0x1A, 11, 8, 0])], answer(&[84, 8, 0])].concat(),
            _ => vec![(0, vec![0x11, index, 0xFF, feature, call, 7])],
        }
    });
    let game = Game::begin(interfaces, vec![]);
    let name = "PRO X SUPERLIGHT 2".to_string();
    assert_eq!(game.next(), (Some(84), true, false, name.clone()));
    say.send((0, vec![0x11, 1, 6, 0, 85, 8, 1])).unwrap(); // the cable plugged in
    assert_eq!(game.next(), (Some(85), true, true, name.clone()));
    say.send((1, vec![0x10, 1, 0x41, 0x0C, 0x42, 0, 0])).unwrap();
    assert_eq!(game.next(), (Some(85), false, false, name.clone()));
    say.send((1, vec![0x10, 1, 0x41, 0x0C, 0x02, 0, 0])).unwrap();
    let off = Instant::now();
    assert_eq!(game.next(), (Some(84), true, false, name));
    assert!(off.elapsed() >= Duration::from_millis(1400), "asked before it settled");
}

#[test]
fn a_corsair_headset_that_is_switched_off() {
    let (commands, on) = (Played::new(64), Arc::new(AtomicU32::new(1)));
    let interfaces = vec![hid(CORSAIR, 0xFF42, 1, 64, "VOID WIRELESS v2 Gaming Receiver", &commands.path)];
    let o = on.clone();
    let _say = play(commands, None, move |r| {
        assert_eq!(r[..3], [2, 9, 2]);
        if o.load(SeqCst) == 0 { return vec![]; }
        let [low, high] = (if r[3] == 0x0F { 846u16 } else { 1 }).to_le_bytes();
        vec![(0, vec![1, 0, 2, 0, low, high, 0])]
    });
    let game = Game::begin(interfaces, vec![Order::Watch(true)]);
    let name = "VOID WIRELESS v2".to_string();
    assert_eq!(game.next(), (Some(85), true, true, name.clone()));
    on.store(0, SeqCst);
    assert_eq!(game.next(), (Some(85), false, false, name.clone()));
    on.store(1, SeqCst);
    assert_eq!(game.next(), (Some(85), true, true, name));
}

#[test]
fn a_corsair_headset_two_programs_ask() {
    let commands = Played::new(64);
    let interfaces = vec![hid(CORSAIR, 0xFF42, 1, 64, "HS80 Receiver", &commands.path)];
    let asked = Arc::new(Mutex::new(Vec::new()));
    let a = asked.clone();
    let level = |v: u16| { let [l, h] = v.to_le_bytes(); vec![1, 0, 2, 0, l, h, 0] };
    let say = play(commands, None, move |r| {
        a.lock().unwrap().push((r[3], Instant::now()));
        vec![(0, level(if r[3] == 0x0F { 500 } else { 2 }))]
    });
    let game = Game::begin(interfaces, vec![]);
    std::thread::sleep(Duration::from_millis(400));
    say.send((0, level(500))).unwrap(); // the answer to somebody else's question
    let heard = Instant::now();
    assert_eq!(game.next(), (Some(50), true, false, "HS80".into()));
    let asked = asked.lock().unwrap();
    assert_eq!(asked.iter().map(|q| q.0).collect::<Vec<_>>(), [0x0F, 0x10]);
    assert!(asked[1].1 >= heard, "asked in the middle of the other's question");
}

#[test]
fn a_sonix_keyboard() {
    let pipe = Played::new(33);
    let interfaces = vec![Interface { output_id: 0, ..hid(SONIX, 0xFF60, 0x61, 33, "2.4G Dongle", &pipe.path) }];
    let _say = play(pipe, None, |r| { assert_eq!((r[1], r[2], r[32]), (0x20, 1, 0x21)); vec![(0, vec![0, 0x20, 1, 0, 73, 0])] });
    let game = Game::begin(interfaces, vec![]);
    assert_eq!(game.next(), (Some(73), true, false, String::new()));
}
