// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Finding files: through the index of Windows Search, or a short look around when that is off; and the ones opened last.
mod index;
mod query;
mod recent;
mod walk;

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Condvar, Mutex, atomic::{AtomicU64, Ordering::Relaxed}},
    time::{Duration, Instant, SystemTime},
};

use windows::{
    Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Profile, FOLDERID_Videos},
    core::Result,
};
use zei_core::Sink;

use crate::sys::{known_folder, lock, shell_thread, thread};
use index::Index;
use query::{Places, Query, rank};

/// A file or folder that was found.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub path: PathBuf,
    /// With its ending.
    pub name: String,
    pub folder: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
    /// Its text has the words, its name does not.
    pub by_contents: bool,
}

impl Hit {
    fn new(path: PathBuf, modified: Option<SystemTime>, size: u64, folder: bool) -> Hit {
        let name = path.file_name().map_or_else(|| path.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned());
        Hit { path, name, folder, size, modified, by_contents: false }
    }
}

#[derive(Clone, Debug)]
pub enum FilesEvent {
    /// What there is for the search with this number, the best first: the whole list each time, not only what is new.
    /// More may follow until `done`. Results of a search that has been replaced can still be under way: compare `id`.
    Found { id: u64, hits: Arc<[Hit]>, done: bool },
    /// The answer to `recent`.
    Recent(Arc<[Hit]>),
}

/// Two threads: while one is still held by the search before, the other already does the new one.
const THREADS: usize = 2;
/// Reading every name is only worth it once the typing rests.
const REST: Duration = Duration::from_millis(120);
/// An index that is off is not asked again with every letter.
const DOWN: Duration = Duration::from_secs(30);

pub struct Files { shared: Arc<Shared> }

struct Shared {
    sink: Sink<FilesEvent>,
    waiting: Mutex<Waiting>,
    wake: Condvar,
    /// The search that counts.
    current: AtomicU64,
    telling: Mutex<()>,
    down: Mutex<Option<Instant>>,
}

#[derive(Default)]
struct Waiting { job: Option<Job>, closed: bool }

struct Job { id: u64, query: Query, limit: usize }

type Found = HashMap<PathBuf, Hit>;

impl Files {
    pub fn start(sink: Sink<FilesEvent>) -> Files {
        let shared = Arc::new(Shared {
            sink, waiting: Mutex::default(), wake: Condvar::new(), current: AtomicU64::new(0), telling: Mutex::new(()), down: Mutex::new(None),
        });
        for i in 0..THREADS {
            let shared = shared.clone();
            thread(&format!("files {i}"), move || shared.work());
        }
        Files { shared }
    }

    /// Takes the place of the search before. Returns its number; `FilesEvent::Found` brings the results.
    pub fn search(&self, text: &str, limit: usize) -> u64 {
        let mut waiting = lock(&self.shared.waiting);
        let id = self.shared.current.load(Relaxed) + 1;
        self.shared.current.store(id, Relaxed);
        waiting.job = Some(Job { id, query: Query::new(text), limit });
        self.shared.wake.notify_all();
        id
    }

    /// Nobody waits for the search any more.
    pub fn cancel(&self) {
        let mut waiting = lock(&self.shared.waiting);
        self.shared.current.fetch_add(1, Relaxed);
        waiting.job = None;
        self.shared.wake.notify_all();
    }

    /// The files opened last. The answer comes as `FilesEvent::Recent`.
    pub fn recent(&self, limit: usize) {
        let shared = self.shared.clone();
        shell_thread("recent", move || (shared.sink)(FilesEvent::Recent(recent::recent(limit).into())));
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        self.cancel();
        lock(&self.shared.waiting).closed = true;
        self.shared.wake.notify_all();
    }
}

impl Shared {
    fn work(&self) {
        let folder = |ids: &[_]| ids.iter().filter_map(known_folder).collect::<Vec<_>>();
        let roots = folder(&[FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Pictures]);
        let own = [roots.clone(), folder(&[FOLDERID_Music, FOLDERID_Videos])].concat();
        let places = Places::new(&own, &known_folder(&FOLDERID_Profile).unwrap_or_default());
        // Opened now, so that the first search does not wait for it.
        let mut index = self.open();
        loop {
            let mut waiting = lock(&self.waiting);
            let job = loop {
                if waiting.closed { return; }
                match waiting.job.take() { Some(job) => break job, None => waiting = self.wake.wait(waiting).unwrap_or_else(|e| e.into_inner()) }
            };
            drop(waiting);
            let mut found = Found::new();
            if index.is_none() { index = self.open(); }
            let answered = match &index { Some(i) => self.by_index(i, &job, &places, &mut found).is_ok(), None => false };
            if !answered {
                if index.take().is_some() { *lock(&self.down) = Some(Instant::now()); }
                self.by_walking(&roots, &job, &places, &mut found);
            }
        }
    }

    fn open(&self) -> Option<Index> {
        let mut down = lock(&self.down);
        if down.is_some_and(|t| t.elapsed() < DOWN) { return None; }
        let index = Index::open().ok();
        *down = index.is_none().then(Instant::now);
        index
    }

    fn stale(&self, job: &Job) -> bool { self.current.load(Relaxed) != job.id }

    fn by_index(&self, index: &Index, job: &Job, places: &Places, found: &mut Found) -> Result<()> {
        const MANY: usize = 1000;
        let q = &job.query;
        let n = self.ask(index, q.by_words(MANY), false, job, found)?;
        // Too many to be sure the best are among them: those that begin with it for themselves.
        if n >= MANY {
            self.tell(job, found, places, false);
            self.ask(index, q.by_start(MANY / 4), false, job, found)?;
        }
        let (letters, contents) = (q.by_letters(MANY / 4), q.by_content(100));
        let all = letters.is_none() && contents.is_none();
        self.tell(job, found, places, all);
        if all || !self.rested(job) { return Ok(()); }
        self.ask(index, contents, true, job, found)?;
        self.ask(index, letters, false, job, found)?;
        self.tell(job, found, places, true);
        Ok(())
    }

    /// Puts what the index answers with the rest; how much it was. The index compares loosely, so names are checked.
    fn ask(&self, index: &Index, sql: Option<String>, contents: bool, job: &Job, found: &mut Found) -> Result<usize> {
        let Some(sql) = sql.filter(|_| !self.stale(job)) else { return Ok(0) };
        let mut n = 0;
        index.ask(&sql, |row| {
            n += 1;
            let mut hit = Hit::new(row.path, row.modified, row.size, row.folder);
            hit.by_contents = job.query.name_score(&hit.name).is_none();
            if contents || !hit.by_contents { found.entry(hit.path.clone()).or_insert(hit); }
            !self.stale(job)
        })?;
        Ok(n)
    }

    /// Waits until the typing has rested; false if there is a new search instead.
    fn rested(&self, job: &Job) -> bool {
        let waiting = lock(&self.waiting);
        drop(self.wake.wait_timeout_while(waiting, REST, |w| !w.closed && !self.stale(job)));
        !self.stale(job)
    }

    fn by_walking(&self, roots: &[PathBuf], job: &Job, places: &Places, found: &mut Found) {
        if job.query.is_empty() { return self.tell(job, found, places, true); }
        let mut told = Instant::now();
        walk::walk(roots, |hit| {
            if job.query.name_score(&hit.name).is_some() { found.insert(hit.path.clone(), hit); }
            if told.elapsed() > Duration::from_millis(100) && !found.is_empty() { self.tell(job, found, places, false); told += Duration::from_secs(1); }
            !self.stale(job)
        });
        self.tell(job, found, places, true);
    }

    /// One at a time, so that an older list cannot come after a newer one.
    fn tell(&self, job: &Job, found: &Found, places: &Places, done: bool) {
        if self.stale(job) { return; }
        let hits = rank(found, &job.query, places, SystemTime::now(), job.limit).into();
        let _turn = lock(&self.telling);
        if !self.stale(job) { (self.sink)(FilesEvent::Found { id: job.id, hits, done }); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    /// The way it goes when Windows Search is off.
    #[test]
    fn without_the_index() {
        let root = std::env::temp_dir().join(format!("zei-content-files-{}", std::process::id()));
        std::fs::create_dir_all(root.join("alt")).unwrap();
        for f in ["Şarkı sözleri.txt", "alt/eski şarkılar.txt", "alt/başka.txt"] { std::fs::write(root.join(f), "").unwrap(); }
        let (tx, rx) = channel();
        let shared = Shared {
            sink: Arc::new(move |e| { let _ = tx.send(e); }), waiting: Mutex::default(), wake: Condvar::new(), current: AtomicU64::new(3), telling: Mutex::new(()), down: Mutex::new(None),
        };
        let places = Places::new(&[], &root);
        let walk = |id, text| shared.by_walking(std::slice::from_ref(&root), &Job { id, query: Query::new(text), limit: 5 }, &places, &mut Found::new());
        walk(3, "sarki");
        let Ok(FilesEvent::Found { id: 3, hits, done: true }) = rx.try_recv() else { panic!() };
        assert_eq!(hits.iter().map(|h| h.name.as_str()).collect::<Vec<_>>(), ["Şarkı sözleri.txt", "eski şarkılar.txt"]);
        walk(2, "sarki");
        assert!(rx.try_recv().is_err(), "an old search says nothing");
        walk(3, "");
        assert!(matches!(rx.try_recv(), Ok(FilesEvent::Found { hits, done: true, .. }) if hits.is_empty()));
        // Real folders, for the time it takes.
        let t = Instant::now();
        let mut n = 0;
        walk::walk(&[FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Pictures].iter().filter_map(known_folder).collect::<Vec<_>>(), |_| { n += 1; true });
        println!("walk: {n} entries in {:?}", t.elapsed());
        assert!(t.elapsed() < Duration::from_secs(4));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Whatever this PC has, and whether its index is on or not: numbers fit, the last search is the one answered.
    #[test]
    fn the_last_search_counts() {
        let (tx, rx) = channel();
        let files = Files::start(Arc::new(move |e| { let _ = tx.send(e); }));
        let mut last = 0;
        for text in ["r", "re", "rea", "read", "readm"] { last = files.search(text, 7); }
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            let FilesEvent::Found { id, hits, done } = rx.recv_timeout(end - Instant::now()).unwrap() else { continue };
            assert!(hits.len() <= 7);
            if id == last && done { break; }
        }
        files.search("something else", 7);
        files.cancel();
        assert_eq!(files.search("", 5), last + 3);
        loop {
            let FilesEvent::Found { id, hits, done } = rx.recv_timeout(Duration::from_secs(10)).unwrap() else { continue };
            if id == last + 3 { assert!(hits.is_empty() && done); break; }
        }
        files.recent(5);
        loop { if let FilesEvent::Recent(hits) = rx.recv_timeout(Duration::from_secs(10)).unwrap() { assert!(hits.len() <= 5 && hits.iter().all(|h| h.path.is_file())); break; } }
    }
}
