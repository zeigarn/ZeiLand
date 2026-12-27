// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The one thread all of this runs on. Windows' reports, answers and the program's wishes arrive as messages; what
//! comes of them goes into the shared snapshot, and then out as an event.

use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc,
        atomic::Ordering::Relaxed,
        mpsc::{Receiver, RecvTimeoutError, Sender},
    },
    time::{Duration, Instant},
};

use windows::{
    Media::Control::{GlobalSystemMediaTransportControlsSessionManager, GlobalSystemMediaTransportControlsSessionMediaProperties},
    Win32::{
        Media::Audio::{Endpoints::*, *},
        System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoInitializeEx},
    },
    core::{GUID, Result, implement},
};
use zei_core::Sink;

use crate::{
    AudioEvent, Microphone, Shared, Volume,
    devices::{self, Device, DeviceNews, Link},
    media::{Media, PlayerCommand},
    privacy::{self, CameraWatch, PrivacyState},
    process::{App, Apps, same_app},
    sessions::{Sessions, mix},
};

/// Marks the changes made here, so their echo can be told from everybody else's.
pub(crate) const OURS: GUID = GUID::from_u128(0x5A65694C_616E_6420_8C1D_2F0E7B9A4D31);

/// An app starting to play or record touches several sessions, a headset brings several devices: one look for all.
const GATHER: Duration = Duration::from_millis(250);
/// After setting the volume, reports of it are not believed for this long: hardware volumes answer late, and rounded.
const SETTLE: Duration = Duration::from_millis(400);
/// Two endpoints of one device, or its connection and its becoming the default, are one piece of news.
const SAME_NEWS: Duration = Duration::from_secs(5);

pub(crate) enum Msg {
    // The program's wishes. Levels wait in the snapshot, so a dragged slider leaves one message, not hundreds.
    Level,
    AppLevels,
    Nudge(f32),
    /// None: the other way round.
    Mute(Option<bool>),
    AppMute(String, bool),
    MicrophoneMute(Option<bool>),
    SetDefault(String),
    Meter(bool),
    Peaks,
    Privacy(bool),
    HidePlayers(Vec<String>),
    Player(u32, PlayerCommand),
    Quit(Sender<()>),

    // Windows' reports.
    EndpointVolume { serial: u32, level: f32, muted: bool },
    DefaultChanged(EDataFlow),
    DeviceState { id: String, active: bool },
    DeviceTouched(String),
    Link { device: Box<Device>, why: Why, link: Link },
    SessionsMoved(EDataFlow),
    SessionState { flow: EDataFlow, key: u32, state: AudioSessionState },
    SessionVolume { key: u32, level: f32, muted: bool },
    Cameras(Vec<(String, Vec<u32>)>),
    MediaManager(GlobalSystemMediaTransportControlsSessionManager),
    PlayersMoved,
    PlayerTrack(u32),
    PlayerPlayback(u32),
    PlayerTimeline(u32),
    PlayerProperties { id: u32, asked: u32, properties: Option<GlobalSystemMediaTransportControlsSessionMediaProperties> },
    PlayerCover { id: u32, asked: u32, bytes: Vec<u8> },
}

/// Why a device was asked what it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Why { Connected, Disconnected, BatteryLater, Default }

#[derive(Clone)]
pub(crate) struct Mail(pub Sender<Msg>);

impl Mail {
    pub fn post(&self, msg: Msg) { let _ = self.0.send(msg); }
}

/// What is left for a moment later.
#[derive(PartialEq)]
enum Task { Connect, Devices, Sessions(bool), Settle, BatteryLater(Box<Device>), Timeline(u32) }

/// The default device of one side: its volume, and its meter.
struct Endpoint { serial: u32, volume: IAudioEndpointVolume, news: IAudioEndpointVolumeCallback, meter: Option<IAudioMeterInformation> }

impl Endpoint {
    fn open(from: &IMMDeviceEnumerator, flow: EDataFlow, serial: u32, mail: Mail) -> Result<Endpoint> {
        unsafe {
            let device = from.GetDefaultAudioEndpoint(flow, devices::role(flow))?;
            let volume = device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)?;
            let news: IAudioEndpointVolumeCallback = VolumeNews { serial, mail }.into();
            volume.RegisterControlChangeNotify(&news)?;
            Ok(Endpoint { serial, volume, news, meter: device.Activate(CLSCTX_ALL, None).ok() })
        }
    }
    fn read(&self) -> Result<(f32, bool)> { unsafe { Ok((self.volume.GetMasterVolumeLevelScalar()?, self.volume.GetMute()?.as_bool())) } }
}

impl Drop for Endpoint {
    fn drop(&mut self) { unsafe { let _ = self.volume.UnregisterControlChangeNotify(&self.news); } }
}

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeNews { serial: u32, mail: Mail }

impl IAudioEndpointVolumeCallback_Impl for VolumeNews_Impl {
    fn OnNotify(&self, data: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        let Some(data) = (unsafe { data.as_ref() }) else { return Ok(()) };
        if data.guidEventContext != OURS {
            self.mail.post(Msg::EndpointVolume { serial: self.serial, level: data.fMasterVolume, muted: data.bMuted.as_bool() });
        }
        Ok(())
    }
}

struct Worker {
    shared: Arc<Shared>,
    sink: Sink<AudioEvent>,
    mail: Mail,
    ready: bool,
    later: Vec<(Instant, Task)>,

    devices: Option<(IMMDeviceEnumerator, IMMNotificationClient)>,
    output: Option<Endpoint>,
    input: Option<Endpoint>,
    serial: u32,
    level_set: Option<Instant>,

    /// Outputs that are on, by the reports alone (the list may be ahead of them).
    active: HashSet<String>,
    links: HashMap<GUID, Link>,
    asking: HashMap<GUID, Why>,
    announced: HashMap<GUID, (bool, Instant)>,

    apps: Apps,
    playing: Sessions,
    /// None while nobody wants to know.
    recording: Option<Sessions>,
    camera: Option<CameraWatch>,
    cameras: HashMap<String, Vec<App>>,

    media: Media,
    metering: bool,
    /// The meters of the shown player's app, and which app that was.
    meters: Option<(String, Vec<IAudioMeterInformation>)>,
}

pub(crate) fn run(shared: Arc<Shared>, sink: Sink<AudioEvent>, mail: Mail, inbox: Receiver<Msg>) {
    // Session reports need the multithreaded apartment.
    unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
    let mut worker = Worker::new(shared, sink, mail);
    worker.begin();
    let done = worker.work(inbox);
    worker.end();
    if let Some(done) = done { let _ = done.send(()); }
}

impl Worker {
    fn new(shared: Arc<Shared>, sink: Sink<AudioEvent>, mail: Mail) -> Worker {
        Worker {
            shared, sink, ready: false, later: Vec::new(),
            devices: None, output: None, input: None, serial: 0, level_set: None,
            active: HashSet::new(), links: HashMap::new(), asking: HashMap::new(), announced: HashMap::new(),
            apps: Apps::default(), playing: Sessions::new(eRender, mail.clone()), recording: None, camera: None, cameras: HashMap::new(),
            media: Media::new(mail.clone()), metering: false, meters: None, mail,
        }
    }

    fn begin(&mut self) {
        self.connect();
        self.watch_privacy(true);
        let _ = self.media.request();
        self.ready = true;
        self.emit(AudioEvent::Ready);
    }

    /// Finds the devices and has their news sent here. Right after signing in the audio service may not be up yet.
    fn connect(&mut self) {
        let connected = devices::enumerator().and_then(|from| {
            let news: IMMNotificationClient = DeviceNews(self.mail.clone()).into();
            unsafe { from.RegisterEndpointNotificationCallback(&news)? };
            Ok((from, news))
        });
        let Ok(connected) = connected else { return self.after(Duration::from_secs(5), Task::Connect) };
        self.devices = Some(connected);
        self.attach_output();
        self.attach_input();
        self.refresh_devices();
        self.active = self.shared.lock().outputs.iter().map(|d| d.id.clone()).collect();
        self.scan(eRender);
        self.scan(eCapture);
        self.ask_default();
    }

    fn end(&mut self) {
        self.camera = None;
        self.recording = None;
        self.meters = None;
        self.playing.release();
        (self.output, self.input) = (None, None);
        self.media.release();
        if let Some((from, news)) = self.devices.take() { unsafe { let _ = from.UnregisterEndpointNotificationCallback(&news); } }
    }

    /// Until told to quit; gives back whom to tell when all is put away.
    fn work(&mut self, inbox: Receiver<Msg>) -> Option<Sender<()>> {
        loop {
            let next = self.later.iter().map(|(at, _)| *at).min();
            let msg = match next {
                None => Some(inbox.recv().ok()?),
                Some(at) => match inbox.recv_timeout(at.saturating_duration_since(Instant::now())) {
                    Ok(msg) => Some(msg),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return None,
                },
            };
            match msg {
                Some(Msg::Quit(done)) => return Some(done),
                Some(msg) => self.handle(msg),
                None => {}
            }
            let now = Instant::now();
            while let Some(i) = self.later.iter().position(|(at, _)| *at <= now) {
                let (_, task) = self.later.swap_remove(i);
                self.perform(task);
            }
        }
    }

    /// In a moment; with one already waiting, that one does.
    fn soon(&mut self, task: Task) {
        if !self.later.iter().any(|(_, t)| *t == task) { self.later.push((Instant::now() + GATHER, task)); }
    }

    /// So long after now, however often it was put off before.
    fn after(&mut self, wait: Duration, task: Task) {
        self.later.retain(|(_, t)| *t != task);
        self.later.push((Instant::now() + wait, task));
    }

    /// The first look at everything is not news.
    fn emit(&self, event: AudioEvent) { if self.ready { (self.sink)(event); } }

    fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Level => self.apply_level(),
            Msg::AppLevels => self.apply_app_levels(),
            Msg::Nudge(by) => self.nudge(by),
            Msg::Mute(muted) => self.mute(muted),
            Msg::AppMute(id, muted) => {
                for s in self.playing.list.iter_mut().filter(|s| s.is(&id)) { let _ = s.set_muted(muted); }
                self.publish_mixer();
            }
            Msg::MicrophoneMute(muted) => self.mute_microphone(muted),
            Msg::SetDefault(id) => { let _ = devices::set_default(&id); } // refused: nothing changes; else a report follows
            Msg::Meter(on) => {
                self.metering = on;
                self.meters = None;
                if on { self.read_peaks(); self.shared.quiet(); } // drops the peak gathered while nobody looked
            }
            Msg::Peaks => if self.metering { self.read_peaks() },
            Msg::Privacy(on) => self.watch_privacy(on),
            Msg::HidePlayers(apps) => { self.media.hide(apps); self.publish_media(true); }
            Msg::Player(id, command) => if self.media.command(id, command) {
                self.publish_media(true);
                self.after(Duration::from_millis(1500), Task::Timeline(id)); // it may have refused
            },
            Msg::Quit(_) => {}

            Msg::EndpointVolume { serial, level, muted } => {
                if self.output.as_ref().is_some_and(|o| o.serial == serial) { self.note_volume(level, muted); }
                // A microphone's level is of no interest, and unchanged states are sorted out there.
                if self.input.as_ref().is_some_and(|i| i.serial == serial) { self.note_microphone(Microphone { available: true, muted }); }
            }
            Msg::DefaultChanged(flow) if flow == eRender => {
                self.attach_output();
                self.refresh_devices();
                let container = self.default_output().map(|d| d.container);
                let announced = container.and_then(|c| self.announced.get(&c)).is_some_and(|(on, at)| *on && at.elapsed() < SAME_NEWS);
                self.emit(AudioEvent::OutputChanged { announced });
                self.ask_default();
            }
            Msg::DefaultChanged(_) => { self.attach_input(); self.refresh_devices(); }
            Msg::DeviceState { id, active } => self.note_device(id, active),
            Msg::DeviceTouched(id) => self.touched(&id),
            Msg::Link { device, why, link } => self.note_link(device, why, link),
            Msg::SessionsMoved(flow) => self.soon(Task::Sessions(flow == eRender)),
            Msg::SessionState { flow, key, state } => {
                if flow == eRender {
                    if self.playing.note_state(key, state) { self.publish_mixer(); }
                    if state == AudioSessionStateExpired { self.meters = None; }
                } else if self.recording.as_mut().is_some_and(|r| r.note_state(key, state)) {
                    self.publish_privacy();
                }
            }
            Msg::SessionVolume { key, level, muted } => if self.playing.note_volume(key, level, muted) { self.publish_mixer() },
            Msg::Cameras(cameras) => if self.recording.is_some() {
                for (link, processes) in cameras {
                    let apps = processes.into_iter().filter(|p| *p != 0 && *p != std::process::id()).filter_map(|p| self.apps.of(p)).collect();
                    self.cameras.insert(link, apps);
                }
                self.publish_privacy();
            },

            Msg::MediaManager(manager) => { self.media.attach(manager); self.publish_media(true); }
            Msg::PlayersMoved => { self.media.list(); self.publish_media(true); }
            Msg::PlayerTrack(id) => self.media.ask(id),
            Msg::PlayerPlayback(id) => { let news = self.media.read_playback(id); self.publish_media(news); }
            Msg::PlayerTimeline(id) => { let news = self.media.read_timeline(id); self.publish_media(news); }
            Msg::PlayerProperties { id, asked, properties } => if self.media.note_properties(id, asked, properties) { self.publish_media(true) },
            Msg::PlayerCover { id, asked, bytes } => if self.media.note_cover(id, asked, bytes) { self.publish_media(true) },
        }
    }

    fn perform(&mut self, task: Task) {
        match task {
            Task::Connect => {
                self.connect();
                // Nothing to announce, but there is a volume to show now.
                if self.devices.is_some() { self.emit(AudioEvent::OutputChanged { announced: true }); }
            }
            Task::Devices => self.refresh_devices(),
            Task::Sessions(playing) => self.scan(if playing { eRender } else { eCapture }),
            Task::Settle => self.settle(),
            Task::BatteryLater(device) => self.ask(device, Why::BatteryLater),
            Task::Timeline(id) => { let news = self.media.read_timeline(id); self.publish_media(news); }
        }
    }

    // ---- Volume -------------------------------------------------------------------------------

    fn attach(&mut self, flow: EDataFlow) -> Option<(Endpoint, f32, bool)> {
        self.serial += 1; // what the old one still had to say is not about the new one
        let endpoint = Endpoint::open(&self.devices.as_ref()?.0, flow, self.serial, self.mail.clone()).ok()?;
        let (level, muted) = endpoint.read().ok()?;
        Some((endpoint, level, muted))
    }

    fn attach_output(&mut self) {
        self.output = None;
        self.level_set = None;
        let found = self.attach(eRender);
        let mut state = self.shared.lock();
        state.want_level = None; // meant for the old one
        state.volume = found.as_ref().map(|(_, level, muted)| Volume { available: true, level: *level, muted: *muted }).unwrap_or_default();
        drop(state);
        self.output = found.map(|f| f.0);
    }

    fn put_level(&mut self, level: f32) {
        let Some(output) = &self.output else { return };
        unsafe { let _ = output.volume.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), &OURS); }
        self.level_set = Some(Instant::now());
        self.after(SETTLE, Task::Settle);
    }

    fn apply_level(&mut self) {
        let want = self.shared.lock().want_level.take();
        if let Some(level) = want { self.put_level(level); }
    }

    /// Snapped to whole percents.
    fn nudge(&mut self, by: f32) {
        self.apply_level();
        let Some(Ok((level, muted))) = self.output.as_ref().map(Endpoint::read) else { return };
        let next = (((level + by) * 100.0).round() / 100.0).clamp(0.0, 1.0);
        if muted && by > 0.0 { self.mute_quietly(false); }
        self.put_level(next);
        self.shared.lock().volume.level = next;
        self.emit_volume();
    }

    fn mute(&mut self, muted: Option<bool>) {
        let Some(Ok((_, now))) = self.output.as_ref().map(Endpoint::read) else { return };
        self.mute_quietly(muted.unwrap_or(!now));
        self.emit_volume();
    }

    fn mute_quietly(&mut self, muted: bool) {
        let Some(output) = &self.output else { return };
        if unsafe { output.volume.SetMute(muted, &OURS) }.is_ok() { self.shared.lock().volume.muted = muted; }
    }

    /// Somebody else changed it: Windows, a key, another app. Also the device itself, answering a change of ours.
    fn note_volume(&mut self, level: f32, muted: bool) {
        let mut state = self.shared.lock();
        let setting = state.want_level.is_some() || self.level_set.is_some_and(|at| at.elapsed() < SETTLE);
        let news = !setting || state.volume.muted != muted;
        state.volume.muted = muted;
        if !setting { state.volume.level = level; }
        drop(state);
        if news { self.emit_volume(); }
    }

    /// The volume was set and left alone since: what is it really?
    fn settle(&mut self) {
        self.level_set = None;
        let Some(Ok((level, muted))) = self.output.as_ref().map(Endpoint::read) else { return };
        let mut state = self.shared.lock();
        if state.want_level.is_some() { return; }
        // Rounded by the device is no news; a press of a volume key, two percent, is.
        let news = (state.volume.level - level).abs() > 0.015 || state.volume.muted != muted;
        (state.volume.level, state.volume.muted) = (level, muted);
        drop(state);
        if news { self.emit_volume(); }
    }

    fn emit_volume(&self) {
        let Volume { level, muted, .. } = self.shared.lock().volume;
        self.emit(AudioEvent::Volume { level, muted });
    }

    // ---- Microphone ---------------------------------------------------------------------------

    fn attach_input(&mut self) {
        self.input = None;
        let found = self.attach(eCapture);
        // A different microphone (or none) may well be in a different state.
        let microphone = Microphone { available: found.is_some(), muted: found.as_ref().is_some_and(|f| f.2) };
        self.input = found.map(|f| f.0);
        self.note_microphone(microphone);
    }

    fn mute_microphone(&mut self, muted: Option<bool>) {
        let Some(input) = &self.input else { return };
        let Ok((_, now)) = input.read() else { return };
        let muted = muted.unwrap_or(!now);
        if unsafe { input.volume.SetMute(muted, &OURS) }.is_ok() { self.note_microphone(Microphone { available: true, muted }); }
    }

    fn note_microphone(&mut self, now: Microphone) {
        if std::mem::replace(&mut self.shared.lock().microphone, now) == now { return; }
        self.emit(AudioEvent::Microphone { available: now.available, muted: now.muted });
        self.publish_privacy();
    }

    // ---- Devices ------------------------------------------------------------------------------

    fn default_output(&self) -> Option<Device> { self.shared.lock().outputs.iter().find(|d| d.default).cloned() }

    fn refresh_devices(&mut self) {
        let Some((from, _)) = &self.devices else { return };
        let list = |flow| {
            let mut found = devices::list(from, flow);
            for d in &mut found { (d.bluetooth, d.battery) = self.links.get(&d.container).copied().unwrap_or_default(); }
            found
        };
        let (outputs, inputs) = (list(eRender), list(eCapture));
        let mut state = self.shared.lock();
        if state.outputs[..] == outputs[..] && state.inputs[..] == inputs[..] { return; }
        (state.outputs, state.inputs) = (outputs.into(), inputs.into());
        drop(state);
        self.emit(AudioEvent::DevicesChanged);
    }

    /// A device came, went or was renamed; a device's sessions come and go with it.
    fn touched(&mut self, id: &str) {
        self.soon(Task::Devices);
        self.soon(Task::Sessions(devices::flow_of(id) == eRender));
    }

    fn note_device(&mut self, id: String, active: bool) {
        self.touched(&id);
        if devices::flow_of(&id) != eRender { return; }
        let news = if active { self.active.insert(id.clone()) } else { self.active.remove(&id) };
        let Some((from, _)) = self.devices.as_ref().filter(|_| news) else { return };
        let Ok(device) = devices::find(from, &id) else { return };
        let why = if active { Why::Connected } else { Why::Disconnected };
        // Its other endpoint (e.g. hands-free) is being looked at.
        if self.asking.get(&device.container) == Some(&why) { return; }
        self.ask(Box::new(device), why);
    }

    fn ask_default(&mut self) {
        if let Some(device) = self.default_output() { self.ask(Box::new(device), Why::Default); }
    }

    fn ask(&mut self, device: Box<Device>, why: Why) {
        if device.container == GUID::zeroed() {
            if matches!(why, Why::Connected | Why::Disconnected) { self.announce(&device, why == Why::Connected, (false, None)); }
            return;
        }
        if matches!(why, Why::Connected | Why::Disconnected) { self.asking.insert(device.container, why); }
        let (container, mail) = (device.container, self.mail.clone());
        if devices::ask_link(container, move |link| mail.post(Msg::Link { device, why, link })).is_err() { self.asking.remove(&container); }
    }

    fn note_link(&mut self, device: Box<Device>, why: Why, link: Link) {
        let container = device.container;
        let current = match why {
            Why::Default => true,
            Why::BatteryLater => self.asking.get(&container) == Some(&Why::Connected),
            _ => self.asking.get(&container) == Some(&why),
        };
        if !current { return; } // it went again before the answer came
        let (bluetooth, battery) = link;
        self.links.insert(container, if why == Why::Disconnected { (bluetooth, None) } else { link });
        self.refresh_devices();
        match why {
            Why::Default => return,
            Why::BatteryLater => {
                if battery.is_some() {
                    self.emit(AudioEvent::Connected { id: device.id, name: device.name, bluetooth, connected: true, battery });
                }
            }
            _ => {
                let connected = why == Why::Connected;
                let announced = self.announce(&device, connected, link);
                if announced && connected && bluetooth && battery.is_none() {
                    // The battery level often arrives a moment after the connection.
                    self.after(Duration::from_secs(2), Task::BatteryLater(device));
                    return;
                }
            }
        }
        self.asking.remove(&container);
    }

    /// False if that has been said already, about another endpoint of the same device.
    fn announce(&mut self, device: &Device, connected: bool, (bluetooth, battery): Link) -> bool {
        if device.container != GUID::zeroed() {
            if self.announced.get(&device.container).is_some_and(|(on, at)| *on == connected && at.elapsed() < SAME_NEWS) { return false; }
            self.announced.insert(device.container, (connected, Instant::now()));
        }
        let battery = battery.filter(|_| connected);
        self.emit(AudioEvent::Connected { id: device.id.clone(), name: device.name.clone(), bluetooth, connected, battery });
        true
    }

    // ---- Sessions: the mixer, the meter, the lights --------------------------------------------

    fn scan(&mut self, flow: EDataFlow) {
        let Some((from, _)) = &self.devices else { return };
        if flow == eRender {
            self.playing.scan(from, &mut self.apps);
            self.meters = None;
            self.publish_mixer();
        } else if let Some(recording) = &mut self.recording {
            recording.scan(from, &mut self.apps);
            self.publish_privacy();
        }
    }

    fn apply_app_levels(&mut self) {
        let want = std::mem::take(&mut self.shared.lock().want_app_levels);
        for (id, level) in want {
            for s in self.playing.list.iter_mut().filter(|s| s.is(&id)) { let _ = s.set_level(level); }
        }
        self.publish_mixer();
    }

    fn publish_mixer(&mut self) {
        let mut apps = mix(self.playing.list.iter().map(|s| &s.voice));
        let mut state = self.shared.lock();
        // A slider may be further along than what has been set.
        for (id, level) in &state.want_app_levels {
            if let Some(app) = apps.iter_mut().find(|a| a.id == *id) { app.level = *level; }
        }
        if state.mixer[..] == apps[..] { return; }
        state.mixer = apps.into();
        drop(state);
        self.emit(AudioEvent::Mixer);
    }

    fn read_peaks(&mut self) {
        // The bars follow the player, not the whole mix: a voice chat or a game doesn't move them.
        let app = self.media.shown().map(|p| p.app.as_str()).unwrap_or("");
        if self.meters.as_ref().is_none_or(|(of, _)| of != app) {
            let sessions = self.playing.list.iter().filter(|s| !s.voice.system && same_app(app, &s.voice.app.exe, s.voice.app.family.as_deref()));
            self.meters = Some((app.to_string(), sessions.filter_map(|s| s.meter()).collect()));
        }
        let own = self.meters.as_ref().map(|(_, m)| &m[..]).unwrap_or_default();
        // An app without sessions of its own: everything that plays.
        let meters = if own.is_empty() { self.output.as_ref().and_then(|o| o.meter.as_ref()).map(std::slice::from_ref).unwrap_or_default() } else { own };
        let peaks = meters.iter().filter_map(|m| peak(m).ok()).fold([0f32; 2], |a, b| [a[0].max(b[0]), a[1].max(b[1])]);
        self.shared.set_peaks(peaks);
    }

    fn watch_privacy(&mut self, on: bool) {
        if on == self.recording.is_some() { return; }
        self.cameras.clear();
        if on {
            self.recording = Some(Sessions::new(eCapture, self.mail.clone()));
            self.scan(eCapture);
            self.camera = CameraWatch::start(self.mail.clone());
        } else {
            (self.recording, self.camera) = (None, None);
            self.publish_privacy();
        }
    }

    fn publish_privacy(&mut self) {
        let next = match &self.recording {
            None => PrivacyState::default(),
            Some(recording) => {
                let me = std::process::id();
                let users: Vec<App> = recording.list.iter().map(|s| &s.voice)
                    .filter(|v| v.active && v.process != 0 && v.process != me).map(|v| v.app.clone()).collect();
                let cameras: Vec<App> = self.cameras.values().flatten().cloned().collect();
                let state = self.shared.lock();
                privacy::state(&users, &cameras, state.microphone.muted, state.privacy.call.as_ref())
            }
        };
        let mut state = self.shared.lock();
        if state.privacy == next { return; }
        state.privacy = next.clone();
        drop(state);
        self.emit(AudioEvent::Privacy(next));
    }

    // ---- Media --------------------------------------------------------------------------------

    /// Regular reports of the position are for the snapshot only.
    fn publish_media(&mut self, news: bool) {
        let mut state = self.shared.lock();
        (state.players, state.player) = (self.media.players().into(), self.media.shown().map(|p| p.id));
        drop(state);
        if news { self.emit(AudioEvent::Media); }
    }
}

/// The loudest the left and the right channel were since the last call.
fn peak(meter: &IAudioMeterInformation) -> Result<[f32; 2]> {
    unsafe {
        let (mut all, channels) = ([0f32; 32], meter.GetMeteringChannelCount()? as usize);
        // The call wants every channel; the first two are front left and right.
        if (2..=all.len()).contains(&channels) {
            meter.GetChannelsPeakValues(&mut all[..channels])?;
            Ok([all[0], all[1]])
        } else {
            meter.GetPeakValue().map(|p| [p, p])
        }
    }
}

impl Shared {
    fn set_peaks(&self, peaks: [f32; 2]) {
        for (slot, p) in self.peaks.iter().zip(peaks) { slot.store(p.to_bits(), Relaxed); }
        self.asked.store(false, Relaxed);
    }
    pub(crate) fn quiet(&self) { for slot in &self.peaks { slot.store(0, Relaxed); } }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    /// A worker that knows no devices and only hears what it is told here.
    fn worker() -> (Worker, Receiver<AudioEvent>) {
        let ((news, events), (mail, _)) = (mpsc::channel(), mpsc::channel());
        let mut worker = Worker::new(Arc::default(), Arc::new(move |e| { let _ = news.send(e); }), Mail(mail));
        worker.ready = true;
        (worker, events)
    }

    fn headset(id: &str) -> Box<Device> {
        Box::new(Device {
            id: id.into(), name: "WH-1000XM5".into(), description: "Headphones".into(), headphones: true, default: false,
            bluetooth: false, battery: None, container: GUID::from_u128(7),
        })
    }

    #[test]
    fn a_dragged_slider_is_left_alone() {
        let (mut w, events) = worker();
        w.shared.lock().volume = Volume { available: true, level: 0.6, muted: false };
        w.level_set = Some(Instant::now());
        w.note_volume(0.4, false); // the device answering an earlier position
        assert_eq!(w.shared.lock().volume.level, 0.6);
        assert!(events.try_recv().is_err());
        w.note_volume(0.4, true); // somebody muting it meanwhile is news, the level with it is not
        assert!(matches!(events.try_recv(), Ok(AudioEvent::Volume { level: 0.6, muted: true })));
        // Set, but not yet by this thread.
        (w.level_set, w.shared.lock().want_level) = (None, Some(0.7));
        w.note_volume(0.4, true);
        assert_eq!(w.shared.lock().volume.level, 0.6);
    }

    #[test]
    fn a_volume_key_at_the_end_still_shows() {
        let (mut w, events) = worker();
        w.shared.lock().volume = Volume { available: true, level: 1.0, muted: false };
        w.note_volume(1.0, false);
        assert!(matches!(events.try_recv(), Ok(AudioEvent::Volume { level: 1.0, muted: false })));
    }

    #[test]
    fn a_headset_is_announced_once_and_its_battery_later() {
        let (mut w, events) = worker();
        let container = GUID::from_u128(7);
        w.asking.insert(container, Why::Connected);
        w.note_link(headset("a"), Why::Connected, (true, None));
        assert!(matches!(events.try_recv(), Ok(AudioEvent::Connected { bluetooth: true, connected: true, battery: None, .. })));
        assert!(w.later.iter().any(|(_, t)| *t == Task::BatteryLater(headset("a"))));
        w.note_link(headset("a"), Why::BatteryLater, (true, Some(80)));
        assert!(matches!(events.try_recv(), Ok(AudioEvent::Connected { connected: true, battery: Some(80), .. })));
        assert!(w.asking.is_empty() && w.links[&container] == (true, Some(80)));
        // Its hands-free endpoint a moment later is the same news.
        w.asking.insert(container, Why::Connected);
        w.note_link(headset("b"), Why::Connected, (true, Some(80)));
        assert!(events.try_recv().is_err() && w.asking.is_empty());
        // Going away is another; the battery is not told then.
        w.asking.insert(container, Why::Disconnected);
        w.note_link(headset("a"), Why::Disconnected, (true, Some(80)));
        assert!(matches!(events.try_recv(), Ok(AudioEvent::Connected { connected: false, battery: None, .. })));
    }

    #[test]
    fn gone_before_the_battery_was_known() {
        let (mut w, events) = worker();
        w.asking.insert(GUID::from_u128(7), Why::Disconnected);
        w.note_link(headset("a"), Why::BatteryLater, (true, Some(80)));
        assert!(events.try_recv().is_err());
    }

    #[test]
    fn waiting_tasks() {
        let (mut w, _events) = worker();
        w.soon(Task::Devices);
        let first = w.later[0].0;
        w.soon(Task::Devices);
        assert!(w.later.len() == 1 && w.later[0].0 == first);
        w.after(SETTLE, Task::Settle);
        let first = w.later[1].0;
        std::thread::sleep(Duration::from_millis(2));
        w.after(SETTLE, Task::Settle);
        assert!(w.later.len() == 2 && w.later[1].0 > first);
    }

    /// What Windows calls, called here: the reports reach the right message.
    #[test]
    fn reports_become_messages() {
        let (mail, inbox) = mpsc::channel();
        let volume: IAudioEndpointVolumeCallback = VolumeNews { serial: 3, mail: Mail(mail) }.into();
        let mut data = AUDIO_VOLUME_NOTIFICATION_DATA { fMasterVolume: 0.25, bMuted: true.into(), ..Default::default() };
        unsafe { volume.OnNotify(&mut data).unwrap() };
        assert!(matches!(inbox.try_recv(), Ok(Msg::EndpointVolume { serial: 3, level: 0.25, muted: true })));
        data.guidEventContext = OURS;
        unsafe { volume.OnNotify(&mut data).unwrap() };
        assert!(inbox.try_recv().is_err());
    }

    /// Reads the real output's meter, if there is one.
    #[test]
    fn the_meter_answers() {
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        let (mail, _inbox) = mpsc::channel();
        let Ok(output) = devices::enumerator().and_then(|d| Endpoint::open(&d, eRender, 1, Mail(mail))) else { return };
        let peaks = peak(output.meter.as_ref().unwrap()).unwrap();
        assert!(peaks.iter().all(|p| (0.0..=1.0).contains(p)), "{peaks:?}");
    }
}
