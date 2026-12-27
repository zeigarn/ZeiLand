// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Reads what Claude Code wrote down since the last look, see `zei_brain::spent`. Where it stopped in each file and what
//! it counted are kept, so that a week of work is gone through only once.
use std::{collections::HashMap, fs::File, io::{BufRead, BufReader, Read, Seek, SeekFrom}, path::{Path, PathBuf}, sync::Mutex, time::{Duration, SystemTime}};

use zei_brain::spent::{self, Spent, Sums};

const WEEK: i64 = 8 * 86_400;
const HEAD: &[u8; 4] = b"ZSP1";

#[derive(Default)]
struct Kept { all: Spent, /** How far each file was read. */ read: HashMap<u64, u64> }
static KEPT: Mutex<Option<Kept>> = Mutex::new(None);

fn load(file: &Path) -> Option<Kept> {
    let b = std::fs::read(file).ok()?;
    let b = b.strip_prefix(HEAD)?;
    let n = u32::from_le_bytes(b.get(..4)?.try_into().ok()?) as usize;
    let (places, all) = b[4..].split_at_checked(n.checked_mul(16)?)?;
    let eight = |b: &[u8]| u64::from_le_bytes(b.try_into().unwrap_or_default());
    Some(Kept { all: Spent::from_bytes(all), read: places.chunks_exact(16).map(|c| (eight(&c[..8]), eight(&c[8..]))).collect() })
}
fn save(k: &Kept, file: &Path) {
    let mut b = HEAD.to_vec();
    b.extend((k.read.len() as u32).to_le_bytes());
    for (p, n) in &k.read { b.extend(p.to_le_bytes()); b.extend(n.to_le_bytes()); }
    b.extend(k.all.bytes());
    // Written beside it first: half a file would count the week anew.
    let new = file.with_extension("new");
    if std::fs::write(&new, b).is_ok() { let _ = std::fs::rename(new, file); }
}

/// The sessions touched in the last days, wherever they lie under the folder.
fn sessions(folder: &Path, deep: u32, since: SystemTime, all: &mut Vec<(PathBuf, u64)>) {
    for e in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let (p, Ok(m)) = (e.path(), e.metadata()) else { continue };
        if m.is_dir() { if deep > 0 { sessions(&p, deep - 1, since, all); } }
        else if p.extension().is_some_and(|x| x == "jsonl") && m.modified().is_ok_and(|t| t > since) { all.push((p, m.len())); }
    }
}

/// Where the lines of the last days begin: they stand in the order of time, so half of what is left goes at every look.
fn beginning(f: &mut File, len: u64, since: i64) -> u64 {
    let (mut old, mut new) = (0, len);
    while new - old > 4 << 20 {
        let mid = (old + new) / 2;
        if f.seek(SeekFrom::Start(mid)).is_err() { return old; }
        let mut r = BufReader::new(&mut *f).take(new - mid);
        let mut line = vec![];
        let _ = r.read_until(b'\n', &mut line); // the rest of a line
        let when = std::iter::from_fn(|| { line.clear(); r.read_until(b'\n', &mut line).ok().filter(|n| *n > 0)?; Some(spent::moment_of(&String::from_utf8_lossy(&line))) }).flatten().next();
        match when { Some(t) if t < since => old = mid, _ => new = mid }
    }
    old
}

fn read(k: &mut Kept, path: &Path, len: u64, now: i64) -> bool {
    let key = spent::hash(&path.to_string_lossy());
    let before = k.read.get(&key).copied();
    if before == Some(len) { return false; }
    let Ok(mut f) = File::open(path) else { return false };
    let mut at = match before { Some(n) if n < len => n, Some(_) => 0, None => beginning(&mut f, len, now - WEEK) };
    if f.seek(SeekFrom::Start(at)).is_err() { return false; }
    let (mut r, mut line, mut first) = (BufReader::with_capacity(1 << 20, f), vec![], before.is_none() && at > 0);
    while r.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
        // The last line may still be being written.
        if line.last() != Some(&b'\n') { break; }
        at += line.len() as u64;
        if !std::mem::take(&mut first) && let Some(a) = std::str::from_utf8(&line).ok().and_then(spent::of_line) && a.1 > now - WEEK { k.all.add(a); }
        line.clear();
        if line.capacity() > 8 << 20 { line = vec![]; }
    }
    k.read.insert(key, at) != Some(at)
}

/// What was used until now. The first look takes a few seconds, every other one next to nothing.
pub fn look(projects: &Path, keep: &Path, now: i64, offset: i64) -> Sums {
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    let k = kept.get_or_insert_with(|| load(keep).unwrap_or_default());
    let mut files = vec![];
    sessions(projects, 6, SystemTime::now() - Duration::from_secs(WEEK as u64), &mut files);
    let news = files.iter().filter(|(p, len)| read(k, p, *len, now)).count();
    if news > 0 {
        let there: Vec<u64> = files.iter().map(|f| spent::hash(&f.0.to_string_lossy())).collect();
        k.read.retain(|p, _| there.contains(p));
        k.all.forget_old(now);
        save(k, keep);
    }
    k.all.sums(now, offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_on_where_it_stopped() {
        let root = std::env::temp_dir().join(format!("zeiland-spent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (deep, keep) = (root.join("projects/one/two/subagents"), root.join("spent.bin"));
        std::fs::create_dir_all(&deep).unwrap();
        let now = crate::said::unix();
        let date = |t: i64| { let d = zei_brain::when::Date::from_days(t.div_euclid(86_400)); format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", d.year(), d.month(), d.day(), t / 3600 % 24, t / 60 % 60, t % 60) };
        let line = |id: &str, t: i64, n: u32| format!("{{\"type\":\"assistant\",\"message\":{{\"id\":\"{id}\",\"usage\":{{\"input_tokens\":0,\"output_tokens\":{n}}}}},\"timestamp\":\"{}\"}}\n", date(t));
        let f = deep.join("s.jsonl");
        // A month of work in many megabytes: only the last week of it counts, and it is found without reading it all.
        let filler = format!("{{\"type\":\"user\",\"pad\":\"{}\",\"timestamp\":\"", "x".repeat(90_000));
        let mut text = String::new();
        for i in 0..200 { let t = now - 30 * 86_400 + i * 30 * 432; text += &format!("{filler}{}\"}}\n", date(t)); if i % 10 == 0 { text += &line(&format!("m{i}"), t, 1000); } }
        text += &line("last", now - 60, 7);
        std::fs::write(&f, &text).unwrap();
        let first = look(&root.join("projects"), &keep, now, 0);
        assert!(first.week() > 7 && first.week() % 1000 == 7 && first.five_hours == 7, "{first:?}");
        // Half a line waits for its other half.
        let more = line("next", now - 30, 5);
        std::fs::write(&f, format!("{text}{}", &more[..40])).unwrap();
        assert_eq!(look(&root.join("projects"), &keep, now, 0), first);
        std::fs::write(&f, format!("{text}{more}")).unwrap();
        assert_eq!(look(&root.join("projects"), &keep, now, 0).week(), first.week() + 5);
        // And it is all there after a new start.
        *KEPT.lock().unwrap() = None;
        assert_eq!(load(&keep).unwrap().all.sums(now, 0).week(), first.week() + 5);
        assert_eq!(look(&root.join("projects"), &keep, now, 0).week(), first.week() + 5);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// `cargo test -p zeiland what_is_here -- --ignored --nocapture`: the real folder of this PC, numbers only.
    #[test]
    #[ignore]
    fn what_is_here() {
        let keep = std::env::temp_dir().join("zeiland-spent-look.bin");
        let _ = std::fs::remove_file(&keep);
        for _ in 0..2 { let t = std::time::Instant::now(); let s = look(&crate::agents::folder().join("projects"), &keep, crate::said::unix(), 3 * 3600); println!("{s:?} in {:?}", t.elapsed()); }
        println!("{} bytes kept", std::fs::metadata(&keep).map_or(0, |m| m.len()));
        let _ = std::fs::remove_file(&keep);
    }
}
