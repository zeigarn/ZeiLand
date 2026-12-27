// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The history on disk: one index with all the short things in it, a file each for the long ones and the pictures.
use std::{
    collections::HashSet,
    fs, io::{self, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};

use serde::{Deserialize, Serialize};
use zei_core::{Pixels, text::folded};

use super::{Item, Kind, Limits};
use crate::{picture, sys::{from_ms, to_ms}};

/// Longer texts get a file of their own: the index is written anew with every copy.
const SHORT: usize = 2000;
/// This much of an item is looked through by a search.
const SEARCHED: usize = 64 << 10;

/// Something new for the history.
pub struct New { pub content: Content, pub source: String, pub program: Option<PathBuf>, pub at: SystemTime }

pub enum Content {
    Text { text: String, html: Option<Vec<u8>>, rtf: Option<Vec<u8>> },
    Picture { png: Vec<u8>, thumb: Pixels, w: u32, h: u32 },
    Files(Vec<PathBuf>),
}

/// The newest first. What is in `items` is on disk too, unless the disk refused.
pub struct Store { folder: PathBuf, pub items: Vec<Arc<Item>>, pub limits: Limits, last: u64, /** There is an index that could not be read: it is laid aside before a new one is written. */ unread: std::cell::Cell<bool> }

/// An item as the index has it.
#[derive(Serialize, Deserialize)]
struct Line {
    id: u64,
    at: u64,
    #[serde(default)]
    source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    program: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pinned: bool,
    #[serde(default)]
    hash: u64,
    bytes: u64,
    #[serde(flatten)]
    what: What,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum What { Text { text: String, #[serde(default)] styled: bool }, Long { styled: bool }, Picture { w: u32, h: u32 }, Files(Vec<String>) }

impl Store {
    pub fn load(folder: PathBuf, limits: Limits) -> Store {
        let _ = fs::create_dir_all(&folder);
        let mut store = Store { folder, items: vec![], limits, last: 0, unread: Default::default() };
        // Right after signing in a virus scanner or a backup may hold it for a moment.
        let index = patiently(|| fs::read_to_string(store.folder.join("index.json")));
        let lines = index.as_ref().ok().and_then(|t| zei_core::json(t)).and_then(|v| v["items"].as_array().cloned());
        match lines {
            // One that cannot be read costs only itself.
            Some(lines) => {
                let mut lost = false;
                store.items = lines.into_iter().filter_map(|l| {
                    let line: Line = serde_json::from_value(l).ok()?;
                    let id = line.id;
                    let item = store.item(line);
                    lost |= item.is_none() && ["txt", "png"].iter().any(|e| store.path(id, e).exists());
                    item
                }).collect();
                store.last = store.items.iter().map(|i| i.id).max().unwrap_or(0);
                // One whose file is there but could not be read may only have been out of reach: nothing is cleared away then.
                if lost { store.unread.set(true); } else { store.sweep(); }
            }
            None => {
                store.rescue();
                store.unread.set(index.as_ref().is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound));
                if index.is_ok() { store.save(); }
            }
        }
        store.trim();
        store
    }

    /// Adds it on top, or brings the same thing there that was copied before. None if it is more than fits.
    pub fn add(&mut self, mut new: New) -> Option<Arc<Item>> {
        new.at = from_ms(to_ms(new.at)); // as exact as the index has it
        let (hash, bytes) = (new.content.hash(), new.content.bytes());
        if bytes > self.limits.bytes { return None; }
        let before = self.items.iter().position(|i| i.hash == hash && same_kind(&i.kind, &new.content));
        let item = match (before, new.content) {
            // Its looks may be others this time.
            (Some(i), Content::Text { html, rtf, .. }) => {
                let old = self.items.remove(i);
                let styled = self.write_looks(old.id, html, rtf);
                let Kind::Text { text, .. } = &old.kind else { return None };
                Item { at: new.at, source: new.source, program: new.program, bytes, kind: Kind::Text { text: text.clone(), styled }, ..(*old).clone() }
            }
            (Some(i), _) => Item { at: new.at, source: new.source, program: new.program, ..(*self.items.remove(i)).clone() },
            (None, content) => {
                // Numbers grow with time, and stay new when the index is lost.
                let id = to_ms(new.at).max(self.last + 1);
                self.last = id;
                let kind = match content {
                    Content::Text { text, html, rtf } => {
                        if text.len() > SHORT && write(&self.path(id, "txt"), text.as_bytes()).is_err() { return None; }
                        Kind::Text { styled: self.write_looks(id, html, rtf), text: text.into() }
                    }
                    Content::Picture { png, thumb, w, h } => {
                        let file = self.path(id, "png");
                        write(&file, &png).ok()?;
                        if let Ok(small) = picture::encode_png(&thumb) { let _ = write(&self.path(id, "small.png"), &small); }
                        Kind::Picture { file, w, h, thumb: Arc::new(thumb) }
                    }
                    Content::Files(files) => Kind::Files(files.into()),
                };
                Item { id, at: new.at, source: new.source, program: new.program, pinned: false, bytes, hash, searched: String::new(), kind }
            }
        };
        let item = Arc::new(item.searchable());
        self.items.insert(0, item.clone());
        self.trim();
        self.save();
        Some(item)
    }

    pub fn pin(&mut self, id: u64, pinned: bool) -> bool {
        let Some(item) = self.items.iter_mut().find(|i| i.id == id && i.pinned != pinned) else { return false };
        Arc::make_mut(item).pinned = pinned;
        self.trim();
        self.save();
        true
    }

    pub fn remove(&mut self, gone: impl Fn(&Item) -> bool) -> bool {
        let n = self.items.len();
        self.keep(|i| !gone(i));
        if self.items.len() == n { return false; }
        self.save();
        true
    }

    pub fn set_limits(&mut self, limits: Limits) -> bool {
        let n = self.items.len();
        self.limits = limits;
        self.trim();
        if self.items.len() == n { return false; }
        self.save();
        true
    }

    /// The looks of a text, for putting it back as it was.
    pub fn looks(&self, id: u64) -> (Option<Vec<u8>>, Option<Vec<u8>>) { (fs::read(self.path(id, "html")).ok(), fs::read(self.path(id, "rtf")).ok()) }

    // ---- Inside --------------------------------------------------------------------------------

    fn path(&self, id: u64, ending: &str) -> PathBuf { self.folder.join(format!("{id}.{ending}")) }

    fn write_looks(&self, id: u64, html: Option<Vec<u8>>, rtf: Option<Vec<u8>>) -> bool {
        let mut any = false;
        for (ending, looks) in [("html", html), ("rtf", rtf)] {
            let path = self.path(id, ending);
            match looks { Some(b) => any |= write(&path, &b).is_ok(), None => { let _ = fs::remove_file(path); } }
        }
        any
    }

    /// Lets the oldest go until the rest fits. Pinned ones stay and take no room from the others.
    fn trim(&mut self) {
        let (mut n, mut bytes, limits) = (0, 0, self.limits);
        self.keep(|i| {
            if i.pinned { return true; }
            n += 1;
            bytes += i.bytes;
            n <= limits.count && bytes <= limits.bytes
        });
    }

    fn keep(&mut self, mut stays: impl FnMut(&Item) -> bool) {
        let folder = &self.folder;
        self.items.retain(|i| {
            let stays = stays(i);
            if !stays { for ending in ENDINGS { let _ = fs::remove_file(folder.join(format!("{}.{ending}", i.id))); } }
            stays
        });
    }

    fn save(&self) {
        let lines: Vec<Line> = self.items.iter().map(|i| Line {
            id: i.id, at: to_ms(i.at), source: i.source.clone(), program: i.program.as_ref().map(|p| p.to_string_lossy().into_owned()),
            pinned: i.pinned, hash: i.hash, bytes: i.bytes,
            what: match &i.kind {
                Kind::Text { text, styled } if text.len() <= SHORT => What::Text { text: text.to_string(), styled: *styled },
                Kind::Text { styled, .. } => What::Long { styled: *styled },
                Kind::Picture { w, h, .. } => What::Picture { w: *w, h: *h },
                Kind::Files(files) => What::Files(files.iter().map(|f| f.to_string_lossy().into_owned()).collect()),
            },
        }).collect();
        if self.unread.take() { let _ = fs::copy(self.folder.join("index.json"), self.folder.join("index.json.bad")); }
        if let Ok(text) = serde_json::to_vec(&serde_json::json!({ "version": 1, "items": lines })) { let _ = write(&self.folder.join("index.json"), &text); }
    }

    fn item(&self, line: Line) -> Option<Arc<Item>> {
        let id = line.id;
        let kind = match line.what {
            What::Text { text, styled } => Kind::Text { text: text.into(), styled },
            What::Long { styled } => Kind::Text { text: patiently(|| fs::read_to_string(self.path(id, "txt"))).ok()?.into(), styled },
            What::Picture { w, h } => self.picture(id, w, h)?,
            What::Files(files) => Kind::Files(files.into_iter().map(PathBuf::from).collect()),
        };
        let program = line.program.map(PathBuf::from);
        Some(Arc::new(Item { id, at: from_ms(line.at), source: line.source, program, pinned: line.pinned, bytes: line.bytes, hash: line.hash, searched: String::new(), kind }.searchable()))
    }

    fn picture(&self, id: u64, w: u32, h: u32) -> Option<Kind> {
        let file = self.path(id, "png");
        if !file.is_file() { return None; }
        let small = fs::read(self.path(id, "small.png")).ok().and_then(|b| picture::decode(&b, 0).ok());
        // Without the small one it takes longer, that is all.
        let thumb = match small { Some((px, _)) => px, None => picture::decode(&fs::read(&file).ok()?, super::THUMB).ok()?.0 };
        Some(Kind::Picture { file, w, h, thumb: Arc::new(thumb) })
    }

    /// Without an index, pictures and long texts are still there: their names say when they were copied.
    fn rescue(&mut self) {
        let mut ids: Vec<u64> = self.files().filter(|(_, ending)| ending == "png" || ending == "txt").map(|(id, _)| id).collect();
        ids.sort_unstable_by(|a, b| b.cmp(a));
        self.last = ids.first().copied().unwrap_or(0);
        for id in ids {
            let text = fs::read_to_string(self.path(id, "txt")).ok();
            let (kind, hash) = if let Some(text) = text {
                let hash = hash(text.as_bytes());
                (Some(Kind::Text { styled: self.path(id, "html").is_file() || self.path(id, "rtf").is_file(), text: text.into() }), hash)
            } else {
                let Ok(png) = fs::read(self.path(id, "png")) else { continue };
                let size = picture::decode(&png, 1).ok().map(|p| p.1);
                (size.and_then(|(w, h)| self.picture(id, w, h)), hash(&png))
            };
            let bytes = ENDINGS.iter().filter_map(|e| fs::metadata(self.path(id, e)).ok()).map(|m| m.len()).sum();
            if let Some(kind) = kind { self.items.push(Arc::new(Item { id, at: from_ms(id), source: String::new(), program: None, pinned: false, bytes, hash, searched: String::new(), kind }.searchable())); }
        }
    }

    /// Our files in the folder, by number and ending. Anything else there is left alone.
    fn files(&self) -> impl Iterator<Item = (u64, String)> + use<> {
        fs::read_dir(&self.folder).into_iter().flatten().flatten().filter_map(|f| {
            let name = f.file_name().into_string().ok()?;
            let (id, ending) = name.split_once('.')?;
            ENDINGS.contains(&ending.trim_end_matches(".new")).then_some((id.parse().ok()?, ending.to_owned()))
        })
    }

    /// Files whose item is gone or that were never finished, left behind when the program was ended in the middle.
    fn sweep(&self) {
        let known: HashSet<u64> = self.items.iter().map(|i| i.id).collect();
        for (id, ending) in self.files() { if !known.contains(&id) || ending.ends_with(".new") { let _ = fs::remove_file(self.path(id, &ending)); } }
    }
}

/// A file that is there but cannot be read at the moment is tried a few times.
fn patiently<T>(read: impl Fn() -> std::io::Result<T>) -> std::io::Result<T> {
    for _ in 0..11 {
        match read() { Err(e) if e.kind() != std::io::ErrorKind::NotFound && e.kind() != std::io::ErrorKind::InvalidData => std::thread::sleep(std::time::Duration::from_millis(80)), r => return r }
    }
    read()
}

const ENDINGS: [&str; 5] = ["png", "small.png", "txt", "html", "rtf"];

impl Content {
    fn bytes(&self) -> u64 {
        let len = |b: &Option<Vec<u8>>| b.as_ref().map_or(0, Vec::len);
        (match self {
            Content::Text { text, html, rtf } => text.len() + len(html) + len(rtf),
            Content::Picture { png, .. } => png.len(),
            Content::Files(files) => files.iter().map(|f| f.as_os_str().len()).sum(),
        }) as u64
    }

    fn hash(&self) -> u64 {
        match self {
            Content::Text { text, .. } => hash(text.as_bytes()),
            Content::Picture { png, .. } => hash(png),
            Content::Files(files) => hash(files.iter().map(|f| f.to_string_lossy().to_lowercase()).collect::<Vec<_>>().join("\n").as_bytes()),
        }
    }
}

fn same_kind(a: &Kind, b: &Content) -> bool {
    matches!((a, b), (Kind::Text { .. }, Content::Text { .. }) | (Kind::Picture { .. }, Content::Picture { .. }) | (Kind::Files(_), Content::Files(_)))
}

/// The same tomorrow and after an update, which the standard library's does not promise: FNV, eight bytes at a time.
fn hash(bytes: &[u8]) -> u64 {
    let (whole, rest) = bytes.as_chunks::<8>();
    let mix = |h: u64, v: u64| { let h = (h ^ v).wrapping_mul(0x100_0000_01b3); h ^ h >> 29 };
    let h = whole.iter().fold(0xcbf2_9ce4_8422_2325, |h, c| mix(h, u64::from_le_bytes(*c)));
    mix(rest.iter().fold(h, |h, b| mix(h, *b as u64)), bytes.len() as u64)
}

/// Written beside it first, then put in its place: there is always a whole one.
fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let new = path.with_added_extension("new");
    let mut file = fs::File::create(&new)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&new, path)
}

impl Item {
    fn searchable(mut self) -> Item {
        let cut = |s: &str| folded(&s[..s.floor_char_boundary(SEARCHED)]);
        self.searched = match &self.kind {
            Kind::Text { text, .. } => cut(text),
            Kind::Picture { .. } => String::new(),
            Kind::Files(files) => cut(&files.iter().filter_map(|f| f.file_name()).map(|n| n.to_string_lossy()).collect::<Vec<_>>().join("\n")),
        };
        self.searched.push('\n');
        self.searched.push_str(&folded(&self.source));
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sys::Com;

    struct Folder(PathBuf);
    impl Folder {
        fn new(name: &str) -> Folder {
            let f = std::env::temp_dir().join(format!("zei-content-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&f);
            Folder(f)
        }
        fn load(&self) -> Store { Store::load(self.0.clone(), LIMITS) }
        fn names(&self) -> Vec<String> { let mut n: Vec<_> = fs::read_dir(&self.0).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect(); n.sort(); n }
    }
    impl Drop for Folder { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

    const LIMITS: Limits = Limits { count: 5, bytes: 100_000, pictures: true };
    fn new(content: Content, second: u64) -> New { New { content, source: "Tool".into(), program: Some(r"C:\tool.exe".into()), at: from_ms(1_700_000_000_000 + second * 1000) } }
    fn text(s: &str, second: u64) -> New { new(Content::Text { text: s.into(), html: None, rtf: None }, second) }
    fn picture_of(c: u8, second: u64) -> New {
        let px = Pixels { w: 40, h: 20, data: [c, c, c, 255].repeat(800) };
        new(Content::Picture { png: picture::encode_png(&px).unwrap(), thumb: picture::shrink(&px, 10).unwrap(), w: 40, h: 20 }, second)
    }
    fn texts(s: &Store) -> Vec<String> { s.items.iter().map(|i| match &i.kind { Kind::Text { text, .. } => text.to_string(), Kind::Picture { .. } => "picture".into(), Kind::Files(f) => format!("{} files", f.len()) }).collect() }

    #[test]
    fn keeps_everything() {
        let _com = Com::new(windows::Win32::System::Com::COINIT_MULTITHREADED);
        let f = Folder::new("keeps");
        let mut s = f.load();
        s.add(text("short ışık", 1)).unwrap();
        let long = "uzun ".repeat(1000);
        s.add(new(Content::Text { text: long.clone(), html: Some(b"<b>x</b>".into()), rtf: None }, 2)).unwrap();
        let p = s.add(picture_of(9, 3)).unwrap();
        s.add(new(Content::Files(vec![r"C:\a.txt".into(), r"C:\b.txt".into()]), 4)).unwrap();
        assert!(s.pin(p.id, true) && !s.pin(p.id, true));
        let again = f.load();
        assert_eq!(texts(&again), texts(&s));
        assert_eq!(texts(&again), ["2 files".to_string(), "picture".into(), long, "short ışık".into()]);
        for (a, b) in again.items.iter().zip(&s.items) { assert!(**a == **b); }
        assert!(again.items[1].pinned && again.items[0].source == "Tool" && again.items[3].at == from_ms(1_700_000_001_000));
        assert_eq!(again.looks(again.items[2].id), (Some(b"<b>x</b>".to_vec()), None));
        let Kind::Picture { thumb, w: 40, h: 20, .. } = &again.items[1].kind else { panic!() };
        assert_eq!((thumb.w, thumb.h), (10, 5));
        assert!(f.names().iter().all(|n| !n.ends_with(".new")), "{:?}", f.names());
    }

    #[test]
    fn the_same_again_comes_to_the_top() {
        let f = Folder::new("again");
        let mut s = f.load();
        let first = s.add(new(Content::Text { text: "a".into(), html: Some(b"<i>a</i>".into()), rtf: None }, 1)).unwrap();
        s.add(text("b", 2));
        s.pin(first.id, true);
        let back = s.add(text("a", 3)).unwrap();
        assert_eq!((back.id, back.pinned, texts(&s)), (first.id, true, vec!["a".to_string(), "b".into()]));
        assert!(matches!(back.kind, Kind::Text { styled: false, .. }) && s.looks(back.id) == (None, None), "the looks are those of the last time");
        // The same words as text and as a file list are two things.
        s.add(new(Content::Files(vec!["b".into()]), 4));
        assert_eq!(s.items.len(), 3);
    }

    #[test]
    fn limits() {
        let _com = Com::new(windows::Win32::System::Com::COINIT_MULTITHREADED);
        let f = Folder::new("limits");
        let mut s = f.load();
        let old = s.add(picture_of(1, 1)).unwrap();
        let kept = s.add(text("kept", 2)).unwrap();
        s.pin(kept.id, true);
        for i in 0..5 { s.add(text(&format!("n{i}"), 10 + i)); }
        assert_eq!(texts(&s), ["n4", "n3", "n2", "n1", "n0", "kept"]);
        assert!(!f.names().iter().any(|n| n.starts_with(&old.id.to_string())), "its files went with it");
        s.add(text(&"x".repeat(99_997), 20));
        assert_eq!(s.items.len(), 3, "one more, the newest and the pinned one: by bytes");
        assert!(s.add(text(&"y".repeat(100_001), 21)).is_none());
        assert!(s.set_limits(Limits { count: 1, bytes: 100_000, pictures: true }) && s.items.len() == 2);
        assert!(s.remove(|i| !i.pinned) && !s.remove(|i| !i.pinned));
        assert_eq!(texts(&s), ["kept"]);
        assert_eq!(f.names(), ["index.json"]);
    }

    #[test]
    fn a_broken_index_costs_only_itself() {
        let _com = Com::new(windows::Win32::System::Com::COINIT_MULTITHREADED);
        let f = Folder::new("broken");
        let mut s = f.load();
        s.add(text("short", 1));
        s.add(text(&"long ".repeat(1000), 2));
        let p = s.add(picture_of(7, 3)).unwrap();
        fs::write(f.0.join("index.json"), "{\"items\":[{\"id\":").unwrap();
        fs::write(f.0.join("99.png"), "no picture").unwrap();
        fs::write(f.0.join("98.png.new"), "half").unwrap();
        fs::write(f.0.join("someone else's.txt"), "x").unwrap();
        let mut s = f.load();
        assert_eq!(texts(&s), ["picture".to_string(), "long ".repeat(1000)]);
        assert_eq!((s.items[0].id, s.items[0].at, s.items[0].hash), (p.id, p.at, p.hash));
        assert!(s.add(text("new", 0)).unwrap().id > p.id, "numbers are never given twice");
        // One bad line among good ones; and what no line names is cleared away.
        let index = fs::read_to_string(f.0.join("index.json")).unwrap().replacen("[", "[{\"id\":\"x\"},", 1);
        fs::write(f.0.join("index.json"), index).unwrap();
        assert_eq!(f.load().items.len(), 3);
        assert!(!f.0.join("99.png").exists() && !f.0.join("98.png.new").exists() && f.0.join("someone else's.txt").exists());
    }

    #[test]
    fn hashes() {
        assert_eq!(hash(b"abc"), hash(b"abc"));
        let all = [hash(b""), hash(b"\0"), hash(b"abc"), hash(b"abcdefgh"), hash(b"abcdefgi"), hash(b"abcdefgh\0"), hash(&[0; 8]), hash(&[0; 16])];
        assert_eq!(all.iter().collect::<HashSet<_>>().len(), all.len());
    }
}
