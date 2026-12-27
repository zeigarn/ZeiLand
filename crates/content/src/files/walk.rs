// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Without the index: a look through the folders people keep their things in, for as long as it is worth waiting.
use std::{
    collections::VecDeque,
    fs,
    os::windows::fs::MetadataExt,
    path::PathBuf,
    time::{Duration, Instant},
};

use super::Hit;

const ENTRIES: usize = 60_000;
const TIME: Duration = Duration::from_secs(2);
const DEPTH: u32 = 8;
const HIDDEN_OR_SYSTEM: u32 = 0x2 | 0x4;

/// Hands over everything it comes by, near things first, until `each` has enough.
pub fn walk(roots: &[PathBuf], mut each: impl FnMut(Hit) -> bool) {
    let began = Instant::now();
    let mut folders: VecDeque<(PathBuf, u32)> = roots.iter().map(|r| (r.clone(), 0)).collect();
    let mut seen = 0;
    while let Some((folder, depth)) = folders.pop_front() {
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            seen += 1;
            if seen > ENTRIES || began.elapsed() > TIME { return; }
            // Windows gave these with the name; no file is touched, so nothing is fetched from OneDrive either.
            let (Ok(about), name) = (entry.metadata(), entry.file_name()) else { continue };
            let name = name.to_string_lossy();
            if about.file_attributes() & HIDDEN_OR_SYSTEM != 0 || name.starts_with('.') { continue; }
            // A link may lead back up.
            let inside = about.is_dir() && !about.is_symlink();
            if inside && depth < DEPTH && !["node_modules", "target", "__pycache__", "venv", "obj"].contains(&&*name) { folders.push_back((entry.path(), depth + 1)); }
            if !each(Hit::new(entry.path(), about.modified().ok(), about.len(), about.is_dir())) { return; }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn near_things_first() {
        let root = std::env::temp_dir().join(format!("zei-content-walk-{}", std::process::id()));
        for d in ["a/b", ".git", "node_modules"] { fs::create_dir_all(root.join(d)).unwrap(); }
        for f in ["one.txt", "a/two.txt", "a/b/üç.txt", ".git/no.txt", "node_modules/no.txt"] { fs::write(root.join(f), "123").unwrap(); }
        let mut all = vec![];
        walk(std::slice::from_ref(&root), |h| { all.push((h.name, h.folder, h.size)); true });
        let place = |n: &str| all.iter().position(|a| a.0 == n);
        assert!(place("one.txt") < place("two.txt") && place("two.txt") < place("üç.txt"), "{all:?}");
        assert!(place("no.txt").is_none() && place(".git").is_none());
        assert_eq!(all[place("üç.txt").unwrap()], ("üç.txt".into(), false, 3));
        let mut n = 0;
        walk(std::slice::from_ref(&root), |_| { n += 1; false });
        assert_eq!(n, 1);
        fs::remove_dir_all(&root).unwrap();
    }
}
