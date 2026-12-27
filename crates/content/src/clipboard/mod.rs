// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The history of what was copied: texts, pictures and files, kept over restarts, to be put back or pasted at once.
mod paste;
mod store;

use std::{
    collections::HashMap,
    fmt,
    path::PathBuf,
    sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::Relaxed}},
    time::{Duration, Instant, SystemTime},
};

use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    System::DataExchange::{AddClipboardFormatListener, GetClipboardOwner, GetClipboardSequenceNumber, RemoveClipboardFormatListener},
    UI::WindowsAndMessaging::{GetForegroundWindow, WM_CLIPBOARDUPDATE},
};
use zei_core::{Pixels, Sink, text::folded};

use crate::{
    clip::{Clip, Raw, RawPicture, Thing, files_things, html_thing, picture_things, rtf_thing, text_thing},
    markup::{html_part, html_text, rtf_text},
    picture, screenshots,
    sys::{Duty, Pump, hwnd, lock, program_name, window_program},
};
use store::{Content, New, Store};

/// The longer side of the small pictures.
const THUMB: u32 = 256;

/// One thing that was copied.
#[derive(Clone, PartialEq)]
pub struct Item {
    pub id: u64,
    /// When it was copied last.
    pub at: SystemTime,
    /// The program it came from, by name and by file; empty and None if that could not be found out.
    pub source: String,
    pub program: Option<PathBuf>,
    pub pinned: bool,
    /// What it takes on the disk.
    pub bytes: u64,
    pub kind: Kind,
    hash: u64,
    /// Its words, folded, for `search`.
    searched: String,
}

#[derive(Clone, PartialEq)]
pub enum Kind {
    /// `styled`: its looks (HTML, RTF) are kept too and go along unless it is asked for as plain text.
    Text { text: Arc<str>, styled: bool },
    /// The whole picture is in the file, a PNG of this size.
    Picture { file: PathBuf, w: u32, h: u32, thumb: Arc<Pixels> },
    Files(Arc<[PathBuf]>),
}

impl Item {
    /// One that was never copied: for pictures and tests of what shows them.
    pub fn made_up(id: u64, at: SystemTime, source: &str, pinned: bool, kind: Kind) -> Item {
        Item { id, at, source: source.into(), program: None, pinned, bytes: 0, kind, hash: 0, searched: String::new() }
    }
}

/// Says what it is, never what is in it: that has no place in a log.
impl fmt::Debug for Item {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let kind = match &self.kind { Kind::Text { .. } => "text", Kind::Picture { .. } => "picture", Kind::Files(_) => "files" };
        write!(f, "Item {{ {}, {kind}, {} bytes }}", self.id, self.bytes)
    }
}

/// How much is kept, pinned things not counted. What alone is more than `bytes` is not kept at all.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits { pub count: usize, pub bytes: u64, /** Pictures are kept too. */ pub pictures: bool }
impl Default for Limits { fn default() -> Limits { Limits { count: 200, bytes: 200 << 20, pictures: true } } }

#[derive(Clone, Debug)]
pub enum ClipboardEvent {
    /// The history has been read from the disk.
    Ready,
    /// Something was copied: new, or the same as before and now on top again.
    Copied(Arc<Item>),
    /// The list is another in some other way.
    Changed,
    /// `copy` or `paste` did not work out for the item with this number.
    Failed { id: u64, why: Failure },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// It is no longer in the history, or its file is gone.
    Gone,
    /// Another program would not let go of the clipboard.
    Busy,
    /// It is on the clipboard, but the window to paste it into did not come to the front.
    NoWindow,
}

pub struct Clipboard { shared: Arc<Shared>, pump: Pump<Order> }

struct Shared { items: Mutex<Arc<[Arc<Item>]>>, paused: AtomicBool }

enum Order {
    Copy { id: u64, plain: bool },
    Paste { id: u64, plain: bool, into: isize },
    Pin(u64, bool),
    Remove(u64),
    Clear { pinned_too: bool },
    Limits(Limits),
}

impl Clipboard {
    /// `folder` is for the history alone. Returns at once; the list is empty until `Ready`.
    pub fn start(folder: PathBuf, limits: Limits, sink: Sink<ClipboardEvent>) -> Clipboard {
        let shared = Arc::new(Shared { items: Mutex::new([].into()), paused: AtomicBool::new(false) });
        let theirs = shared.clone();
        let pump = Pump::start("clipboard", move |window| Keeper::new(window, folder, limits, theirs, sink));
        Clipboard { shared, pump }
    }

    /// The newest first, pinned ones among them.
    pub fn list(&self) -> Arc<[Arc<Item>]> { lock(&self.shared.items).clone() }
    pub fn item(&self, id: u64) -> Option<Arc<Item>> { lock(&self.shared.items).iter().find(|i| i.id == id).cloned() }

    /// Those with all these words in their text, their files' names or the name of the program they came from. Of very
    /// long texts the first 64 KB count.
    pub fn search(&self, text: &str) -> Vec<Arc<Item>> {
        let words: Vec<String> = text.split_whitespace().map(folded).collect();
        self.list().iter().filter(|i| words.iter().all(|w| i.searched.contains(w.as_str()))).cloned().collect()
    }

    /// Puts it on the clipboard again. Its place in the history stays.
    pub fn copy(&self, id: u64, plain: bool) { self.pump.send(Order::Copy { id, plain }); }
    /// The same, then Ctrl+V to `window`, the one that had the focus before ours. `plain`: without its looks; files as
    /// their paths.
    pub fn paste(&self, id: u64, window: isize, plain: bool) { self.pump.send(Order::Paste { id, plain, into: window }); }

    /// Pinned ones stay whatever the limits say.
    pub fn pin(&self, id: u64, pinned: bool) { self.pump.send(Order::Pin(id, pinned)); }
    pub fn remove(&self, id: u64) { self.pump.send(Order::Remove(id)); }
    pub fn clear(&self, pinned_too: bool) { self.pump.send(Order::Clear { pinned_too }); }
    pub fn set_limits(&self, limits: Limits) { self.pump.send(Order::Limits(limits)); }

    /// While paused, nothing that is copied is looked at.
    pub fn pause(&self, paused: bool) { self.shared.paused.store(paused, Relaxed); }
    pub fn paused(&self) -> bool { self.shared.paused.load(Relaxed) }
}

// ---- On its thread -----------------------------------------------------------------------------

struct Keeper {
    window: HWND,
    store: Store,
    shared: Arc<Shared>,
    sink: Sink<ClipboardEvent>,
    names: HashMap<PathBuf, String>,
    /// Windows counts the changes; a program that sets several formats one by one causes many messages for few.
    change: u32,
    told: Option<(u64, Instant)>,
}

impl Duty for Keeper {
    type Order = Order;

    fn message(&mut self, message: u32, _: WPARAM, _: LPARAM) { if message == WM_CLIPBOARDUPDATE { self.copied(); } }

    fn order(&mut self, order: Order) {
        let changed = match order {
            Order::Copy { id, plain } => return self.put(id, plain, None),
            Order::Paste { id, plain, into } => return self.put(id, plain, Some(into)),
            Order::Pin(id, pinned) => self.store.pin(id, pinned),
            Order::Remove(id) => self.store.remove(|i| i.id == id),
            Order::Clear { pinned_too } => self.store.remove(|i| pinned_too || !i.pinned),
            Order::Limits(limits) => self.store.set_limits(limits),
        };
        if changed { self.publish(); (self.sink)(ClipboardEvent::Changed); }
    }
}

impl Keeper {
    fn new(window: HWND, folder: PathBuf, limits: Limits, shared: Arc<Shared>, sink: Sink<ClipboardEvent>) -> Keeper {
        // First of all, so that nothing copied meanwhile is missed; the message waits.
        let _ = unsafe { AddClipboardFormatListener(window) };
        let change = unsafe { GetClipboardSequenceNumber() };
        let keeper = Keeper { window, store: Store::load(folder, limits), shared, sink, names: HashMap::new(), change, told: None };
        keeper.publish();
        (keeper.sink)(ClipboardEvent::Ready);
        keeper
    }

    fn publish(&self) { *lock(&self.shared.items) = self.store.items.as_slice().into(); }

    fn copied(&mut self) {
        let change = unsafe { GetClipboardSequenceNumber() };
        if self.shared.paused.load(Relaxed) || std::mem::replace(&mut self.change, change) == change { return; }
        let owner = unsafe { GetClipboardOwner() }.unwrap_or_default();
        if owner == self.window { return; } // put there from the history
        // A program may copy without naming a window of its own; then it is most likely the one in front.
        let program = window_program(owner).or_else(|| window_program(unsafe { GetForegroundWindow() }));
        let screenshot = program.as_deref().is_some_and(screenshots::is_tool);
        let raw = {
            let Some(clip) = Clip::open(self.window) else { return };
            if clip.private() { return; }
            if screenshot { Raw { picture: clip.picture(), ..Raw::default() } } else { clip.read() }
        };
        let raw = if self.store.limits.pictures { raw } else { Raw { picture: None, ..raw } };
        let Some(content) = content(raw) else { return };
        let source = program.as_ref().map(|p| self.names.entry(p.clone()).or_insert_with(|| program_name(p)).clone()).unwrap_or_default();
        let Some(item) = self.store.add(New { content, source, program, at: SystemTime::now() }) else { return };
        self.publish();
        // The same thing within a moment is one copy that came in several steps.
        let step = self.told.is_some_and(|(id, at)| id == item.id && at.elapsed() < Duration::from_secs(1));
        self.told = Some((item.id, Instant::now()));
        (self.sink)(if step { ClipboardEvent::Changed } else { ClipboardEvent::Copied(item) });
    }

    fn put(&self, id: u64, plain: bool, into: Option<isize>) {
        let done = (|| {
            let item = self.store.items.iter().find(|i| i.id == id).ok_or(Failure::Gone)?;
            let things = self.things(item, plain).ok_or(Failure::Gone)?;
            let clip = Clip::open(self.window).ok_or(Failure::Busy)?;
            if !clip.put(&things) { return Err(Failure::Busy); }
            match into { Some(window) if !paste::into(hwnd(window)) => Err(Failure::NoWindow), _ => Ok(()) }
        })();
        if let Err(why) = done { (self.sink)(ClipboardEvent::Failed { id, why }); }
    }

    fn things(&self, item: &Item, plain: bool) -> Option<Vec<Thing>> {
        Some(match &item.kind {
            Kind::Text { text, styled } => {
                let mut things = vec![text_thing(text)];
                if *styled && !plain {
                    let (html, rtf) = self.store.looks(item.id);
                    things.extend(html.map(html_thing));
                    things.extend(rtf.map(rtf_thing));
                }
                things
            }
            Kind::Picture { file, .. } => {
                let png = std::fs::read(file).ok()?;
                let (px, _) = picture::decode(&png, 0).ok()?;
                picture_things(png, &px)
            }
            Kind::Files(files) if plain => vec![text_thing(&files.iter().map(|f| f.to_string_lossy()).collect::<Vec<_>>().join("\r\n"))],
            Kind::Files(files) => files_things(files),
        })
    }
}

impl Drop for Keeper { fn drop(&mut self) { let _ = unsafe { RemoveClipboardFormatListener(self.window) }; } }

/// What there is to keep in what was read.
fn content(raw: Raw) -> Option<Content> {
    if !raw.files.is_empty() { return Some(Content::Files(raw.files)); }
    if let Some(picture) = raw.picture {
        return match picture {
            RawPicture::Png(png) => {
                let (thumb, (w, h)) = picture::decode(&png, THUMB).ok()?;
                Some(Content::Picture { png, thumb, w, h })
            }
            RawPicture::Dib(dib) => {
                let px = picture::from_dib(&dib)?;
                Some(Content::Picture { png: picture::encode_png(&px).ok()?, thumb: picture::shrink(&px, THUMB).ok()?, w: px.w, h: px.h })
            }
        };
    }
    let text = raw.text
        .or_else(|| raw.html.as_ref().map(|h| html_text(&html_part(h))).filter(|t| !t.trim().is_empty()))
        .or_else(|| raw.rtf.as_ref().map(|r| rtf_text(r)).filter(|t| !t.trim().is_empty()))?;
    Some(Content::Text { text, html: raw.html, rtf: raw.rtf })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_kept() {
        let html = Some(b"Version:0.9\r\n<p>a &amp; b</p>".to_vec());
        let Some(Content::Text { text, html: Some(_), rtf: None }) = content(Raw { html, ..Raw::default() }) else { panic!() };
        assert!(text.ends_with("a & b"));
        let both = Raw { text: Some("plain".into()), rtf: Some(br"{\rtf1 rich}".to_vec()), ..Raw::default() };
        assert!(matches!(content(both), Some(Content::Text { text, rtf: Some(_), .. }) if text == "plain"));
        assert!(content(Raw::default()).is_none());
        assert!(content(Raw { html: Some(b"<img src=x>".to_vec()), ..Raw::default() }).is_none());
        assert!(content(Raw { picture: Some(RawPicture::Dib(vec![1, 2, 3])), ..Raw::default() }).is_none());
    }

    /// Called with every letter typed, on the program's own thread.
    #[test]
    fn searching_is_instant() {
        let item = |i: usize, n: usize| {
            let text = format!("{i} sıradan bir yazı ve biraz daha ").repeat(n);
            Arc::new(Item { id: i as u64, at: SystemTime::now(), source: String::new(), program: None, pinned: false, bytes: 0, hash: 0, searched: folded(&text), kind: Kind::Text { text: text.into(), styled: false } })
        };
        for (what, n) in [("a kilobyte each", 30), ("64 KB each", 1900)] {
            let shared = Arc::new(Shared { items: Mutex::new((0..200).map(|i| item(i, n)).collect()), paused: AtomicBool::new(false) });
            struct Idle;
            impl Duty for Idle { type Order = Order; fn order(&mut self, _: Order) {} }
            let clips = Clipboard { shared, pump: Pump::start("idle", |_| Idle) };
            let t = Instant::now();
            assert!(clips.search("nowhere to be found").is_empty());
            let miss = t.elapsed();
            let t = Instant::now();
            assert_eq!(clips.search("YAZI 199").len(), 1);
            println!("search, 200 things of {what}: a miss {miss:?}, a hit {:?}", t.elapsed());
        }
    }

    #[test]
    fn a_log_gets_nothing_to_read() {
        let item = Item { id: 7, at: SystemTime::now(), source: "Vault".into(), program: None, pinned: false, bytes: 6, hash: 0, searched: "secret".into(),
            kind: Kind::Text { text: "secret".into(), styled: false } };
        assert_eq!(format!("{:?}", ClipboardEvent::Copied(Arc::new(item))), "Copied(Item { 7, text, 6 bytes })");
    }
}
