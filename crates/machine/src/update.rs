// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Keeps ZeiLand current from its GitHub releases: a look shortly after the start and then every few hours (one
//! small request). A newer setup is downloaded and, at a quiet moment, run silently; it closes ZeiLand, keeps the
//! earlier choices and starts the new version. Nothing else is sent anywhere.
use std::{
    fs::{File, OpenOptions},
    io::{self, Read},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::SeqCst}, mpsc},
    time::{Duration, Instant, SystemTime},
};

use serde_json::Value;
use windows::{
    Win32::{Security::Cryptography::*, Storage::FileSystem::FILE_SHARE_READ, UI::WindowsAndMessaging::SW_SHOWNORMAL},
    core::{HSTRING, Owned},
};
use zei_core::Sink;

use crate::{elevation::shell_execute, http, os};

pub const REPOSITORY: &str = "zeigarn/ZeiLand";
pub const RELEASES_PAGE: &str = "https://github.com/zeigarn/ZeiLand/releases";
const LATEST: &str = "https://api.github.com/repos/zeigarn/ZeiLand/releases/latest";
/// What the setup is called with; it does the rest, also when it is an older or a newer one.
const SILENTLY: &str = "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART";

const FIRST_CHECK: Duration = Duration::from_secs(45); // not during sign-in, when everything else starts too
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const INSTALL_RETRY: Duration = Duration::from_secs(5 * 60);
/// For the island to show that an update is being installed, before the setup closes it.
const ANNOUNCE: Duration = Duration::from_millis(2500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State { Idle, Checking, UpToDate, Downloading, Ready, Installing, Failed }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// GitHub didn't answer, or not what was expected.
    Unreachable,
    /// The download doesn't have the SHA-256 that GitHub gives; it was thrown away.
    Damaged,
    /// Windows or the user refused to run the setup. It stays downloaded (the state is `Ready`).
    Denied,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub state: State,
    /// The version found, once there is one.
    pub latest: Option<String>,
    pub error: Option<Failure>,
    pub checked: Option<SystemTime>,
}

/// What is running now.
#[derive(Clone, Debug)]
pub struct Build {
    /// "1.0.0", or "1.0.0-dev" for one that isn't a release yet.
    pub version: String,
    /// The commit it was built from, if known.
    pub commit: Option<String>,
    /// A version that did not start here: it is not fetched again.
    pub skip: Option<String>,
}

/// What the updater has to ask the program. Called on the updater's thread.
pub struct Host {
    /// Whether restarting now would interrupt nothing: no full-screen game, nothing open or counting down.
    pub quiet: Box<dyn Fn() -> bool + Send>,
    /// Save everything: the setup is about to close the program.
    pub before_exit: Box<dyn Fn() + Send>,
}

enum Command { Reconsider, Check { install: bool } }

pub struct Updater { tell: mpsc::Sender<Command>, shared: Arc<Shared> }
struct Shared { status: Mutex<Status>, automatic: AtomicBool }

impl Updater {
    /// The first look follows 45 seconds later, if updates are `automatic`. The sink hears every change of state;
    /// `Installing` is the moment for the island to say so.
    pub fn new(build: Build, automatic: bool, host: Host, sink: Sink<Status>) -> Updater {
        let (tell, told) = mpsc::channel();
        let status = Status { state: State::Idle, latest: None, error: None, checked: None };
        let shared = Arc::new(Shared { status: Mutex::new(status), automatic: AtomicBool::new(automatic) });
        let worker = Worker { build, host, sink, shared: shared.clone(), setup: None };
        os::spawn("update", move || worker.run(told));
        Updater { tell, shared }
    }

    pub fn status(&self) -> Status { self.shared.status.lock().unwrap().clone() }

    pub fn set_automatic(&self, on: bool) {
        self.shared.automatic.store(on, SeqCst);
        let _ = self.tell.send(Command::Reconsider);
    }

    /// Looks for a newer release and downloads it; `install` also runs it right away, quiet moment or not. While it is
    /// already at it, nothing more happens.
    pub fn check(&self, install: bool) {
        if matches!(self.status().state, State::Checking | State::Downloading | State::Installing) { return; }
        let _ = self.tell.send(Command::Check { install });
    }
}

struct Setup { path: PathBuf, sha256: String }

struct Worker { build: Build, host: Host, sink: Sink<Status>, shared: Arc<Shared>, setup: Option<Setup> }

impl Worker {
    fn run(mut self, told: mpsc::Receiver<Command>) {
        let mut next: Option<Instant> = None;
        loop {
            next = self.wait().map(|t| next.unwrap_or_else(|| Instant::now() + t));
            let news = match next {
                Some(at) => told.recv_timeout(at.saturating_duration_since(Instant::now())),
                None => told.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected),
            };
            match news {
                Ok(Command::Reconsider) => continue,
                Ok(Command::Check { install }) => self.check(install),
                Err(mpsc::RecvTimeoutError::Timeout) if self.state() == State::Ready => self.install(false),
                Err(mpsc::RecvTimeoutError::Timeout) => self.check(false),
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
            next = None;
        }
    }

    fn automatic(&self) -> bool { self.shared.automatic.load(SeqCst) }
    fn state(&self) -> State { self.shared.status.lock().unwrap().state }
    fn wait(&self) -> Option<Duration> { self.automatic().then(|| until_next(&self.shared.status.lock().unwrap())) }

    fn set(&self, state: State, error: Option<Failure>) { self.change(|s| { s.state = state; s.error = error; }); }

    fn change(&self, how: impl FnOnce(&mut Status)) {
        let now = { let mut status = self.shared.status.lock().unwrap(); how(&mut status); status.clone() };
        (self.sink)(now);
    }

    fn check(&mut self, install: bool) {
        if self.state() == State::Ready && self.setup.is_some() {
            if install { self.install(true); }
            return;
        }
        // Noted also when it fails: the next try waits the full time.
        self.change(|s| { s.state = State::Checking; s.error = None; s.checked = Some(SystemTime::now()); });
        let found = match find(&self.build) {
            Ok(Some(release)) => release,
            Ok(None) => return self.set(State::UpToDate, None),
            Err(why) => return self.set(State::Failed, Some(why)),
        };
        self.change(|s| { s.state = State::Downloading; s.latest = Some(found.version.clone()); });
        match download(&found) {
            Ok(setup) => self.setup = Some(setup),
            Err(why) => return self.set(State::Failed, Some(why)),
        }
        self.set(State::Ready, None);
        if install || self.automatic() { self.install(install); }
    }

    /// Runs the downloaded setup, unless the program is busy; then it is tried again later. `force`: the user asked.
    fn install(&mut self, force: bool) {
        let Some(setup) = self.setup.as_ref().filter(|s| s.path.exists()) else {
            self.setup = None;
            return self.set(State::Idle, None);
        };
        if !force && !(self.host.quiet)() { return; }
        self.set(State::Installing, None);
        std::thread::sleep(ANNOUNCE);
        // The file has been lying in a folder any program can write to, and may run as administrator: it is held so
        // that nobody changes it from here on, and must still be the one that was downloaded.
        let held = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ.0).open(&setup.path);
        let Some(_held) = held.ok().filter(|f| sha256(f).is_ok_and(|now| now == setup.sha256)) else {
            let _ = std::fs::remove_file(&setup.path);
            self.setup = None;
            return self.set(State::Failed, Some(Failure::Damaged));
        };
        (self.host.before_exit)();
        // Elevated like ZeiLand itself (sign-in task): no prompt. Otherwise Windows asks once.
        if shell_execute(&HSTRING::from(setup.path.as_path()), SILENTLY, None, SW_SHOWNORMAL).is_none() {
            self.set(State::Ready, Some(Failure::Denied));
        }
    }
}

fn until_next(status: &Status) -> Duration {
    match status {
        // Refused: not asked for again every few minutes.
        Status { error: Some(Failure::Denied), .. } => CHECK_EVERY, Status { state: State::Ready, .. } => INSTALL_RETRY, Status { checked: Some(_), .. } => CHECK_EVERY, _ => FIRST_CHECK,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release { pub version: String, pub file: String, pub url: String, pub sha256: Option<String> }

/// The release to move to, if there is a newer one with a setup. One small request; blocks.
pub fn find(build: &Build) -> Result<Option<Release>, Failure> {
    let request = http::Request { accept: Some("application/vnd.github+json".into()), limit: 4 << 20, ..http::Request::new(LATEST) };
    match http::get(&request) {
        Ok(body) => pick(&serde_json::from_slice(&body).map_err(|_| Failure::Unreachable)?, build, is_installed()),
        Err(http::Failure::Status(404)) => Ok(None), // nothing published yet
        Err(_) => Err(Failure::Unreachable),
    }
}

/// Run from where the setup put it (its uninstaller is next to it), not from a build folder.
fn is_installed() -> bool { std::env::current_exe().is_ok_and(|exe| exe.with_file_name("unins000.exe").exists()) }

fn pick(release: &Value, build: &Build, installed: bool) -> Result<Option<Release>, Failure> {
    let tag = release["tag_name"].as_str().ok_or(Failure::Unreachable)?;
    let Some(latest) = version(tag.trim_start_matches(['v', 'V'])) else { return Ok(None) };
    if build.skip.as_deref().and_then(version) == Some(latest) { return Ok(None); }
    if !is_newer(latest, release["target_commitish"].as_str(), build, installed) { return Ok(None); }
    let assets = release["assets"].as_array().ok_or(Failure::Unreachable)?;
    // A release may still be without its setup.
    let Some((file, asset)) = assets.iter().find_map(|a| a["name"].as_str().filter(|n| is_setup(n)).map(|n| (n, a))) else { return Ok(None) };
    Ok(Some(Release {
        version: latest.map(|n| n.to_string()).join("."),
        file: file.to_owned(),
        url: asset["browser_download_url"].as_str().ok_or(Failure::Unreachable)?.to_owned(),
        // GitHub gives one for every file of a release.
        sha256: asset["digest"].as_str().and_then(|d| d.split_once(':')).filter(|(kind, _)| kind.eq_ignore_ascii_case("sha256")).map(|(_, d)| d.to_ascii_lowercase()),
    }))
}

fn is_setup(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("zeigarn-setup-") && lower.ends_with(".exe") && !name.contains(['/', '\\', ':'])
}

/// "0.6.9" or "1.0"; nothing with letters in it.
fn version(text: &str) -> Option<[u32; 3]> {
    let parts: Vec<u32> = text.split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    (2..=4).contains(&parts.len()).then(|| [parts[0], parts[1], parts.get(2).copied().unwrap_or(0)])
}

/// A higher version; or the same one built from another commit, when this copy is the installed one: a test build
/// installed before the release has the release's number, and would otherwise never be replaced by it.
fn is_newer(latest: [u32; 3], commit: Option<&str>, build: &Build, installed: bool) -> bool {
    let (number, unfinished) = match build.version.split_once(['-', '+']) { Some((n, _)) => (n, build.version.contains('-')), None => (&build.version[..], false) };
    let current = version(number).unwrap_or_default();
    if latest != current { return latest > current; }
    if unfinished { return true; }
    let (Some(built), Some(commit)) = (build.commit.as_deref(), commit) else { return false };
    installed && built.len() >= 7 && commit.len() == 40 && commit.bytes().all(|b| b.is_ascii_hexdigit())
        && !commit.to_ascii_lowercase().starts_with(&built.to_ascii_lowercase())
}

fn download(release: &Release) -> Result<Setup, Failure> {
    let folder = std::env::temp_dir().join("ZeiLand-update");
    std::fs::create_dir_all(&folder).map_err(|_| Failure::Unreachable)?;
    fetch(release, &folder.join(&release.file))
}

fn fetch(release: &Release, path: &Path) -> Result<Setup, Failure> {
    let request = http::Request { limit: 1 << 30, timeout: Duration::from_secs(30 * 60), ..http::Request::new(&release.url) };
    http::download(&request, path).map_err(|_| Failure::Unreachable)?;
    let sha256 = File::open(path).and_then(sha256).map_err(|_| Failure::Unreachable)?;
    // A damaged download is never run.
    if release.sha256.as_ref().is_some_and(|expected| *expected != sha256) {
        let _ = std::fs::remove_file(path);
        return Err(Failure::Damaged);
    }
    Ok(Setup { path: path.to_owned(), sha256 })
}

/// In lower-case hex, as GitHub writes it.
pub(crate) fn sha256(mut data: impl Read) -> io::Result<String> {
    let ok = |status: windows::Win32::Foundation::NTSTATUS| status.ok().map_err(io::Error::other);
    let mut digest = [0u8; 32];
    unsafe {
        let mut hash = BCRYPT_HASH_HANDLE::default();
        ok(BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &mut hash, None, None, 0))?;
        let hash = Owned::new(hash);
        let mut part = vec![0u8; 256 << 10];
        loop {
            let got = data.read(&mut part)?;
            if got == 0 { break; }
            ok(BCryptHashData(*hash, &part[..got], 0))?;
        }
        ok(BCryptFinishHash(*hash, &mut digest, 0))?;
    }
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn build(version: &str, commit: Option<&str>) -> Build { Build { version: version.into(), commit: commit.map(Into::into), skip: None } }

    #[test]
    fn versions() {
        assert_eq!([version("0.6.9"), version("1.0"), version("1.2.3.4")], [Some([0, 6, 9]), Some([1, 0, 0]), Some([1, 2, 3])]);
        assert_eq!([version("1"), version("1.0.0-beta"), version(""), version("1..2")], [None; 4]);
        let newer = |latest, now| is_newer(version(latest).unwrap(), None, &build(now, None), false);
        assert!(newer("0.6.10", "0.6.9") && newer("1.0.0", "1.0.0-dev") && newer("1.0.0", "0.9.9"));
        assert!(!newer("0.6.9", "0.6.9") && !newer("0.6.9", "1.0.0-dev") && !newer("1.0.0", "1.0.0"));
    }

    #[test]
    fn a_test_build_gives_way_to_its_release() {
        let release = "e2af477c0d1b2a3948576a5b4c3d2e1f00112233";
        let newer = |built: Option<&str>, target: &str, installed| is_newer([0, 6, 9], Some(target), &build("0.6.9", built), installed);
        assert!(newer(Some("7834057"), release, true));
        assert!(!newer(Some("7834057"), release, false), "not the installed copy");
        assert!(!newer(Some("E2AF477"), release, true), "the release itself");
        assert!(!newer(None, release, true) && !newer(Some("7834057"), "main", true));
    }

    #[test]
    fn choosing_a_release() {
        let release = json!({ "tag_name": "v1.2.0", "target_commitish": "main", "assets": [
            { "name": "notes.txt", "browser_download_url": "https://example.org/notes.txt" },
            { "name": "ZEIGARN-Setup-1.2.0.exe", "browser_download_url": "https://example.org/s.exe", "digest": "sha256:ABCD" },
        ] });
        let found = pick(&release, &build("1.1.9", None), true).unwrap().unwrap();
        assert_eq!((found.version.as_str(), found.file.as_str(), found.sha256.as_deref()), ("1.2.0", "ZEIGARN-Setup-1.2.0.exe", Some("abcd")));
        assert_eq!(pick(&release, &build("1.2.0", None), true), Ok(None));
        assert_eq!(pick(&json!({ "tag_name": "v9.0.0", "assets": [] }), &build("1.0.0", None), true), Ok(None), "no setup yet");
        assert_eq!(pick(&json!({ "tag_name": "nightly", "assets": [] }), &build("1.0.0", None), true), Ok(None));
        assert_eq!(pick(&json!({ "message": "rate limit" }), &build("1.0.0", None), true), Err(Failure::Unreachable));
        assert!(!is_setup(r"ZEIGARN-Setup-..\..\x.exe") && !is_setup("other.exe"));
    }

    /// A small official file (one of PawnIO's modules is taken from it) through GitHub's redirects:
    /// `cargo test -- --ignored`.
    #[test]
    #[ignore = "downloads 80 KB"]
    fn downloading() {
        let mut release = Release {
            version: String::new(), file: String::new(),
            url: "https://github.com/namazso/PawnIO.Modules/releases/download/0.2.12/release_0_2_12.zip".into(),
            sha256: Some("09698897ce19b92f1043a2e322cfcf0b1fe823e0b576971b178a65244fb0af9d".into()),
        };
        let path = std::env::temp_dir().join(format!("zei-machine-test-{}.zip", std::process::id()));
        let setup = fetch(&release, &path).unwrap();
        assert_eq!(std::fs::metadata(&setup.path).unwrap().len(), 83556);
        // Held as before running it, it can be read by others but no longer changed.
        let held = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ.0).open(&path).unwrap();
        assert_eq!((sha256(&held).unwrap(), OpenOptions::new().write(true).open(&path).is_err()), (setup.sha256, true));
        drop(held);
        release.sha256 = Some("00".into());
        assert_eq!(fetch(&release, &path).err(), Some(Failure::Damaged));
        assert!(!path.exists());
    }

    #[test]
    fn waiting() {
        let mut s = Status { state: State::Idle, latest: None, error: None, checked: None };
        assert_eq!(until_next(&s), FIRST_CHECK);
        (s.state, s.checked) = (State::Failed, Some(SystemTime::now()));
        assert_eq!(until_next(&s), CHECK_EVERY);
        s.state = State::Ready;
        assert_eq!(until_next(&s), INSTALL_RETRY);
    }

    #[test]
    fn hashing() {
        assert_eq!(sha256(&b"abc"[..]).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(sha256(&b""[..]).unwrap(), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    }
}
