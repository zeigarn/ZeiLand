//! What needs no Windows: geometry, colour, motion, texts, settings and the small brains behind search,
//! dates and sums. Everything here can be tested on its own.
pub mod geom;
pub mod motion;
pub mod pixels;
pub mod settings;
pub mod text;

pub use geom::*;
pub use pixels::Pixels;
pub use settings::Settings;

/// Reads a file of ours. One that is busy is asked for again; one that cannot be read or does not pass `good` is laid
/// aside as "….bad" before a new one takes its place. The second value: that happened.
pub fn read_own(path: &std::path::Path, good: impl Fn(&str) -> bool) -> (Option<String>, bool) {
    use std::{fs, io::ErrorKind};
    let mut text = Err(ErrorKind::Other);
    for _ in 0..12 {
        text = fs::read_to_string(path).map_err(|e| e.kind());
        if matches!(text, Ok(_) | Err(ErrorKind::NotFound | ErrorKind::InvalidData)) { break; }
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

/// Where a service reports what happened. Called on whatever thread noticed it; the program hands it on to its own.
pub type Sink<E> = std::sync::Arc<dyn Fn(E) + Send + Sync>;

pub use serde_json::Value;
/// Reads JSON someone else wrote; None if it is not.
pub fn json(text: &str) -> Option<Value> { serde_json::from_str(text.trim_start_matches('\u{feff}')).ok() }
