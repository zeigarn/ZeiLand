// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Everything that sounds: volume, the mixer, sound devices, the microphone and who listens to it, and the players.
//!
//! All of it lives on one thread of its own. `Audio` only leaves wishes there and reads a snapshot, so it never waits
//! for Windows; what changed comes through the `Sink`, on that thread. Nothing is polled.

mod devices;
mod media;
mod meter;
mod privacy;
mod process;
mod sessions;
mod worker;

use std::{
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed},
        mpsc,
    },
    time::{Duration, Instant},
};

use zei_core::Sink;

pub use devices::Device;
pub use media::{Player, PlayerCommand};
pub use meter::LevelMeter;
pub use privacy::{AppUse, Call, PrivacyState};
pub use process::is_app;
pub use sessions::MixerApp;
use worker::{Mail, Msg};

/// What happened; the snapshot in `Audio` has it already.
#[derive(Clone, Debug)]
pub enum AudioEvent {
    /// The snapshot holds the state things were found in. Comes first, once; the players and the camera follow.
    Ready,
    /// The output's volume or mute was changed: by a key, Windows, another app, or here by `nudge`, `set_muted` and
    /// `toggle_muted`. Also when it was at its end already. `set_volume` doesn't come back.
    Volume { level: f32, muted: bool },
    /// Another output is the default one now (or none); `volume` is its volume. `announced`: it is a device whose
    /// `Connected` has just been told.
    OutputChanged { announced: bool },
    /// The lists of outputs and inputs, their defaults, names or batteries.
    DevicesChanged,
    /// An output came or went. Once per physical device; again with the battery if that is known only later.
    Connected { id: String, name: String, bluetooth: bool, connected: bool, battery: Option<u8> },
    /// Muted or unmuted from anywhere, a headset's button too; or another microphone, or none.
    Microphone { available: bool, muted: bool },
    Privacy(PrivacyState),
    /// Players, what they play, or a jump in it. The position just running on is no event.
    Media,
    Mixer,
}

/// The default output.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Volume { pub available: bool, pub level: f32, pub muted: bool }

/// The default microphone.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Microphone { pub available: bool, pub muted: bool }

#[derive(Default)]
struct State {
    volume: Volume,
    microphone: Microphone,
    outputs: Arc<[Device]>,
    inputs: Arc<[Device]>,
    mixer: Arc<[MixerApp]>,
    privacy: PrivacyState,
    players: Arc<[Arc<Player>]>,
    player: Option<u32>,
    /// Set in the snapshot, not yet in Windows.
    want_level: Option<f32>,
    want_app_levels: Vec<(String, f32)>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    metering: AtomicBool,
    /// Left and right, as bits.
    peaks: [AtomicU32; 2],
    /// A fresh reading is on its way.
    asked: AtomicBool,
    asked_at: AtomicU64,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> { self.state.lock().unwrap_or_else(PoisonError::into_inner) }
}

pub struct Audio { shared: Arc<Shared>, mail: Mail, started: Instant }

impl Audio {
    /// Returns at once; `AudioEvent::Ready` says when there is something to read.
    pub fn start(sink: Sink<AudioEvent>) -> Audio {
        let shared = Arc::<Shared>::default();
        let (sender, inbox) = mpsc::channel();
        let mail = Mail(sender);
        let (theirs, post) = (shared.clone(), mail.clone());
        std::thread::Builder::new().name("audio".into()).spawn(move || worker::run(theirs, sink, post, inbox)).expect("a thread for the sound");
        Audio { shared, mail, started: Instant::now() }
    }

    // ---- Volume of the default output ---------------------------------------------------------

    pub fn volume(&self) -> Volume { self.shared.lock().volume }

    /// For a slider: as often as you like, the last one counts. Mute stays as it is.
    pub fn set_volume(&self, level: f32) {
        let level = level.clamp(0.0, 1.0);
        let mut state = self.shared.lock();
        if !state.volume.available { return; }
        state.volume.level = level;
        if state.want_level.replace(level).is_none() { self.mail.post(Msg::Level); }
    }

    /// Up or down by a fraction, to a whole percent; up also unmutes.
    pub fn nudge(&self, by: f32) { self.mail.post(Msg::Nudge(by)); }
    pub fn set_muted(&self, muted: bool) { self.mail.post(Msg::Mute(Some(muted))); }
    pub fn toggle_muted(&self) { self.mail.post(Msg::Mute(None)); }

    // ---- Volume per app -----------------------------------------------------------------------

    pub fn mixer(&self) -> Arc<[MixerApp]> { self.shared.lock().mixer.clone() }

    /// Like `set_volume`, for the app with this `MixerApp::id`.
    pub fn set_app_volume(&self, id: &str, level: f32) {
        let level = level.clamp(0.0, 1.0);
        let mut state = self.shared.lock();
        let mut apps = state.mixer.to_vec();
        let Some(app) = apps.iter_mut().find(|a| a.id == id) else { return };
        app.level = level;
        state.mixer = apps.into();
        let first = state.want_app_levels.is_empty();
        match state.want_app_levels.iter_mut().find(|(i, _)| i == id) {
            Some(want) => want.1 = level,
            None => state.want_app_levels.push((id.to_string(), level)),
        }
        if first { self.mail.post(Msg::AppLevels); }
    }

    pub fn set_app_muted(&self, id: &str, muted: bool) { self.mail.post(Msg::AppMute(id.to_string(), muted)); }

    // ---- Devices ------------------------------------------------------------------------------

    pub fn outputs(&self) -> Arc<[Device]> { self.shared.lock().outputs.clone() }
    pub fn inputs(&self) -> Arc<[Device]> { self.shared.lock().inputs.clone() }
    /// An output or an input, for everything: media, games and calls. If Windows refuses, nothing happens.
    pub fn set_default(&self, id: &str) { self.mail.post(Msg::SetDefault(id.to_string())); }

    pub fn microphone(&self) -> Microphone { self.shared.lock().microphone }
    pub fn set_microphone_muted(&self, muted: bool) { self.mail.post(Msg::MicrophoneMute(Some(muted))); }
    pub fn toggle_microphone(&self) { self.mail.post(Msg::MicrophoneMute(None)); }

    // ---- The meter ----------------------------------------------------------------------------

    /// Before level bars come on screen, and off again when they leave it.
    pub fn meter_on(&self) { self.meter(true); }
    pub fn meter_off(&self) { self.meter(false); }

    fn meter(&self, on: bool) {
        if self.shared.metering.swap(on, Relaxed) == on { return; }
        self.shared.quiet();
        self.mail.post(Msg::Meter(on));
    }

    /// How loud the shown player is (0..1; left, right, left, ...), or everything if it can't be told apart. Zero while
    /// the meter is off. Call it with every frame: it is read anew about 30 times a second, and only when called.
    pub fn peaks(&self, out: &mut [f32]) {
        let on = self.shared.metering.load(Relaxed);
        for (i, o) in out.iter_mut().enumerate() { *o = if on { f32::from_bits(self.shared.peaks[i & 1].load(Relaxed)) } else { 0.0 }; }
        let now = self.started.elapsed().as_millis() as u64;
        if !on || now - self.shared.asked_at.load(Relaxed) < 30 || self.shared.asked.swap(true, Relaxed) { return; }
        self.shared.asked_at.store(now, Relaxed);
        self.mail.post(Msg::Peaks);
    }

    // ---- Players ------------------------------------------------------------------------------

    /// The one to show: the system's current player, unless hidden.
    pub fn player(&self) -> Option<Arc<Player>> {
        let state = self.shared.lock();
        state.players.iter().find(|p| Some(p.id) == state.player).cloned()
    }

    /// All of them, hidden ones too.
    pub fn players(&self) -> Arc<[Arc<Player>]> { self.shared.lock().players.clone() }

    /// The app ids of the players, each once.
    pub fn player_apps(&self) -> Vec<String> {
        let mut apps: Vec<String> = Vec::new();
        for p in self.players().iter() {
            if !p.app.is_empty() && !apps.iter().any(|a| a.eq_ignore_ascii_case(&p.app)) { apps.push(p.app.clone()); }
        }
        apps
    }

    pub fn control(&self, player: u32, command: PlayerCommand) { self.mail.post(Msg::Player(player, command)); }

    /// App ids of players `player` skips; while one of them is the system's current one, another is shown, a playing
    /// one first.
    pub fn hide_players(&self, apps: Vec<String>) { self.mail.post(Msg::HidePlayers(apps)); }

    // ---- Microphone and camera ----------------------------------------------------------------

    pub fn privacy(&self) -> PrivacyState { self.shared.lock().privacy.clone() }
    /// On from the start. Off it costs nothing and reports no apps and no calls.
    pub fn watch_privacy(&self, on: bool) { self.mail.post(Msg::Privacy(on)); }
}

impl Drop for Audio {
    /// Signs off everywhere; a Windows that doesn't answer must not keep the program from closing.
    fn drop(&mut self) {
        let (done, wait) = mpsc::channel();
        self.mail.post(Msg::Quit(done));
        let _ = wait.recv_timeout(Duration::from_secs(1));
    }
}
