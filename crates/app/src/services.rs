// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Everything ZeiLand listens to (sound, network, devices, the machine) and what it can do about it. The parts keep a
//! plain picture of the state here; what has been turned off in the settings is not started at all.
use std::{path::PathBuf, cell::RefCell, rc::Rc, sync::Arc, time::{Duration, Instant}};

use windows::Win32::{Foundation::*, UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*}};
use zei_audio::{Audio, AudioEvent, Device, Microphone, MixerApp, Player, PlayerCommand, PrivacyState, Volume};
use zei_content::{Access, Bin, BinState, Clipboard, ClipboardEvent, Files, FilesEvent, Item, Limits, Notification, NotificationEvent, Notifications, Screenshot, ScreenshotEvent, Screenshots};
use zei_core::{Settings, rgb, settings::SceneKind};
use zei_devices::{Bluetooth, Brightness, Downloads, Drives, LockKeys, Wifi, Wireless, bluetooth, brightness, downloads, drives, lock_keys, wifi, wireless};
use zei_gfx::icon;
use zei_shell::keys::Combo;
use zei_machine::{appearance, assistant, elevation, power, processes, stats, update};

use crate::{cx::{Action, At, Cx, Panel}, find::{self, Hit, Mode}, island::{Face, Notice}, menu::Menu, tr, ui::Touch, widgets::*};

pub enum News {
    Sound(AudioEvent), Look(appearance::Event), Power(power::Event), Stats(stats::Stats), Apps(processes::Event),
    Wifi(wifi::Event), Bluetooth(bluetooth::Event), Brightness, Wireless(wireless::Event),
    Download(downloads::Finished), Drive(drives::Event), Key(lock_keys::Pressed),
    Clip(ClipboardEvent), Shot(ScreenshotEvent), Note(NotificationEvent), File(FilesEvent), Bin(BinState),
    Update(update::Status), Zei(assistant::Event), Night(bool), Quiet(bool), Words(Option<String>),
    /// The pictures in the folder of wallpapers; the folder the user chose, and whether to show the first at once.
    Walls(String, Arc<[PathBuf]>), WallFolder(PathBuf, bool), /** What was on the screens before ours; none: somebody chose another picture since. */ WallsBefore(Option<Vec<String>>),
    /// The limits of AI plans in files of this computer; those of one address; what was done on GitHub; what another program says.
    Plans(Vec<zei_brain::limits::Plan>), Plan(String, Option<zei_brain::limits::Plan>), Work(String, Vec<zei_brain::github::Day>), Said(crate::said::Said), Agents(crate::agents::State, bool), Spent(Option<zei_brain::spent::Sums>),
}

pub type Post = Arc<dyn Fn(News) + Send + Sync>;

/// What wants the messages of the hidden window while they are being told: some point at things that are gone afterwards.
#[derive(Default)]
pub struct Ears {
    drives: RefCell<Option<Drives>>, keys: RefCell<Option<LockKeys>>, brightness: RefCell<Option<Brightness>>, power: RefCell<Option<power::Power>>,
}

impl Ears {
    pub fn message(&self, m: u32, w: usize, l: isize) {
        if let Ok(d) = self.drives.try_borrow() && let Some(d) = &*d { d.message(m, w, l); }
        if let Ok(k) = self.keys.try_borrow() && let Some(k) = &*k { k.message(m, w, l); }
        if let Ok(b) = self.brightness.try_borrow() && let Some(b) = &*b { b.message(m, w, l); }
        if let Ok(mut p) = self.power.try_borrow_mut() && let Some(p) = &mut *p { p.message(m, WPARAM(w), LPARAM(l)); }
    }
}

/// A countdown or a stopwatch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timer { pub length: Option<Duration>, since: Instant, before: Duration, pub paused: bool }

impl Timer {
    pub fn new(length: Option<Duration>) -> Timer { Timer { length, since: Instant::now(), before: Duration::ZERO, paused: false } }
    pub fn run(&self) -> Duration { self.before + if self.paused { Duration::ZERO } else { self.since.elapsed() } }
    pub fn left(&self) -> Option<Duration> { self.length.map(|l| l.saturating_sub(self.run())) }
    pub fn over(&self) -> bool { self.left() == Some(Duration::ZERO) }
    pub fn pause(&mut self) { self.before = self.run(); self.since = Instant::now(); self.paused = !self.paused; }
    pub fn add(&mut self, d: Duration) { if let Some(l) = &mut self.length { *l += d; } }
    /// For the disk: how long, and when it began by the clock, or how far it was if it stands still.
    fn line(&self, now: u128) -> String {
        let run = self.run().as_millis();
        format!("{} {}", self.length.map_or("-".into(), |l| l.as_millis().to_string()), if self.paused { format!("at {run}") } else { format!("since {}", now.saturating_sub(run)) })
    }
    /// Goes on as if we had been there all along. One that ran out long ago is no news any more.
    fn read(line: &str, now: u128) -> Option<Timer> {
        let [length, how, n] = line.split_whitespace().collect::<Vec<_>>()[..] else { return None };
        let length = if length == "-" { None } else { Some(Duration::from_millis(length.parse().ok()?)) };
        let (n, paused) = (n.parse::<u128>().ok()?, how == "at");
        let run = Duration::from_millis(if paused { n } else { now.saturating_sub(n) } as u64);
        if length.is_some_and(|l| run > l + Duration::from_secs(3600)) || run > Duration::from_secs(7 * 86_400) { return None; }
        Some(Timer { length, since: Instant::now(), before: run, paused })
    }
    pub fn text(&self) -> String {
        // A countdown shows the second it is in: five minutes begin with 5:00.
        let s = match self.left() { Some(l) => l.as_secs_f64().ceil() as u64, None => self.run().as_secs() };
        span(s)
    }
}

pub fn span(s: u64) -> String { if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) } }

pub struct Services {
    /// Plays on the test stage: everything here is made up and nothing is done.
    pub stage: bool,
    post: Post,
    window: isize,
    pub ears: Rc<Ears>, /** Our own hook hears the keys, or a game has them. */ watched: bool, /** A game runs. */ playing: bool,

    audio: Option<Audio>,
    pub volume: Volume, pub mic: Microphone, pub outputs: Arc<[Device]>, pub inputs: Arc<[Device]>, pub mixer: Arc<[MixerApp]>,
    pub players: Arc<[Arc<Player>]>, pub player: Option<Arc<Player>>, pub privacy: PrivacyState,
    metering: Option<Instant>,

    pub power: power::Status, pub mode: Option<power::Mode>,
    watcher: Option<appearance::Watcher>,
    pub look: Option<appearance::Look>, pub night: Option<bool>, pub quiet: Option<bool>,

    sampler: Option<stats::Sampler>, sampling: Option<Instant>, pub stats: Option<stats::Stats>,
    monitor: Option<processes::Monitor>, watching: Option<Instant>, pub heavy: Option<(Vec<processes::App>, stats::Memory)>,

    wifi: Option<Wifi>, pub net: wifi::State, scanned: Option<Instant>,
    bluetooth: Option<Bluetooth>, pub blue: bluetooth::State, pub failed: Option<(String, Instant)>,
    pub monitors: Vec<brightness::Monitor>,
    wireless: Option<Wireless>, pub air: Vec<wireless::Device>,
    downloads: Option<Downloads>,
    clipboard: Option<Clipboard>, pub clips: Arc<[Arc<Item>]>,
    shots: Option<Screenshots>, shot: Option<Screenshot>,
    pub planned: Option<Planned>,
    notes: Option<Notifications>, pub notifications: Arc<[Arc<Notification>]>, pub notes_access: Access,
    files: Option<Files>, looking: (String, u64), found: Arc<[zei_content::Hit]>, news: bool,
    bin: Option<Bin>, pub bin_state: BinState,
    data: std::path::PathBuf,
    zei: Option<assistant::Link>,
    pub updater: Option<update::Updater>,
    pub walls: (String, Arc<[PathBuf]>), /** Which of ours was put up last: the day? */ pub own_day: Option<bool>, pub plans: crate::plans::Plans, pub work: crate::github::Work, /** Whether Claude Code tells us something, once asked. */ pub agents: Option<crate::agents::State>,
    pub timer: Option<Timer>, /** As it stands on the disk. */ timer_kept: Option<Timer>, pub rung: Option<Instant>,
    /// The microphone key as registered now.
    mic_key: String,
    /// Asked for by a password: the network's name, and that the last one was wrong.
    pub password: Option<(String, bool)>,
}

impl Services {
    pub fn start(settings: &Settings, stage: bool, data: std::path::PathBuf, post: impl Fn(News) + Send + Sync + Clone + 'static) -> Services {
        let post: Post = Arc::new(post);
        let mut s = Services {
            stage, post, window: 0, ears: Rc::default(), watched: false, playing: false, audio: None, volume: Volume::default(), mic: Microphone::default(), outputs: Arc::new([]), inputs: Arc::new([]),
            mixer: Arc::new([]), players: Arc::new([]), player: None, privacy: PrivacyState::default(), metering: None,
            power: power::Status::default(), mode: None, watcher: None, look: None, night: None, quiet: None, sampler: None, sampling: None, stats: None, monitor: None, watching: None,
            heavy: None, wifi: None, net: wifi::State::default(), scanned: None, bluetooth: None, blue: bluetooth::State::default(), failed: None, monitors: vec![], wireless: None, air: vec![],
            downloads: None, clipboard: None, clips: Arc::new([]), shots: None, shot: None, planned: None, notes: None, notifications: Arc::new([]), notes_access: Access::Unknown,
            files: None, looking: (String::new(), 0), found: Arc::new([]), news: false, bin: None, bin_state: BinState::default(), data, zei: None, updater: None, own_day: None, walls: (String::new(), Arc::new([])), plans: Default::default(), work: Default::default(), agents: None, timer: None, timer_kept: None, rung: None, mic_key: String::new(), password: None,
        };
        if stage { crate::script::pretend_services(&mut s); return s; }
        s.audio = Some(Audio::start(s.sink(News::Sound)));
        s.watcher = appearance::Watcher::new(s.sink(News::Look)).ok();
        s.wifi = Some(Wifi::start(s.sink(News::Wifi)));
        s.bluetooth = Some(Bluetooth::start(s.sink(News::Bluetooth)));
        s.notes = Some(Notifications::start(s.sink(News::Note)));
        s.bin = Some(Bin::start(s.sink(News::Bin)));
        s.power = power::status();
        s.mode = power::mode();
        s.zei = assistant::Link::new(env!("CARGO_PKG_VERSION"), s.sink(News::Zei)).ok();
        s.apply(settings);
        s
    }

    pub fn mail(&self) -> Post { self.post.clone() }
    fn sink<E: 'static>(&self, make: impl Fn(E) -> News + Send + Sync + 'static) -> zei_core::Sink<E> { let post = self.post.clone(); Arc::new(move |e| post(make(e))) }

    /// The hidden window stands: what needs its messages can start.
    pub fn attach(&mut self, window: isize, settings: &Settings) {
        self.window = window;
        if self.stage { return; }
        let ears = self.ears.clone();
        crate::host::hear(window, move |m, w, l| ears.message(m, w, l));
        let mut p = power::Power::new(self.sink(News::Power));
        p.attach(HWND(window as _));
        *self.ears.power.borrow_mut() = Some(p);
        *self.ears.brightness.borrow_mut() = Some(Brightness::start(self.sink(|_| News::Brightness)));
        self.apply(settings);
    }

    /// While a game runs, what a guard against cheats may take amiss is left alone: the driver for the temperature, and
    /// asking the receivers of wireless devices.
    /// Says whether that is news.
    pub fn beside_a_game(&mut self, yes: bool, s: &Settings) -> bool {
        if std::mem::replace(&mut self.playing, yes) == yes || self.stage { return false; }
        if let Some(p) = &self.sampler { p.set_parts(self.parts(s)); }
        if let Some(w) = &self.wireless { w.rest(yes); }
        true
    }
    fn parts(&self, s: &Settings) -> stats::Parts { stats::Parts { gpu: s.show_gpu || s.bar_graphics, cpu_temperature: s.wants_cpu_temperature() && !self.playing, network: true, disk: true } }

    /// Whether the raw keyboard is left alone: the hook for our own keys tells of the lock keys then (and would not be heard
    /// beside the raw input), or the keys are a game's.
    pub fn keys_are_watched(&mut self, yes: bool) {
        if std::mem::replace(&mut self.watched, yes) != yes && let Some(k) = &*self.ears.keys.borrow() { k.raw(!yes); }
    }
    pub fn lock_key(&self, code: u16) { if let Some(k) = &*self.ears.keys.borrow() { k.let_go(code); } }

    /// Starts and stops what the settings want or no longer want.
    pub fn apply(&mut self, s: &Settings) {
        if self.stage { return; }
        if let Some(a) = &self.audio { a.hide_players(s.hidden_media_apps.clone()); a.watch_privacy(s.show_privacy_indicators || s.show_calls); }
        if self.window != 0 {
            if s.show_drives != self.ears.drives.borrow().is_some() { *self.ears.drives.borrow_mut() = s.show_drives.then(|| Drives::start(self.sink(News::Drive))); }
            if s.show_lock_keys != self.ears.keys.borrow().is_some() {
                let keys = s.show_lock_keys.then(|| LockKeys::start(self.sink(News::Key)));
                if let Some(k) = &keys { k.attach(self.window); if self.watched { k.raw(false); } }
                if let Some(old) = self.ears.keys.replace(keys) && !s.show_lock_keys { old.attach(0); }
            }
            self.set_mic_key(&s.mic_mute_hotkey);
        }
        if s.show_downloads != self.downloads.is_some() { self.downloads = s.show_downloads.then(|| Downloads::start(self.sink(News::Download))); }
        if s.show_wireless_devices != self.wireless.is_some() {
            self.wireless = s.show_wireless_devices.then(|| Wireless::start(self.sink(News::Wireless)));
            if let Some(w) = &self.wireless { w.rest(self.playing); w.enable(true); }
            self.air.clear();
        }
        let limits = Limits { count: s.clipboard_keep as usize, pictures: s.clipboard_pictures, ..Limits::default() };
        if s.clipboard != self.clipboard.is_some() {
            self.clipboard = s.clipboard.then(|| Clipboard::start(self.data.join("clipboard"), limits, self.sink(News::Clip)));
            if self.clipboard.is_none() { self.clips = Arc::new([]); }
        } else if let Some(c) = &self.clipboard { c.set_limits(limits); }
        if s.show_screenshots != self.shots.is_some() { self.shots = s.show_screenshots.then(|| Screenshots::start(self.sink(News::Shot))); }
        if !s.search_files { self.files = None; }
        if let Some(w) = &self.wireless { w.watch_connections(s.announce_wireless_connections); }
        let parts = self.parts(s);
        match &self.sampler { Some(p) => p.set_parts(parts), None => self.sampler = Some(stats::Sampler::new(parts, self.sink(News::Stats))) }
        if let Some(u) = &self.updater { u.set_automatic(s.auto_update); }
    }

    /// Starts the updater: it asks through `quiet` whether now is a good moment.
    pub fn watch_updates(&mut self, automatic: bool, quiet: impl Fn() -> bool + Send + 'static) {
        if self.stage { return; }
        let build = update::Build { version: env!("CARGO_PKG_VERSION").into(), commit: option_env!("ZEILAND_COMMIT").map(Into::into), skip: crate::start::went_back() };
        self.updater = Some(update::Updater::new(build, automatic, update::Host { quiet: Box::new(quiet), before_exit: Box::new(|| {}) }, self.sink(News::Update)));
    }

    // ---- What a view needs only while it is seen: it asks with every frame, and a while after the last asking it ends ----

    pub fn want_stats(&mut self) { if self.sampling.replace(Instant::now()).is_none() && let Some(s) = &self.sampler { s.begin(); } }
    pub fn want_apps(&mut self) {
        if self.stage { return; }
        if self.watching.replace(Instant::now()).is_none() { self.monitor.get_or_insert_with(|| { let post = self.post.clone(); processes::Monitor::new(Arc::new(move |e| post(News::Apps(e)))) }).begin(6); }
    }
    pub fn peaks(&mut self) -> [f32; 2] {
        let mut out = [0.0; 2];
        if let Some(a) = &self.audio { if self.metering.replace(Instant::now()).is_none() { a.meter_on(); } a.peaks(&mut out); }
        else if self.stage { out = [0.4, 0.5]; }
        out
    }

    /// Ends what nobody looked at for a while and says when to look again.
    pub fn tick(&mut self) -> Option<Instant> {
        let mut next: Option<Instant> = None;
        let mut due = |since: &mut Option<Instant>, ms: u64| -> bool {
            let Some(t) = *since else { return false };
            let end = t + Duration::from_millis(ms);
            if end <= Instant::now() { *since = None; return true; }
            next = Some(next.map_or(end, |n| n.min(end)));
            false
        };
        if due(&mut self.sampling, 2500) { if let Some(s) = &self.sampler { s.end(); } self.stats = None; }
        if due(&mut self.watching, 4500) { if let Some(m) = &self.monitor { m.end(); } self.heavy = None; }
        if due(&mut self.metering, 400) && let Some(a) = &self.audio { a.meter_off(); }
        next
    }

    // ---- Sound ----

    pub fn set_volume(&mut self, v: f32) { self.volume.level = v; if v > 0.0 { self.volume.muted = false; } if let Some(a) = &self.audio { a.set_volume(v); } }
    pub fn nudge(&self, by: f32) { if let Some(a) = &self.audio { a.nudge(by); } }
    pub fn toggle_sound(&self) { if let Some(a) = &self.audio { a.toggle_muted(); } }
    pub fn toggle_mic(&self) { if let Some(a) = &self.audio { a.toggle_microphone(); } }
    pub fn use_device(&self, id: &str) { if let Some(a) = &self.audio { a.set_default(id); } }
    pub fn set_app_volume(&self, id: &str, v: f32) { if let Some(a) = &self.audio { a.set_app_volume(id, v); } }
    pub fn set_app_muted(&self, id: &str, m: bool) { if let Some(a) = &self.audio { a.set_app_muted(id, m); } }
    pub fn play(&self, c: PlayerCommand) { if let (Some(a), Some(p)) = (&self.audio, &self.player) { a.control(p.id, c); } }

    pub fn play_on(&self, player: u32, c: PlayerCommand) { if let Some(a) = &self.audio { a.control(player, c); } }

    // ---- Network, Bluetooth, screens, drives ----

    pub fn set_wifi(&mut self, on: bool) { self.net.power = if on { wifi::Power::On } else { wifi::Power::Off }; if let Some(w) = &self.wifi { w.set_power(on); } }
    pub fn set_bluetooth(&mut self, on: bool) { self.blue.power = if on { bluetooth::Power::On } else { bluetooth::Power::Off }; if let Some(b) = &self.bluetooth { b.set_power(on); } }
    pub fn connect(&self, id: &str, on: bool) { if let Some(b) = &self.bluetooth { if on { b.connect(id) } else { b.disconnect(id) } } }
    /// While the list of networks is open; Windows is asked again only now and then.
    pub fn scan_wifi(&mut self) { if self.scanned.is_none_or(|t| t.elapsed().as_secs() >= 14) { self.scanned = Some(Instant::now()); if let Some(w) = &self.wifi { w.scan(); } } }
    pub fn join(&mut self, n: &wifi::Network) {
        if n.connected { if let Some(w) = &self.wifi { w.disconnect(); } return; }
        if n.lock == wifi::Lock::Password && !n.known { self.password = Some((n.ssid.clone(), false)); return; }
        self.password = None;
        if let Some(w) = &self.wifi { w.connect(&n.ssid, None); }
    }
    pub fn join_with(&mut self, ssid: &str, password: &str) { if let Some(w) = &self.wifi { w.connect(ssid, Some(password)); } }
    pub fn read_brightness(&self) { if let Some(b) = &*self.ears.brightness.borrow() { b.refresh(); } }
    pub fn set_brightness(&mut self, id: &str, percent: u8) {
        if let Some(m) = self.monitors.iter_mut().find(|m| m.id == id) { m.percent = percent; }
        if let Some(b) = &*self.ears.brightness.borrow() { b.set(id, percent); }
    }
    /// Copies a picture the user took, and saves it if asked to.
    pub fn keep_picture(&self, px: zei_core::Pixels, save: bool) {
        if self.stage { if let Some(f) = std::env::var_os("ZEILAND_KEEP") { let _ = zei_gfx::save_png(&px, f.as_ref()); } return; }
        { zei_content::take(px, save.then(|| tr("Ekran görüntüsü", "Screenshot").to_owned()), self.sink(News::Shot)); }
    }
    pub fn read_words(&self, px: zei_core::Pixels) { if !self.stage { let post = self.post.clone(); zei_content::read_text(px, move |t| post(News::Words(t))); } }
    pub fn eject(&self, root: &str) { if let Some(d) = &*self.ears.drives.borrow() { d.eject(root); } }
    pub fn refresh_air(&self) { if let Some(w) = &self.wireless { w.refresh_if_stale(); } }
    pub fn close_app(&self, app: &processes::App) { if let Some(m) = &self.monitor { if app.closing || !app.has_window { m.end_task(app); } else { m.close(app); } } }
    pub fn answer_zei(&self, r: assistant::Reply) { if let Some(z) = &self.zei { z.send(r); } }

    /// Percent of the default output if it is a Bluetooth device.
    pub fn output(&self) -> Option<&Device> { self.outputs.iter().find(|d| d.default) }

    // ---- Clipboard, notifications, the bin ----

    pub fn paste(&self, id: u64, window: isize, plain: bool) { if let Some(c) = &self.clipboard { if is_guarded(window) { c.copy(id, plain); } else { c.paste(id, window, plain); } } }
    pub fn copy_clip(&self, id: u64) { if let Some(c) = &self.clipboard { c.copy(id, false); } }
    pub fn pin_clip(&self, id: u64, on: bool) { if let Some(c) = &self.clipboard { c.pin(id, on); } }
    pub fn forget_clip(&self, id: u64) { if let Some(c) = &self.clipboard { c.remove(id); } }
    pub fn clear_clips(&self) { if let Some(c) = &self.clipboard { c.clear(false); } }
    /// An open search asks again.
    pub fn found_new(&mut self) { self.news = true; }
    pub fn notes(&self) -> Option<&Notifications> { self.notes.as_ref() }

    // ---- The microphone key ----

    /// Registers it anew; false when another program has it.
    pub fn set_mic_key(&mut self, keys: &str) -> bool {
        if self.mic_key == keys { return true; }
        let window = Some(HWND(self.window as _));
        unsafe { let _ = UnregisterHotKey(window, MIC_KEY); }
        self.mic_key = keys.to_owned();
        let Some((held, key)) = Combo::parse(keys).map(|c| c.windows()) else { return keys.is_empty() };
        unsafe { RegisterHotKey(window, MIC_KEY, held | MOD_NOREPEAT, key).is_ok() }
    }
}

pub const MIC_KEY: i32 = 0x5A4D;

// ---- What came in ----

/// Takes over what a part told. True when something on screen may have changed.
pub fn heard(cx: &mut Cx, news: News) -> bool {
    match news {
        News::Sound(e) => return sound(cx, e),
        News::Look(e) => match e {
            appearance::Event::Look(l) => { cx.services.look = Some(l); cx.pick_theme(!l.dark_system); }
            appearance::Event::NightLight(n) => cx.services.night = n,
            appearance::Event::DoNotDisturb(q) => cx.services.quiet = q,
        },
        News::Plans(all) => crate::plans::heard(cx, all),
        News::Spent(s) => (cx.services.plans.spent, cx.services.plans.looked) = (s, true),
        News::Plan(from, p) => crate::plans::heard_one(cx, from, p),
        News::Work(name, days) => crate::github::heard(cx, name, days),
        News::Said(s) => crate::said::heard(cx, s),
        News::Agents(a, ok) => {
            cx.services.agents = Some(a);
            if !ok { cx.island.tell(Notice::long("agents", Face::Glyph(icon::WARNING_CIRCLE, ORANGE), tr("Ayar dosyası anlaşılamadı", "The settings file makes no sense to us")).sub(tr("Claude Code'un dosyasına dokunulmadı", "The file of Claude Code was left alone")).seconds(6.0)); }
        }
        News::Walls(f, all) => crate::walls::heard(cx, f, all),
        News::WallsBefore(Some(b)) => { cx.settings.walls_before = b; cx.save(); }
        News::WallsBefore(None) => { cx.settings.own_wall = Default::default(); cx.save(); }
        News::WallFolder(f, then_next) => { cx.settings.wall_folder = Some(f.to_string_lossy().into_owned()); cx.save(); if then_next { crate::walls::next(cx); } else { crate::walls::want(cx); } }
        News::Night(ok) => if !ok { cx.services.night = None; },
        News::Quiet(ok) => if !ok { cx.services.quiet = None; },
        News::Power(e) => {
            let (power::Event::Source(p) | power::Event::Percent(p) | power::Event::Low(p)) = e;
            cx.services.power = p;
            if cx.settings.show_power && p.battery && !matches!(e, power::Event::Percent(_)) {
                let low = matches!(e, power::Event::Low(_));
                let title = if low { tr("Pil azaldı", "Battery low") } else if p.mains { tr("Şarj oluyor", "Charging") } else { tr("Pilden çalışıyor", "On battery") };
                cx.island.tell(Notice { battery: Some((p.percent, p.mains)), ..Notice::short("power", Face::Battery(p.percent, p.mains), title) });
            }
        }
        News::Stats(s) => cx.services.stats = Some(s),
        News::Apps(processes::Event::List { apps, memory }) => cx.services.heavy = Some((apps, memory)),
        News::Apps(processes::Event::Gone { title, freed, .. }) => cx.island.freed(title, freed),
        News::Wifi(e) => {
            if let Some(w) = &cx.services.wifi { cx.services.net = w.state(); }
            match e {
                wifi::Event::Changed => {}
                wifi::Event::Refused => radio_refused(cx, "wifi", icon::WIFI_X, "Wi‑Fi"),
                wifi::Event::Stopped => cx.island.tell(Notice::long("wifi", Face::Glyph(icon::WIFI_X, ORANGE), tr("Wi‑Fi kapatıldı", "Wi‑Fi is off")).sub(tr("Yeniden başlatınca kendiliğinden açılır", "Restarting the PC turns it on again"))),
                wifi::Event::Joined(_) => cx.services.password = None,
                wifi::Event::Failed(name, wifi::Failure::NeedsPassword) => cx.services.password = Some((name, false)),
                wifi::Event::Failed(name, wifi::Failure::WrongPassword) => cx.services.password = Some((name, true)),
                wifi::Event::Failed(name, why) => {
                    let why = match why { wifi::Failure::NeedsAccount => tr("Bu ağ hesap istiyor", "This network wants an account"), wifi::Failure::OutOfReach => tr("Ağ erişim dışında", "Out of reach"), _ => tr("Bağlanılamadı", "Could not connect") };
                    cx.island.tell(Notice { sub: why.into(), ..Notice::short("wifi", Face::Glyph(icon::WIFI_X, ORANGE), name) });
                }
            }
        }
        News::Bluetooth(e) => {
            if let Some(b) = &cx.services.bluetooth { cx.services.blue = b.state(); }
            match e {
                bluetooth::Event::Failed(id) => cx.services.failed = Some((id, Instant::now())),
                bluetooth::Event::Refused => radio_refused(cx, "bluetooth", icon::BLUETOOTH, "Bluetooth"),
                // Sound devices are told by the sound part, with the battery.
                bluetooth::Event::Connection(d) if cx.settings.show_bluetooth && !matches!(d.kind, bluetooth::Kind::Headphones | bluetooth::Kind::Speaker) => device_notice(cx, blue_icon(d.kind), d.name, d.connected, d.battery),
                _ => {}
            }
        }
        News::Brightness => { let list = cx.services.ears.brightness.borrow().as_ref().map(|b| b.list()); if let Some(l) = list { cx.services.monitors = l; } }
        News::Wireless(e) => {
            if let Some(w) = &cx.services.wireless { cx.services.air = w.devices(); }
            if let wireless::Event::Device { device, before, settled } = e && !cx.settings.hidden_wireless_devices.contains(&device.id) {
                let was = before.as_ref();
                let glyph = air_icon(device.kind);
                let name = if device.name.is_empty() { air_name(device.kind).into() } else { device.name.clone() };
                if settled && cx.settings.announce_wireless_connections && was.map_or(device.connected, |b| b.connected != device.connected) {
                    device_notice(cx, glyph, name, device.connected, device.battery);
                } else if let (Some(now), Some(Some(old)), false) = (device.battery, was.map(|b| b.battery), device.charging) && [20, 10].iter().any(|l| old > *l && now <= *l) {
                    cx.island.tell(Notice { sub: tr("Pil azaldı", "Battery low").into(), battery: Some((now, false)), ..Notice::long("device", Face::Glyph(glyph, RED), name) });
                }
            }
        }
        News::Download(f) => {
            let name = f.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let (open, show) = (f.path.clone(), f.path.clone());
            cx.island.tell(Notice::long("file", Face::File(f.path.to_string_lossy().into_owned()), name).sub(format!("{} · {}", tr("İndirildi", "Downloaded"), bytes(f.size))).file(&f.path)
                .button(tr("Aç", "Open"), move |cx| cx.act(Action::Open(open.to_string_lossy().into_owned()))).button(tr("Klasör", "Folder"), move |cx| cx.act(Action::Reveal(show.clone()))).seconds(6.0));
        }
        News::Drive(e) => match e {
            drives::Event::Arrived(d) => {
                let (open, out) = (d.root.clone(), d.root.clone());
                let letter = d.root.trim_end_matches('\\').to_owned();
                let name = if d.label.is_empty() { tr("USB sürücü", "USB drive").to_owned() } else { d.label.clone() };
                let mut n = Notice::long("drive", Face::Glyph(icon::USB, accent()), format!("{name} ({letter})")).sub(format!("{} {}", bytes(d.free), tr("boş", "free"))).seconds(6.0)
                    .button(tr("Aç", "Open"), move |cx| cx.act(Action::Open(open.clone())));
                if d.can_eject { n = n.button(tr("Çıkar", "Eject"), move |cx| cx.services.eject(&out)); }
                cx.island.tell(n);
            }
            drives::Event::Ejected(_, how) => {
                let (text, c) = match how { drives::Ejected::Done => (tr("Güvenle çıkarabilirsin", "Safe to remove"), GREEN), drives::Ejected::InUse => (tr("Sürücüde açık dosya var", "A file on it is open"), ORANGE), drives::Ejected::Failed => (tr("Çıkarılamadı", "Could not eject"), RED) };
                cx.island.tell(Notice::short("drive", Face::Glyph(icon::EJECT, c), text));
            }
            _ => {}
        },
        News::Key(k) => {
            let name = match k.key { lock_keys::Key::CapsLock => "Caps Lock", lock_keys::Key::NumLock => "Num Lock" };
            cx.island.tell(Notice { seconds: 1.5, ..Notice::short("key", Face::Glyph(if k.key == lock_keys::Key::CapsLock { icon::TEXT_AA } else { icon::NUMPAD }, if k.on { GREEN } else { rgb(0x8E8E93) }), format!("{name} {}", if k.on { tr("açık", "on") } else { tr("kapalı", "off") })) });
        }
        News::Update(s) => {
            if s.state == update::State::Installing { cx.island.tell(Notice::short("update", Face::Glyph(icon::ARROWS_CLOCKWISE, accent()), tr("Güncelleme kuruluyor", "Installing update")).seconds(4.0)); }
        }
        News::Zei(e) => crate::island::zei(cx, e),
        News::Clip(e) => {
            if let Some(c) = &cx.services.clipboard { cx.services.clips = c.list(); }
            match e {
                ClipboardEvent::Failed { why, .. } => {
                    let text = match why { zei_content::Failure::Gone => tr("Kopya artık yok", "The copy is gone"), zei_content::Failure::Busy => tr("Pano başka bir programda takılı", "Another program holds the clipboard"), zei_content::Failure::NoWindow => tr("Kopyalandı, Ctrl+V ile yapıştır", "Copied, paste it with Ctrl+V") };
                    cx.island.tell(Notice::short("clip", Face::Glyph(icon::CLIPBOARD_TEXT, ORANGE), text));
                }
                // Pictures of things that left the history are not needed either.
                ClipboardEvent::Changed => cx.forget_pictures("clip:"),
                ClipboardEvent::Copied(item) => crate::shelf::copied(cx, &item),
                _ => {}
            }
        }
        News::Shot(ScreenshotEvent::Taken(s)) => {
            let (open, name) = (s.file.clone(), format!("shot:{:?}", s.at));
            cx.forget_pictures("shot:");
            cx.island.tell(Notice::long("shot", Face::Picture(s.picture.clone(), name), tr("Ekran görüntüsü", "Screenshot")).sub(format!("{} × {}", s.w, s.h)).seconds(6.0).file(&s.file)
                .button(tr("Aç", "Open"), move |cx| cx.act(Action::Open(open.to_string_lossy().into_owned())))
                .button(tr("Kaydet", "Save"), |cx| if let (Some(p), Some(s)) = (&cx.services.shots, &cx.services.shot) { p.save(s, tr("Ekran görüntüsü", "Screenshot")); }));
            cx.services.shot = Some(s);
        }
        News::Shot(ScreenshotEvent::Saved(to)) => {
            let ok = to.is_some();
            let mut n = Notice::long("shot", Face::Glyph(if ok { icon::CHECK_CIRCLE } else { icon::WARNING_CIRCLE }, if ok { GREEN } else { RED }), if ok { tr("Kaydedildi", "Saved") } else { tr("Kaydedilemedi", "Could not be saved") });
            if let Some(p) = to { n = n.file(&p).sub(tr("Resimler › Ekran Görüntüleri", "Pictures › Screenshots")).button(tr("Klasör", "Folder"), move |cx| cx.act(Action::Reveal(p.clone()))); }
            cx.island.tell(n);
        }
        News::Note(e) => {
            if let Some(n) = &cx.services.notes { (cx.services.notifications, cx.services.notes_access) = (n.list(), n.access()); }
            if let NotificationEvent::Arrived(n) = e && cx.settings.show_notifications && cx.services.quiet != Some(true) && !crate::keep::hushed(cx, &n.app_id) {
                let face = if let Some(p) = &n.sender { Face::Picture(p.clone(), format!("sender:{}:{:?}", n.id, n.at)) } else if n.icon.is_some() { note_face(&n) } else { Face::App(n.app_id.clone()) };
                let app = n.app_id.clone();
                let code = zei_brain::codes::login_code(&format!("{} {}", n.title, n.body.join(" ")));
                let mut notice = Notice::long("note", face, if n.title.is_empty() { n.app.clone() } else { n.title.clone() }).sub(n.body.first().cloned().unwrap_or_else(|| n.app.clone())).seconds(5.0);
                if let Some(c) = code { notice = notice.seconds(12.0).button(format!("{} {c}", tr("Kopyala", "Copy")), move |_| crate::clip_text::set_private(&c)); }
                cx.island.tell(notice.button(tr("Aç", "Open"), move |cx| open_app(cx, &app)));
            }
        }
        News::File(FilesEvent::Found { id, hits, .. }) => if cx.services.looking.1 == id { cx.services.found = hits; cx.services.news = true; } else { return false; },
        News::File(FilesEvent::Recent(hits)) => { cx.services.found = hits; cx.services.news = true; }
        News::Bin(b) => cx.services.bin_state = b,
        News::Words(t) => {
            let text = t.as_deref().unwrap_or_default().trim().to_owned();
            if text.is_empty() {
                let why = if t.is_none() { tr("Windows'ta dilinin metin tanıma paketi yok", "Windows lacks the text recognition for your language") } else { "" };
                cx.island.tell(Notice::long("words", Face::Glyph(icon::TEXT_T, ORANGE), tr("Metin bulunamadı", "No text found")).sub(why));
            } else {
                crate::clip_text::set(&text);
                let first = text.lines().next().unwrap_or_default().to_owned();
                cx.island.tell(Notice::long("words", Face::Glyph(icon::TEXT_T, GREEN), tr("Metin kopyalandı", "Text copied")).sub(first).seconds(4.0));
            }
        }
    }
    true
}

fn device_notice(cx: &mut Cx, glyph: char, name: String, connected: bool, battery: Option<u8>) {
    let text = if connected { tr("Bağlandı", "Connected") } else { tr("Bağlantı kesildi", "Disconnected") };
    cx.island.tell(Notice { battery: battery.filter(|_| connected).map(|b| (b, false)), ..Notice::long("device", Face::Glyph(glyph, if connected { accent() } else { rgb(0x8E8E93) }), name).sub(text) });
}

fn sound(cx: &mut Cx, e: AudioEvent) -> bool {
    let Some(a) = &cx.services.audio else { return false };
    let was = cx.services.volume;
    match e {
        AudioEvent::Ready => {
            (cx.services.volume, cx.services.mic) = (a.volume(), a.microphone());
            (cx.services.outputs, cx.services.inputs, cx.services.mixer, cx.services.privacy) = (a.outputs(), a.inputs(), a.mixer(), a.privacy());
        }
        AudioEvent::Volume { level, muted } => {
            cx.services.volume = Volume { available: true, level, muted };
            // With the sliders open the change is seen there.
            if cx.settings.show_volume && !cx.open.contains(&Panel::Control) {
                let shown = if muted { 0.0 } else { level };
                cx.island.tell(Notice { level: Some(shown), ..Notice::short("volume", Face::Glyph(sound_icon(level, muted), rgb(0xFFFFFF)), "") });
            }
        }
        AudioEvent::OutputChanged { announced } => {
            (cx.services.volume, cx.services.outputs) = (a.volume(), a.outputs());
            if !announced && was.available && cx.settings.show_volume && let Some(d) = cx.services.output().cloned() {
                cx.island.tell(Notice::short("output", Face::Glyph(if d.headphones { icon::HEADPHONES } else { icon::SPEAKER_HIGH }, accent()), d.name).seconds(2.5));
            }
        }
        AudioEvent::DevicesChanged => (cx.services.outputs, cx.services.inputs) = (a.outputs(), a.inputs()),
        AudioEvent::Connected { name, bluetooth, connected, battery, .. } => if bluetooth && cx.settings.show_bluetooth { device_notice(cx, icon::HEADPHONES, name, connected, battery); },
        AudioEvent::Microphone { available, muted } => {
            let old = std::mem::replace(&mut cx.services.mic, Microphone { available, muted });
            if available && old.available && old.muted != muted && !cx.open.contains(&Panel::Control) {
                let (glyph, c, t) = if muted { (icon::MICROPHONE_SLASH, RED, tr("Mikrofon kapalı", "Microphone off")) } else { (icon::MICROPHONE, GREEN, tr("Mikrofon açık", "Microphone on")) };
                cx.island.tell(Notice::short("mic", Face::Glyph(glyph, c), t).sub(cx.settings.mic_mute_hotkey.clone()));
            }
        }
        AudioEvent::Privacy(p) => cx.services.privacy = p,
        AudioEvent::Media => {
            (cx.services.players, cx.services.player) = (a.players(), a.player().filter(|p| p.has_media()));
        }
        AudioEvent::Mixer => cx.services.mixer = a.mixer(),
    }
    true
}

pub fn bytes(n: u64) -> String {
    let (v, unit) = match n { 0..1_024 => return format!("{n} B"), 1_024..1_048_576 => (n as f64 / 1024.0, "KB"), 1_048_576..1_073_741_824 => (n as f64 / 1_048_576.0, "MB"), 1_073_741_824..1_099_511_627_776 => (n as f64 / 1_073_741_824.0, "GB"), _ => (n as f64 / 1_099_511_627_776.0, "TB") };
    let s = if v >= 100.0 { format!("{v:.0} {unit}") } else { format!("{v:.1} {unit}") };
    if crate::english() { s } else { s.replace('.', ",") }
}

pub fn sound_icon(level: f32, muted: bool) -> char { if muted { icon::SPEAKER_SLASH } else if level < 0.01 { icon::SPEAKER_NONE } else if level < 0.5 { icon::SPEAKER_LOW } else { icon::SPEAKER_HIGH } }
pub fn blue_icon(k: bluetooth::Kind) -> char {
    use bluetooth::Kind::*;
    match k { Headphones => icon::HEADPHONES, Speaker => icon::SPEAKER_HIGH, Mouse => icon::MOUSE, Keyboard => icon::KEYBOARD, Controller => icon::GAME_CONTROLLER, Phone => icon::DEVICE_MOBILE, Computer => icon::LAPTOP, Watch => icon::CLOCK, Other => icon::BLUETOOTH }
}
pub fn air_icon(k: wireless::Kind) -> char { match k { wireless::Kind::Mouse => icon::MOUSE, wireless::Kind::Keyboard => icon::KEYBOARD, wireless::Kind::Headset => icon::HEADSET, _ => icon::USB } }
pub fn air_name(k: wireless::Kind) -> &'static str { match k { wireless::Kind::Mouse => tr("Fare", "Mouse"), wireless::Kind::Keyboard => tr("Klavye", "Keyboard"), wireless::Kind::Headset => tr("Kulaklık", "Headset"), _ => tr("Aygıt", "Device") } }
pub fn wave_icon(percent: u8) -> char { match percent { 0..25 => icon::WIFI_NONE, 25..50 => icon::WIFI_LOW, 50..75 => icon::WIFI_MEDIUM, _ => icon::WIFI_HIGH } }

/// How the PC is on the network: the sign, its name, and whether it is.
pub fn network(cx: &Cx) -> (char, String, bool) {
    let n = &cx.services.net;
    if let Some(w) = n.wired.as_ref().filter(|w| w.connected) { return (icon::NETWORK, w.name.clone(), true); }
    match &n.current {
        Some(c) => (c.signal.map_or(icon::WIFI_HIGH, wave_icon), c.ssid.clone(), true),
        None if n.adapter.is_none() => (icon::NETWORK_SLASH, tr("Bağlı değil", "Not connected").into(), false),
        None => (icon::WIFI_SLASH, if n.power == wifi::Power::On { tr("Bağlı değil", "Not connected") } else { tr("Kapalı", "Off") }.into(), false),
    }
}

// ---- The signs on the bar ----

/// One sign on the bar.
#[derive(Default)]
pub struct Status { pub key: &'static str, pub glyph: Option<char>, pub text: String, /** Two small lines in place of the text. */ pub two: Option<[String; 2]>, /** Small rings, each as full as something is. */ pub rings: Vec<f32> }

impl Status {
    /// For whoever cannot see it.
    pub fn called(&self) -> String {
        let name = match self.key {
            "battery" => tr("Pil", "Battery"), "network" => tr("Ağ", "Network"), "sound" => tr("Ses", "Sound"), "mic" => tr("Mikrofon", "Microphone"), "quiet" => tr("Rahatsız etme", "Do not disturb"),
            "next" => tr("Sıradaki", "Next"), "weather" => tr("Hava", "Weather"), "language" => tr("Klavye dili", "Keyboard language"), "stats" => tr("İşlemci", "Processor"), "graphics" => tr("Ekran kartı", "Graphics"),
            "memory" => tr("Bellek", "Memory"), "disk" => "Disk", "speed" => tr("Ağ hızı", "Network speed"), "limits" => tr("Kullanım sınırları", "Usage limits"), k => k,
        };
        let more: Vec<String> = [self.text.clone()].into_iter().chain(self.two.iter().flatten().cloned()).chain(self.rings.iter().map(|r| crate::widgets::percent(r * 100.0))).filter(|t| !t.is_empty()).collect();
        if more.is_empty() { name.into() } else { format!("{name}: {}", more.join(", ")) }
    }
}

/// The signs in the order they come in, from the clock inwards.
const ORDER: [&str; 15] = ["battery", "network", "sound", "mic", "quiet", "next", "weather", "language", "stats", "graphics", "memory", "disk", "speed", "limits", "github"];

/// All of them in the user's order. One that was never moved stands behind the one it usually follows.
pub fn order(kept: &[String]) -> Vec<&'static str> {
    let mut all: Vec<&'static str> = vec![];
    for k in kept { if let Some(o) = ORDER.iter().find(|o| *o == k) && !all.contains(o) { all.push(o); } }
    for (i, k) in ORDER.iter().enumerate() {
        if all.contains(k) { continue; }
        let at = ORDER[..i].iter().rev().find_map(|b| all.iter().position(|a| a == b)).map_or(0, |p| p + 1);
        all.insert(at, k);
    }
    all
}

/// The signs in sight now stand like `seen`; those out of sight keep their places between them.
pub fn reorder(all: &mut [&'static str], seen: &[&'static str]) {
    let mut next = seen.iter();
    for a in all.iter_mut().filter(|a| seen.contains(a)) { if let Some(n) = next.next() { *a = n; } }
}

pub fn status(cx: &Cx) -> Vec<Status> {
    let (s, set) = (&cx.services, &cx.settings);
    let sign = |key, glyph, text: String| Status { key, glyph: Some(glyph), text, ..Status::default() };
    let share = |v: f32| crate::widgets::percent(v * 100.0);
    let mut all = vec![];
    if s.power.battery { all.push(sign("battery", if s.power.mains { icon::BATTERY_CHARGING } else { icon::LIGHTNING }, crate::widgets::percent(s.power.percent))); }
    all.push(sign("network", network(cx).0, String::new()));
    if s.volume.available { all.push(sign("sound", sound_icon(s.volume.level, s.volume.muted), String::new())); }
    if s.mic.available && s.mic.muted { all.push(sign("mic", icon::MICROPHONE_SLASH, String::new())); }
    if s.quiet == Some(true) { all.push(sign("quiet", icon::MOON, String::new())); }
    if set.bar_weather && let Some((g, t, _)) = weather(cx) { all.push(sign("weather", g, t)); }
    if set.bar_language && let Some(l) = layout() { all.push(Status { key: "language", text: l, ..Status::default() }); }
    if set.bar_next && let Some(e) = &cx.agenda.next {
        let title: String = if e.title.chars().count() > 24 { e.title.chars().take(23).chain(['…']).collect() } else { e.title.clone() };
        all.push(sign("next", icon::CALENDAR_DOTS, format!("{title} · {}", e.start.from_now(crate::agenda::now(), !crate::english()))));
    }
    if let Some(t) = &s.stats {
        if set.bar_stats { all.push(sign("stats", icon::CPU, share(t.cpu))); }
        if set.bar_graphics && let Some(g) = t.gpu { all.push(sign("graphics", icon::GRAPHICS_CARD, share(g))); }
        if set.bar_memory { all.push(sign("memory", icon::MEMORY, share(t.memory.share()))); }
        if set.bar_disk && let Some(d) = t.disk { all.push(sign("disk", icon::HARD_DRIVE, format!("{} {}", bytes(d.free), tr("boş", "free")))); }
        if set.bar_speed && let Some(n) = t.network { all.push(Status { key: "speed", two: Some([format!("↑ {}/{}", bytes(n.up), tr("sn", "s")), format!("↓ {}/{}", bytes(n.down), tr("sn", "s"))]), ..Status::default() }); }
    }
    if set.bar_limits && !s.plans.list.is_empty() {
        let now = crate::said::unix();
        all.push(Status { key: "limits", rings: s.plans.list.iter().take(4).filter_map(|p| p.scarcest(now)).map(|l| l.left(now)).collect(), ..Status::default() });
    }
    if set.bar_github && let Some(d) = s.work.days.last() { all.push(sign("github", icon::GIT_BRANCH, d.count.to_string())); }
    let order = order(&set.bar_order);
    all.sort_by_key(|s| order.iter().position(|o| *o == s.key));
    all
}

/// The keyboard of the window in front, when there are several to choose from.
pub fn layout() -> Option<String> {
    unsafe {
        if GetKeyboardLayoutList(None) < 2 { return None; }
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
        layout_name(GetKeyboardLayout(thread))
    }
}
fn layout_name(l: HKL) -> Option<String> {
    let mut name = [0u16; 16];
    let n = unsafe { windows::Win32::Globalization::LCIDToLocaleName(l.0 as usize as u32 & 0xFFFF, Some(&mut name), 0) };
    let name = String::from_utf16_lossy(&name[..(n - 1).max(0) as usize]);
    Some(name.split('-').next()?.to_uppercase()).filter(|n| !n.is_empty())
}

pub fn pressed(cx: &mut Cx, key: &str, t: Touch, at: At) {
    if t.wheel != 0.0 && key == "sound" { cx.services.nudge(t.wheel * cx.settings.wheel_step_percent as f32 / 100.0); }
    if !t.click && !t.right { return; }
    let settings = |cx: &mut Cx, page: &str| cx.act(Action::Open(format!("ms-settings:{page}")));
    match (key, t.right) {
        ("sound", true) => settings(cx, "sound"),
        ("network", true) => settings(cx, "network"),
        ("battery", true) => settings(cx, "powersleep"),
        ("mic", _) => cx.services.toggle_mic(),
        ("quiet", _) => toggle_quiet(cx),
        ("language", _) => languages(cx, at),
        ("weather" | "next", _) => cx.act(Action::Toggle(Panel::Centre, at)),
        ("stats" | "graphics" | "memory", _) => cx.act(Action::Open("taskmgr.exe".into())),
        ("disk", _) => cx.act(Action::Open("shell:MyComputerFolder".into())),
        ("limits", true) => crate::settings_ui::open_at(cx, crate::settings_ui::Page::Usage),
        ("github", _) => cx.act(Action::Open(format!("https://github.com/{}", cx.settings.github))),
        ("speed", _) => settings(cx, "datausage"),
        (k, _) => { cx.control_page = match k { "sound" => crate::control::Page::Sound, "network" => crate::control::Page::Network, "battery" => crate::control::Page::Power, "limits" => crate::control::Page::Limits, _ => crate::control::Page::None }; cx.act(Action::Toggle(Panel::Control, at)); }
    }
}

fn languages(cx: &mut Cx, at: At) {
    let mut list = [HKL::default(); 16];
    let n = unsafe { GetKeyboardLayoutList(Some(&mut list)) } as usize;
    let front = unsafe { GetForegroundWindow() };
    let now = unsafe { GetKeyboardLayout(GetWindowThreadProcessId(front, None)) };
    let front = front.0 as isize;
    let mut m = Menu::new(false).head(tr("Klavye", "Keyboard"));
    for l in list.iter().take(n).copied() {
        let id = l.0 as isize;
        m = m.check(l == now, long_name(l), move |_| unsafe { let _ = PostMessageW(Some(HWND(front as _)), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(id)); });
    }
    m.open(cx, at);
}
fn long_name(l: HKL) -> String {
    let mut name = [0u16; 128];
    let n = unsafe { windows::Win32::Globalization::GetLocaleInfoW(l.0 as usize as u32 & 0xFFFF, windows::Win32::Globalization::LOCALE_SNATIVELANGUAGENAME, Some(&mut name)) };
    let s = String::from_utf16_lossy(&name[..(n - 1).max(0) as usize]);
    let mut c = s.chars();
    c.next().map(|f| if f == 'i' && s.starts_with("tü") { 'İ' } else { f.to_uppercase().next().unwrap_or(f) }).into_iter().chain(c).collect()
}

// ---- Things to do ----

pub fn open_settings(cx: &mut Cx) { let at = cx.middle_of(cx.screen_in_use()); cx.act(Action::Show(Panel::Settings, at)); }

/// The window of a game with a guard against cheats: nothing is ever typed into one of those, however well it is meant.
pub fn is_guarded(window: isize) -> bool { zei_shell::util::process_path(zei_shell::util::window_process(HWND(window as _))).is_some_and(|p| zei_machine::games::is_guarded(&p)) }

/// PawnIO's own setup through Windows' package manager, in a window that shows what happens; without it the page to get it from.
pub fn install_driver() {
    if zei_shell::apps::starts_nothing() { return; }
    // An older one can only be renewed while nobody holds it.
    zei_machine::cpu_temp::let_go(Duration::from_secs(300));
    let page = || zei_shell::apps::open("https://github.com/namazso/PawnIO.Setup/releases/latest", elevation::is_elevated());
    let Some(winget) = std::env::var_os("LOCALAPPDATA").map(|l| std::path::PathBuf::from(l).join(r"Microsoft\WindowsApps\winget.exe")).filter(|p| std::fs::symlink_metadata(p).is_ok()) else { return page() };
    let ran = std::process::Command::new("cmd.exe").args(["/c", &winget.to_string_lossy(), "install", "--id", "namazso.PawnIO", "--exact", "--source", "winget", "||", "pause"]).spawn();
    if ran.is_err() { page(); }
}

pub fn power(what: &str) {
    if crate::host::on_stage() { return; }
    let a = match what { "lock" => power::Action::Lock, "sleep" => power::Action::Sleep, "hibernate" => power::Action::Hibernate, "restart" => power::Action::Restart, "off" => power::Action::ShutDown, "sign-out" => power::Action::SignOut, _ => return };
    power::run(a, |r| if let Err(e) = r { eprintln!("power: {e:?}"); });
}

/// The PC is to be turned off later.
#[derive(Clone)]
pub struct Planned { pub at: Instant, pub what: &'static str, told: bool }

pub fn toggle_dark(cx: &mut Cx) { set_dark(cx, !cx.dark); }
pub fn set_dark(cx: &mut Cx, dark: bool) { cx.dark = dark; if !cx.services.stage { appearance::set_dark(dark); } }
pub fn toggle_night(cx: &mut Cx) { if let Some(on) = cx.services.night { set_night(cx, !on); } }
pub fn set_night(cx: &mut Cx, on: bool) {
    cx.services.night = Some(on);
    let post = cx.services.post.clone();
    if !cx.services.stage { appearance::set_night_light(on, move |ok| post(News::Night(ok))); }
}
pub fn toggle_quiet(cx: &mut Cx) { if let Some(on) = cx.services.quiet { set_quiet(cx, !on); } }
pub fn set_quiet(cx: &mut Cx, on: bool) {
    cx.services.quiet = Some(on);
    let post = cx.services.post.clone();
    if !cx.services.stage { appearance::set_do_not_disturb(on, move |ok| post(News::Quiet(ok))); }
}
/// The switch jumps back by itself; this says why.
fn radio_refused(cx: &mut Cx, kind: &'static str, glyph: char, name: &str) {
    let why = tr("Bilgisayarı yeniden başlatmak çözebilir", "Restarting the PC may help");
    cx.island.tell(Notice::long(kind, Face::Glyph(glyph, ORANGE), if crate::english() { format!("{name} stayed as it was") } else { format!("{name} değiştirilemedi") }).sub(why));
}

pub fn set_mode(cx: &mut Cx, m: power::Mode) { cx.services.mode = Some(m); if !cx.services.stage { let _ = power::set_mode(m); } }

pub fn command(cx: &mut Cx, key: &str) {
    match key {
        "lock" | "sleep" => power(key),
        "restart" => crate::bar::confirm_power(cx, "restart"),
        "off" => crate::bar::confirm_power(cx, "off"),
        "sign-out" => crate::bar::confirm_power(cx, "sign-out"),
        "dark" => toggle_dark(cx),
        "night" => toggle_night(cx),
        "work" => crate::scenes::toggle(cx, SceneKind::Work),
        "game" => crate::scenes::toggle(cx, SceneKind::Game),
        "evening" => crate::scenes::toggle(cx, SceneKind::Evening),
        "mic" => cx.services.toggle_mic(),
        "screenshot" => cx.act(Action::Shoot(crate::shot::For::Picture)),
        "read-text" => cx.act(Action::Shoot(crate::shot::For::Text)),
        "colour" => cx.act(Action::Shoot(crate::shot::For::Colour)),
        // Windows' own way: pressed again everything comes back.
        "desktop" => if !cx.services.stage { zei_shell::keys::press(&[0x5B, 0x44]) },
        "search" | "clipboard" | "overview" | "guide" | "control" | "centre" => {
            let screen = cx.screen_in_use();
            let (at, corner) = (cx.middle_of(screen), cx.corner_of(screen));
            if key == "overview" && !cx.open.contains(&Panel::Overview) { cx.overview_app = None; }
            cx.act(match key { "search" => Action::Toggle(Panel::Launcher, at), "clipboard" => Action::Toggle(Panel::Clipboard, at), "overview" => Action::Toggle(Panel::Overview, at), "guide" => Action::Toggle(Panel::Guide, at), "control" => Action::Toggle(Panel::Control, corner), _ => Action::Toggle(Panel::Centre, corner) });
        }
        "app-windows" => if let Some(app) = cx.windows.get(cx.windows.active).or_else(|| cx.windows.recent.first().and_then(|h| cx.windows.get(*h))).map(|w| w.app.clone()) {
            let at = cx.middle_of(cx.screen_in_use());
            if cx.open.contains(&Panel::Overview) { cx.act(Action::Hide(Panel::Overview)); } else { cx.overview_app = Some(app); cx.act(Action::Show(Panel::Overview, at)); }
        },
        "volumes" => {
            let at = cx.corner_of(cx.screen_in_use());
            cx.control_page = crate::control::Page::Sound;
            cx.act(Action::Toggle(Panel::Control, at));
        }
        "tray" => crate::bar::tray_menu(cx),
        "drawer" => crate::keep::drawer(cx),
        "wallpaper" => crate::walls::next(cx),
        "cards" => crate::settings_ui::open_at(cx, crate::settings_ui::Page::Cards),
        "arrange" => crate::keep::arrange(cx),
        "reopen" => crate::keep::reopen(cx),
        "symbols" => { cx.search_for = Some(":".into()); let at = cx.middle_of(cx.screen_in_use()); cx.act(Action::Show(Panel::Launcher, at)); }
        "bin" => if let Some(b) = &cx.services.bin { b.empty(0); },
        "task-manager" => cx.act(Action::Open("taskmgr.exe".into())),
        "settings" => open_settings(cx),
        _ => {}
    }
}
pub fn start_timer(cx: &mut Cx, seconds: u64) { if cx.services.rung.is_some() { stop_ringing(cx); } cx.services.timer = Some(Timer::new((seconds > 0).then(|| Duration::from_secs(seconds)))); }

/// Something to do with the PC later: "off", "sleep" or "restart".
pub fn plan(cx: &mut Cx, what: &'static str, seconds: u64) {
    cx.services.planned = Some(Planned { at: Instant::now() + Duration::from_secs(seconds), what, told: false });
    let at = crate::scenes::clock({ let n = crate::time::now(); ((n.hour * 60 + n.minute) as u64 + (n.second as u64 + seconds + 30) / 60) as u32 % 1440 });
    cx.island.tell(Notice::long("plan", Face::Glyph(icon::POWER, ORANGE), format!("{} · {at}", planned_name(what))).seconds(4.0).button(tr("Vazgeç", "Cancel"), |cx| { cx.services.planned = None; cx.island.end("plan"); }));
}
pub fn planned_name(what: &str) -> &'static str { match what { "sleep" => tr("Uyuyacak", "Will sleep"), "restart" => tr("Yeniden başlayacak", "Will restart"), _ => tr("Kapanacak", "Will shut down") } }

/// Says it a minute before, and does it. Says when to look again.
pub fn watch_plan(cx: &mut Cx) -> Option<Instant> {
    let (now, p) = (Instant::now(), cx.services.planned.clone()?);
    if p.at <= now { cx.services.planned = None; cx.island.end("plan"); power(p.what); return None; }
    let warn = p.at.checked_sub(Duration::from_secs(60)).unwrap_or(now);
    if p.told { return Some(p.at); }
    if warn > now { return Some(warn); }
    if let Some(p) = &mut cx.services.planned { p.told = true; }
    chime();
    cx.island.tell(Notice::long("plan", Face::Glyph(icon::POWER, RED), format!("{}: {}", planned_name(p.what), tr("bir dakika kaldı", "one minute left"))).seconds(62.0)
        .button(tr("Vazgeç", "Cancel"), |cx| { cx.services.planned = None; cx.island.end("plan"); }).button(tr("10 dk sonra", "In 10 min"), move |cx| plan(cx, p.what, 600)));
    Some(p.at)
}

fn clock_ms() -> u128 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis()) }
/// A timer outlives us: an update, a new start of the PC.
pub fn bring_timer(cx: &mut Cx) {
    if cx.services.stage || cx.trying { return; }
    let t = std::fs::read_to_string(cx.data.join("timer.txt")).ok().and_then(|l| Timer::read(&l, clock_ms()));
    (cx.services.timer, cx.services.timer_kept) = (t, t);
}
fn keep_timer(cx: &mut Cx) {
    if cx.services.timer == cx.services.timer_kept || cx.services.stage || cx.trying { return; }
    cx.services.timer_kept = cx.services.timer;
    zei_core::write_later(&cx.data.join("timer.txt"), cx.services.timer.map_or(String::new(), |t| t.line(clock_ms())));
}

/// The time is up: rings until someone says it is good.
pub fn watch_timer(cx: &mut Cx) -> Option<Instant> {
    // Nobody there: the words stay, the noise ends.
    const LONG: Duration = Duration::from_secs(180);
    if let Some(t) = cx.services.rung { if t.elapsed() < LONG { return Some(t + LONG); } cx.services.rung = None; ring(false); }
    keep_timer(cx);
    let t = cx.services.timer?;
    if !t.over() { return t.left().filter(|_| !t.paused).map(|l| Instant::now() + l); }
    cx.services.timer = None;
    keep_timer(cx);
    let ok = |cx: &mut Cx| stop_ringing(cx);
    cx.island.tell(Notice::long("ring", Face::Glyph(icon::BELL, ORANGE), tr("Süre doldu", "Time's up")).sub(span(t.length.unwrap_or_default().as_secs())).seconds(3600.0).button(tr("Tamam", "OK"), ok));
    if !cx.settings.timer_sound || cx.services.stage { return None; }
    // Over a game there is nothing to press "OK" on: once has to do.
    if cx.full { chime(); return None; }
    ring(true);
    cx.services.rung = Some(Instant::now());
    Some(Instant::now() + LONG)
}
pub fn stop_ringing(cx: &mut Cx) { hush(cx); cx.island.end("ring"); }
/// Ends the noise; the words stay.
pub fn hush(cx: &mut Cx) { if cx.services.rung.take().is_some() { ring(false); } }
/// Once, softly: something on the list is due.
pub fn chime() { sound_file("Alarm02.wav", false); }
fn ring(on: bool) { if on { sound_file("Alarm01.wav", true); } else { unsafe { let _ = windows::Win32::Media::Audio::PlaySoundW(windows::core::PCWSTR::null(), None, Default::default()); } } }
fn sound_file(name: &str, again: bool) {
    use windows::{Win32::Media::Audio::*, core::{HSTRING, PCWSTR}};
    let file = HSTRING::from(format!(r"{}\Media\{name}", std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into())));
    unsafe { let _ = PlaySoundW(PCWSTR(file.as_ptr()), None, SND_FILENAME | SND_ASYNC | SND_NODEFAULT | if again { SND_LOOP } else { Default::default() }); }
}

/// The weather now: its sign, the temperature, the place.
pub fn weather(cx: &Cx) -> Option<(char, String, String)> {
    let (f, p) = (cx.agenda.forecast.as_ref()?, cx.settings.weather_place.as_ref()?);
    Some((crate::agenda::sky(f.now.code, f.now.day), format!("{:.0}°", f.now.temperature), p.name.clone()))
}

/// The picture a notification came with.
pub fn note_face(n: &Notification) -> Face { match &n.icon { Some(i) => Face::Picture(i.clone(), format!("note:{}", n.app_id)), None => Face::App(n.app_id.clone()) } }
/// Brings a program to the front, or starts it.
pub fn open_app(cx: &mut Cx, app: &str) {
    let open = cx.windows.of(app).map(|w| w.hwnd).next();
    match open { Some(h) => cx.act(Action::Activate(h)), None => cx.launch(app) }
}

/// Adds what the program itself does not know: files. They come a moment later, and then this is asked again.
pub fn find_more(cx: &mut Cx, q: &str, mode: Mode, hits: &mut Vec<Hit>) {
    if !cx.settings.search_files || !matches!(mode, Mode::All | Mode::Files) || (q.chars().count() < 2 && mode != Mode::Files) { return; }
    if cx.services.looking.0 != q {
        if cx.services.files.is_none() && !cx.services.stage { cx.services.files = Some(Files::start(cx.services.sink(News::File))); }
        let id = cx.services.files.as_ref().map_or(0, |f| f.search(q, if mode == Mode::Files { 60 } else { 12 }));
        cx.services.looking = (q.to_owned(), id);
        // The last list stays until the new one is there: a flicker with every letter would be worse.
    }
    for (i, f) in cx.services.found.clone().iter().enumerate() {
        // The list is ranked already; names the words fit come among the other hits, contents after them.
        let base = zei_core::text::score(q, &f.name).unwrap_or(24.0) * if f.by_contents { 0.4 } else { 0.72 };
        let folder = f.path.parent().map(|p| p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned()).unwrap_or_default();
        hits.push(Hit { title: f.name.clone(), sub: folder, face: find::Face::File(f.path.to_string_lossy().into_owned()), group: find::Group::Files, score: base - i as f32 * 0.2, run: find::Run::Open(f.path.to_string_lossy().into_owned()) });
    }
}
/// Something has been found since the last question.
pub fn found_more(cx: &mut Cx) -> bool { std::mem::take(&mut cx.services.news) }
pub fn search_opened(cx: &mut Cx) { (cx.services.looking, cx.services.found, cx.services.news) = ((String::new(), 0), Arc::new([]), false); }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timers() {
        let t = Timer::new(Some(Duration::from_secs(300)));
        assert_eq!((t.text().as_str(), t.over(), span(3725)), ("5:00", false, "1:02:05".into()));
    }
    #[test]
    fn a_timer_outlives_us() {
        let far = |t: &Timer| t.run().as_millis() as i64;
        let mut t = Timer::new(Some(Duration::from_secs(300)));
        t.before = Duration::from_secs(60);
        let line = t.line(1_000_000);
        let on = Timer::read(&line, 1_030_000).unwrap();
        assert!((far(&on) - 90_000).abs() < 50 && on.length == t.length && !on.paused, "{line}");
        t.pause();
        let line = t.line(1_000_000);
        assert!((far(&Timer::read(&line, 9_000_000).unwrap()) - 60_000).abs() < 50, "{line}");
        assert!(Timer::read("300000 since 0", 400_000).unwrap().over() && Timer::read("300000 since 0", 4_000_000).is_none());
        assert!(Timer::read("- since 0", 400_000).unwrap().length.is_none() && Timer::read("", 0).is_none() && Timer::read("a b c", 0).is_none());
    }
    #[test]
    fn signs_in_the_users_order() {
        let first = order(&[]);
        assert_eq!(first, ORDER);
        let mut all = first.clone();
        // Sound goes behind the weather; the microphone, out of sight, keeps its place.
        reorder(&mut all, &["network", "weather", "sound"]);
        assert_eq!((all[1], all[2], all[3], all[6]), ("network", "weather", "mic", "sound"));
        let kept: Vec<String> = ["weather", "gone", "network", "weather"].map(Into::into).to_vec();
        let all = order(&kept);
        assert_eq!((all.len(), &all[..2]), (ORDER.len(), &["battery", "weather"][..]));
        assert!(all.iter().position(|k| *k == "sound") > all.iter().position(|k| *k == "network"));
    }
}
