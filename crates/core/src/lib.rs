// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! What needs no Windows: geometry, colour, motion, texts, settings and the small brains behind search,
//! dates and sums. Everything here can be tested on its own.
pub mod geom;
pub mod motion;
pub mod paper;
pub mod pixels;
pub mod settings;
pub mod text;

pub use geom::*;
pub use pixels::Pixels;
pub use settings::Settings;

/// Reads a file of ours. One that is busy or half written is asked for again; one that stays so is laid
/// aside as "….bad", so that a new one does not take its place for good. The second value: that happened.
pub fn read_own(path: &std::path::Path, good: impl Fn(&str) -> bool) -> (Option<String>, bool) {
    use std::{fs, io::ErrorKind};
    let mut text = Err(ErrorKind::Other);
    for _ in 0..12 {
        text = fs::read_to_string(path).map_err(|e| e.kind());
        if matches!(text, Err(ErrorKind::NotFound)) || text.as_ref().is_ok_and(|t| good(t)) { break; }
        std::thread::sleep(std::time::Duration::from_millis(80));
    }
    match text {
        Ok(t) if good(&t) => (Some(t), false),
        Err(ErrorKind::NotFound) => (None, false),
        _ => { let mut bad = path.as_os_str().to_owned(); bad.push(".bad"); let _ = fs::rename(path, bad); (None, true) }
    }
}

/// Written beside and moved into place, and really on the disk before that: neither a crash nor a power cut leaves
/// half a file.
pub fn write_own(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::{fs, io::Write};
    if let Some(folder) = path.parent() { fs::create_dir_all(folder)?; }
    let mut new = path.as_os_str().to_owned();
    new.push(".new");
    let mut f = fs::File::create(&new)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    drop(f);
    fs::rename(new, path)
}

enum Later { Write(std::path::PathBuf, String), Say(std::sync::mpsc::Sender<()>) }
fn writer() -> &'static std::sync::mpsc::Sender<Later> {
    static WRITER: std::sync::OnceLock<std::sync::mpsc::Sender<Later>> = std::sync::OnceLock::new();
    WRITER.get_or_init(|| {
        let (tell, told) = std::sync::mpsc::channel();
        let _ = std::thread::Builder::new().name("writer".into()).stack_size(128 << 10).spawn(move || for l in told {
            match l {
                Later::Write(path, text) => {
                    // A scanner or a backup may hold it for a moment.
                    let kept = (0..4).any(|i| { if i > 0 { std::thread::sleep(std::time::Duration::from_millis(400)); } write_own(&path, &text).is_ok() });
                    if !kept { UNKEPT.store(true, std::sync::atomic::Ordering::Relaxed); }
                }
                Later::Say(done) => { let _ = done.send(()); }
            }
        });
        tell
    })
}
static UNKEPT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Whether something could not be written since this was last asked: the disk is full, or the folder may not be written to.
pub fn unkept() -> bool { UNKEPT.swap(false, std::sync::atomic::Ordering::Relaxed) }
/// The same without waiting for the disk, one after the other.
pub fn write_later(path: &std::path::Path, text: String) { let _ = writer().send(Later::Write(path.into(), text)); }
/// Waits until everything given to `write_later` is on the disk.
pub fn written() { let (done, wait) = std::sync::mpsc::channel(); if writer().send(Later::Say(done)).is_ok() { let _ = wait.recv_timeout(std::time::Duration::from_secs(5)); } }

/// Where a service reports what happened. Called on whatever thread noticed it; the program hands it on to its own.
pub type Sink<E> = std::sync::Arc<dyn Fn(E) + Send + Sync>;

pub use serde_json::Value;
/// Reads JSON someone else wrote; None if it is not.
pub fn json(text: &str) -> Option<Value> { serde_json::from_str(text.trim_start_matches('\u{feff}')).ok() }
