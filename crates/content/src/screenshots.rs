// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The moment a screenshot is taken with Win+Shift+S or the Snipping Tool: told apart from other pictures by the tool
//! that put it on the clipboard. The latest one is kept as a file, so it can be opened or saved after the clipboard has
//! moved on.
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    System::{DataExchange::*, SystemInformation::GetLocalTime},
    UI::{Shell::{FOLDERID_Pictures, FOLDERID_Screenshots}, WindowsAndMessaging::WM_CLIPBOARDUPDATE},
};
use zei_core::{Pixels, Sink};

use crate::{
    clip::{Clip, RawPicture},
    picture,
    sys::{Duty, Pump, known_folder, named, window_program},
};

const TOOLS: [&str; 3] = ["SnippingTool", "ScreenClippingHost", "ScreenSketch"];
pub(crate) fn is_tool(program: &Path) -> bool { TOOLS.iter().any(|t| named(program, t)) }

/// The longer side of the picture for the preview.
const PREVIEW: u32 = 1024;
const PREFIX: &str = "screenshot-";

#[derive(Clone)]
pub struct Screenshot {
    pub at: SystemTime,
    /// Its real size.
    pub w: u32,
    pub h: u32,
    /// For a preview, 1024 pixels on the longer side at most.
    pub picture: Arc<Pixels>,
    /// All of it, as a PNG. The next screenshot replaces the file.
    pub file: PathBuf,
}

#[derive(Clone)]
pub enum ScreenshotEvent {
    Taken(Screenshot),
    /// The answer to `save`: where it is now, None if that did not work.
    Saved(Option<PathBuf>),
}

pub struct Screenshots { pump: Pump<Order> }

struct Order { file: PathBuf, name: String }

impl Screenshots {
    pub fn start(sink: Sink<ScreenshotEvent>) -> Screenshots {
        Screenshots { pump: Pump::start("screenshots", move |window| Watcher::new(window, sink)) }
    }

    /// Copies the file into Pictures\Screenshots, as "<name> 2026-12-26 134501.png". `Saved` follows.
    pub fn save(&self, shot: &Screenshot, name: &str) { self.pump.send(Order { file: shot.file.clone(), name: name.to_owned() }); }
}

/// A picture of our own making: goes on the clipboard, is kept like those of Windows' tool, and is saved with this name
/// if one is given. `Taken` follows, or `Saved` with the place it went to.
pub fn take(px: Pixels, name: Option<String>, sink: Sink<ScreenshotEvent>) {
    crate::sys::thread("picture", move || {
        let Ok(png) = picture::encode_png(&px) else { return };
        if let Some(clip) = Clip::open(HWND::default()) { clip.put(&crate::clip::picture_things(png.clone(), &px)); }
        let Some(file) = keep(&folder(), &png, &stamp(true)) else { return };
        match name {
            Some(name) => {
                let to = known_folder(&FOLDERID_Screenshots).or_else(|| Some(known_folder(&FOLDERID_Pictures)?.join("Screenshots")));
                sink(ScreenshotEvent::Saved(to.and_then(|f| save(&f, &file, &name, &stamp(false)))));
            }
            None => {
                let small = picture::shrink(&px, PREVIEW).unwrap_or_else(|_| Pixels::new(1, 1));
                sink(ScreenshotEvent::Taken(Screenshot { at: SystemTime::now(), w: px.w, h: px.h, picture: Arc::new(small), file }));
            }
        }
    });
}

struct Watcher { window: HWND, sink: Sink<ScreenshotEvent>, last: Option<(Vec<u8>, Instant)> }

impl Watcher {
    fn new(window: HWND, sink: Sink<ScreenshotEvent>) -> Watcher {
        let _ = unsafe { AddClipboardFormatListener(window) };
        Watcher { window, sink, last: None }
    }

    fn look(&mut self) -> Option<Screenshot> {
        if !is_tool(&window_program(unsafe { GetClipboardOwner() }.ok()?)?) { return None; }
        let raw = Clip::open(self.window)?.picture()?;
        let (png, picture, (w, h)) = match raw {
            RawPicture::Png(png) => { let (px, size) = picture::decode(&png, PREVIEW).ok()?; (png, px, size) }
            RawPicture::Dib(dib) => { let px = picture::from_dib(&dib)?; (picture::encode_png(&px).ok()?, picture::shrink(&px, PREVIEW).ok()?, (px.w, px.h)) }
        };
        // The tool puts one screenshot there in several steps.
        let again = self.last.as_ref().is_some_and(|(b, at)| *b == png && at.elapsed() < Duration::from_secs(3));
        if again { return None; }
        let file = keep(&folder(), &png, &stamp(true))?;
        self.last = Some((png, Instant::now()));
        Some(Screenshot { at: SystemTime::now(), w, h, picture: Arc::new(picture), file })
    }
}

impl Duty for Watcher {
    type Order = Order;
    fn message(&mut self, message: u32, _: WPARAM, _: LPARAM) {
        if message == WM_CLIPBOARDUPDATE && let Some(shot) = self.look() { (self.sink)(ScreenshotEvent::Taken(shot)); }
    }
    fn order(&mut self, order: Order) {
        let folder = known_folder(&FOLDERID_Screenshots).or_else(|| Some(known_folder(&FOLDERID_Pictures)?.join("Screenshots")));
        (self.sink)(ScreenshotEvent::Saved(folder.and_then(|f| save(&f, &order.file, &order.name, &stamp(false)))));
    }
}

impl Drop for Watcher { fn drop(&mut self) { let _ = unsafe { RemoveClipboardFormatListener(self.window) }; } }

/// Not the folder of ZeiLand 0.x: that one clears out what it finds there.
fn folder() -> PathBuf { std::env::temp_dir().join("ZeiLand Shell") }

/// One file, replaced by the next.
fn keep(folder: &Path, png: &[u8], stamp: &str) -> Option<PathBuf> {
    fs::create_dir_all(folder).ok()?;
    let path = folder.join(format!("{PREFIX}{stamp}.png"));
    fs::write(&path, png).ok()?;
    for old in fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = old.file_name().to_string_lossy().into_owned();
        if old.path() != path && name.starts_with(PREFIX) && name.ends_with(".png") { let _ = fs::remove_file(old.path()); }
    }
    Some(path)
}

fn save(folder: &Path, file: &Path, name: &str, stamp: &str) -> Option<PathBuf> {
    fs::create_dir_all(folder).ok()?;
    let name: String = name.chars().filter(|c| !r#"\/:*?"<>|"#.contains(*c) && !c.is_control()).collect();
    let stem = format!("{} {stamp}", name.trim()).trim().to_owned();
    let path = (1..1000).map(|i| folder.join(if i == 1 { format!("{stem}.png") } else { format!("{stem} ({i}).png") })).find(|p| !p.exists())?;
    fs::copy(file, &path).ok()?;
    Some(path)
}

/// Now, by the clock on the wall, for a file name.
fn stamp(with_ms: bool) -> String {
    let t = unsafe { GetLocalTime() };
    let s = format!("{:04}-{:02}-{:02} {:02}{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    if with_ms { format!("{s}-{:03}", t.wMilliseconds) } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files() {
        assert!(is_tool(Path::new(r"C:\x\snippingtool.EXE")) && !is_tool(Path::new(r"C:\x\mspaint.exe")));
        let f = std::env::temp_dir().join(format!("zei-content-shots-{}", std::process::id()));
        let a = keep(&f, b"one", "1").unwrap();
        fs::write(f.join("mine.png"), "").unwrap();
        let b = keep(&f, b"two", "2").unwrap();
        assert!(!a.exists() && b.exists() && f.join("mine.png").exists());
        let to = f.join("saved");
        let first = save(&to, &b, "Ekran: görüntüsü", "2026").unwrap();
        assert_eq!(first, to.join("Ekran görüntüsü 2026.png"));
        assert_eq!(save(&to, &b, "Ekran: görüntüsü", "2026").unwrap(), to.join("Ekran görüntüsü 2026 (2).png"));
        assert_eq!(fs::read(first).unwrap(), b"two");
        assert_eq!(save(&to, &a, "x", "2026"), None);
        fs::remove_dir_all(&f).unwrap();
        assert_eq!(stamp(false).len(), 17);
    }
}
