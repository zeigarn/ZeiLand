// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! One receiver's thread: it waits on the receiver's collections and on its orders at once, and asks one question
//! at a time.
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use windows::Win32::{Foundation::WAIT_OBJECT_0, System::Threading::WaitForMultipleObjects};

use crate::{
    hid::{Channel, Interface},
    sys::{Mail, until},
};

pub enum Order { Refresh, Watch(bool), Close }

pub enum Next {
    /// A report, and from which of the channels.
    Report(usize, Vec<u8>),
    /// An order came (see the link's fields).
    Order,
    /// The time to wait is over.
    Due,
    /// Closing, or the device is gone.
    Over,
}

pub struct Link {
    mail: Arc<Mail<Order>>,
    channels: Vec<Channel>,
    closing: bool,
    refresh: bool,
    /// Switched on / off is announced: a receiver that doesn't say it by itself is to be asked every second.
    pub watch: bool,
}

impl Link {
    /// The first interface is the one that is asked; the others are only listened to.
    pub fn open(mail: Arc<Mail<Order>>, interfaces: &[Option<&Interface>]) -> Option<Link> {
        let mut channels = Vec::new();
        for (i, hid) in interfaces.iter().enumerate() {
            match hid.and_then(Channel::open) {
                Some(channel) => channels.push(channel),
                None if i == 0 => return None,
                None => {}
            }
        }
        Some(Link { mail, channels, closing: false, refresh: false, watch: false })
    }

    pub fn over(&self) -> bool { self.closing || !self.channels[0].live }

    fn next(&mut self, due: Option<Instant>) -> Next {
        loop {
            let mut ordered = false;
            while let Some(order) = self.mail.take() {
                ordered = true;
                match order {
                    Order::Refresh => self.refresh = true,
                    Order::Watch(on) => self.watch = on,
                    Order::Close => self.closing = true,
                }
            }
            if self.over() { return Next::Over; }
            if ordered { return Next::Order; }
            let mut handles = vec![self.mail.signal.raw()];
            let live: Vec<usize> = (0..self.channels.len()).filter(|&i| self.channels[i].live).collect();
            handles.extend(live.iter().map(|&i| self.channels[i].ready.raw()));
            // Rounded up, or the last part of a millisecond would be spent spinning.
            let wait = until(due).as_micros().div_ceil(1000) as u32;
            let woke = unsafe { WaitForMultipleObjects(&handles, false, wait) }.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
            match woke {
                0 => {}
                n if n <= live.len() => if let Some(report) = self.channels[live[n - 1]].take() { return Next::Report(live[n - 1], report); },
                _ => if due.is_some_and(|t| Instant::now() >= t) { return Next::Due; },
            }
        }
    }
}

/// A brand's way of talking. Only questions are sent: nothing on the device is ever changed.
pub trait Protocol {
    fn link(&mut self) -> &mut Link;
    /// Asks for the batteries again.
    fn refresh(&mut self);
    /// The first look at what's on the receiver.
    fn start(&mut self) { self.refresh(); }
    /// Something the device said by itself. Must not ask anything (a question may be waiting for its answer): it
    /// sets `due` for that.
    fn heard(&mut self, _channel: usize, _report: &[u8]) {}
    /// When `ring` is to be called.
    fn due(&mut self) -> Option<Instant> { None }
    fn ring(&mut self) {}

    /// Sends a report and waits for its answer. `verdict` says true for the answer, false for an error answer to it,
    /// None for anything else (which is then something the device said by itself).
    fn ask(&mut self, request: &[u8], wait: Duration, verdict: &dyn Fn(usize, &[u8]) -> Option<bool>) -> Option<Vec<u8>> {
        if self.link().over() || !self.link().channels[0].write(request) { return None; }
        let due = Instant::now() + wait;
        loop {
            match self.link().next(Some(due)) {
                Next::Report(channel, report) => match verdict(channel, &report) {
                    Some(true) => return Some(report),
                    Some(false) => return None,
                    None => self.heard(channel, &report),
                },
                Next::Order => {}
                Next::Due | Next::Over => return None,
            }
        }
    }

    /// Listens for a while without asking anything.
    fn listen(&mut self, wait: Duration, enough: &dyn Fn(&Self) -> bool) where Self: Sized {
        let due = Instant::now() + wait;
        while !enough(self) {
            match self.link().next(Some(due)) {
                Next::Report(channel, report) => self.heard(channel, &report),
                Next::Order => {}
                Next::Due | Next::Over => return,
            }
        }
    }
}

/// Until the receiver is closed or gone; `started` once the first look is over. True if the device went away by itself.
pub fn run(p: &mut dyn Protocol, started: impl FnOnce()) -> bool {
    p.start();
    started();
    loop {
        if std::mem::take(&mut p.link().refresh) { p.refresh(); }
        let due = p.due();
        match p.link().next(due) {
            Next::Report(channel, report) => p.heard(channel, &report),
            Next::Order => {}
            Next::Due => p.ring(),
            Next::Over => return !p.link().closing,
        }
    }
}
