// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Audio sessions: who plays (the volume mixer) and who records (the microphone light).

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use windows::{
    Win32::{
        Foundation::S_OK,
        Media::Audio::{Endpoints::IAudioMeterInformation, *},
        System::Com::CLSCTX_ALL,
    },
    core::{BOOL, GUID, Interface, PCWSTR, Ref, Result, implement},
};

use crate::{
    devices,
    process::{App, Apps, resolve},
    worker::{Mail, Msg, OURS},
};

/// An app in the volume mixer, with all its sessions on all outputs.
#[derive(Clone, Debug, PartialEq)]
pub struct MixerApp {
    /// For `Audio::set_app_volume` and `set_app_muted`; stays the same as long as the app does.
    pub id: String,
    pub name: String,
    /// The executable, for its icon; empty for the system sounds.
    pub path: String,
    /// A Store app's id.
    pub app_id: Option<String>,
    pub level: f32,
    pub muted: bool,
    /// It has a running stream right now (possibly a silent one).
    pub playing: bool,
    /// The system sounds: name them yourself, Windows' name for them may be missing.
    pub system: bool,
}

/// What is known about one session.
#[derive(Clone, Debug, Default)]
pub(crate) struct Voice {
    pub process: u32,
    pub app: App,
    /// The name the app gave the session itself; WebView2 names the program it is embedded in here.
    pub label: String,
    pub system: bool,
    pub active: bool,
    pub level: f32,
    pub muted: bool,
}

impl Voice {
    fn id(&self) -> String {
        if self.system { return "system".into(); }
        let id = self.app.app_id.as_ref().unwrap_or(if self.app.path.is_empty() { &self.app.exe } else { &self.app.path }).to_lowercase();
        // One runtime, many programs: only the label tells them apart.
        if self.embedded() { format!("{id}|{}", self.label) } else { id }
    }
    fn embedded(&self) -> bool { self.app.exe.eq_ignore_ascii_case("msedgewebview2") && !self.label.is_empty() }
}

/// One entry per app, by name, the system sounds last. An app counts as loud as its loudest session, and as muted
/// when all are; running sessions go first, what an idle one was left at says little.
pub(crate) fn mix<'a>(voices: impl Iterator<Item = &'a Voice>) -> Vec<MixerApp> {
    let mut apps: Vec<MixerApp> = Vec::new();
    for v in voices {
        let id = v.id();
        if id.is_empty() { continue; }
        let Some(app) = apps.iter_mut().find(|a| a.id == id) else {
            let name = if v.system || v.embedded() { &v.label } else { &v.app.name };
            apps.push(MixerApp {
                id, name: name.clone(), path: v.app.path.clone(), app_id: v.app.app_id.clone(),
                level: v.level, muted: v.muted, playing: v.active, system: v.system,
            });
            continue;
        };
        if v.active == app.playing {
            app.level = app.level.max(v.level);
            app.muted &= v.muted;
        } else if v.active {
            (app.level, app.muted, app.playing) = (v.level, v.muted, true);
        }
    }
    apps.sort_by_cached_key(|a| (a.system, a.name.to_lowercase(), a.id.clone()));
    apps
}

pub(crate) struct Session {
    key: u32,
    pub voice: Voice,
    control: IAudioSessionControl2,
    events: IAudioSessionEvents,
}

impl Session {
    pub fn set_level(&mut self, level: f32) -> Result<()> {
        unsafe { self.control.cast::<ISimpleAudioVolume>()?.SetMasterVolume(level, &OURS)? };
        self.voice.level = level;
        Ok(())
    }
    pub fn set_muted(&mut self, muted: bool) -> Result<()> {
        unsafe { self.control.cast::<ISimpleAudioVolume>()?.SetMute(muted, &OURS)? };
        self.voice.muted = muted;
        Ok(())
    }
    pub fn is(&self, id: &str) -> bool { self.voice.id() == id }
    /// An audio session object is also its own meter.
    pub fn meter(&self) -> Option<IAudioMeterInformation> { self.control.cast().ok() }
}

impl Drop for Session {
    fn drop(&mut self) { unsafe { let _ = self.control.UnregisterAudioSessionNotification(&self.events); } }
}

struct Manager { manager: IAudioSessionManager2, news: IAudioSessionNotification }

impl Drop for Manager {
    fn drop(&mut self) { unsafe { let _ = self.manager.UnregisterSessionNotification(&self.news); } }
}

/// The sessions on every device of one side, kept up to date by Windows' reports. A new session or device means
/// listing them again (needs the multithreaded apartment); a state or volume change is just noted.
pub(crate) struct Sessions { flow: EDataFlow, mail: Mail, managers: Vec<Manager>, pub list: Vec<Session> }

impl Sessions {
    pub fn new(flow: EDataFlow, mail: Mail) -> Sessions { Sessions { flow, mail, managers: Vec::new(), list: Vec::new() } }

    pub fn release(&mut self) { self.list.clear(); self.managers.clear(); }

    pub fn scan(&mut self, from: &IMMDeviceEnumerator, apps: &mut Apps) {
        self.release();
        for device in devices::active(from, self.flow) {
            let _ = self.watch(&device, apps); // a device on its way out is reported next
        }
    }

    fn watch(&mut self, device: &IMMDevice, apps: &mut Apps) -> Result<()> {
        unsafe {
            let manager = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)?;
            // New sessions are only reported once an enumerator exists. The second one is for looking: it also has
            // what came before the registration.
            let _first = manager.GetSessionEnumerator()?;
            let news: IAudioSessionNotification = NewSession(self.flow, self.mail.clone()).into();
            manager.RegisterSessionNotification(&news)?;
            let sessions = manager.GetSessionEnumerator()?;
            self.managers.push(Manager { manager, news });
            for i in 0..sessions.GetCount()? {
                if let Ok(Some(session)) = sessions.GetSession(i).and_then(|s| self.open(s.cast()?, apps)) { self.list.push(session); }
            }
            Ok(())
        }
    }

    /// None for a session that is over but still listed.
    fn open(&self, control: IAudioSessionControl2, apps: &mut Apps) -> Result<Option<Session>> {
        static KEYS: AtomicU32 = AtomicU32::new(1);
        let key = KEYS.fetch_add(1, Relaxed);
        unsafe {
            let events: IAudioSessionEvents = SessionNews { key, flow: self.flow, mail: self.mail.clone() }.into();
            control.RegisterAudioSessionNotification(&events)?;
            let mut session = Session { key, voice: Voice::default(), control, events };
            let state = session.control.GetState()?;
            if state == AudioSessionStateExpired { return Ok(None); }
            let voice = &mut session.voice;
            voice.active = state == AudioSessionStateActive;
            voice.system = session.control.IsSystemSoundsSession() == S_OK;
            voice.process = session.control.GetProcessId().unwrap_or(0);
            voice.label = session.control.GetDisplayName().map(devices::take).map(resolve).unwrap_or_default();
            if !voice.system && voice.process != 0 {
                let Some(app) = apps.of(voice.process) else { return Ok(None) };
                voice.app = app;
            }
            if self.flow == eRender {
                let volume = session.control.cast::<ISimpleAudioVolume>()?;
                (voice.level, voice.muted) = (volume.GetMasterVolume()?, volume.GetMute()?.as_bool());
            }
            Ok(Some(session))
        }
    }

    /// Started, stopped or over. False if it isn't ours (any more).
    pub fn note_state(&mut self, key: u32, state: AudioSessionState) -> bool {
        let Some(at) = self.list.iter().position(|s| s.key == key) else { return false };
        if state == AudioSessionStateExpired { self.list.remove(at); } else { self.list[at].voice.active = state == AudioSessionStateActive; }
        true
    }

    pub fn note_volume(&mut self, key: u32, level: f32, muted: bool) -> bool {
        let Some(session) = self.list.iter_mut().find(|s| s.key == key) else { return false };
        (session.voice.level, session.voice.muted) = (level, muted);
        true
    }
}

// Core Audio calls these on its own threads; they only leave a message.

#[implement(IAudioSessionNotification)]
struct NewSession(EDataFlow, Mail);

impl IAudioSessionNotification_Impl for NewSession_Impl {
    fn OnSessionCreated(&self, _: Ref<IAudioSessionControl>) -> Result<()> { self.1.post(Msg::SessionsMoved(self.0)); Ok(()) }
}

#[implement(IAudioSessionEvents)]
struct SessionNews { key: u32, flow: EDataFlow, mail: Mail }

impl IAudioSessionEvents_Impl for SessionNews_Impl {
    fn OnSimpleVolumeChanged(&self, level: f32, muted: BOOL, by: *const GUID) -> Result<()> {
        // Our own changes are in the snapshot already; coming back late, they would fight a slider being dragged.
        if self.flow == eRender && unsafe { by.as_ref() } != Some(&OURS) {
            self.mail.post(Msg::SessionVolume { key: self.key, level, muted: muted.as_bool() });
        }
        Ok(())
    }
    fn OnStateChanged(&self, state: AudioSessionState) -> Result<()> {
        self.mail.post(Msg::SessionState { flow: self.flow, key: self.key, state });
        Ok(())
    }
    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> Result<()> { self.mail.post(Msg::SessionsMoved(self.flow)); Ok(()) }
    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> { self.mail.post(Msg::SessionsMoved(self.flow)); Ok(()) }
    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> { Ok(()) }
    fn OnChannelVolumeChanged(&self, _: u32, _: *const f32, _: u32, _: *const GUID) -> Result<()> { Ok(()) }
    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> Result<()> { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn voice(exe: &str, active: bool, level: f32, muted: bool) -> Voice {
        let app = App { name: exe.to_string(), exe: exe.into(), path: format!(r"C:\{exe}.exe"), ..App::default() };
        Voice { process: 7, app, active, level, muted, ..Voice::default() }
    }

    #[test]
    fn one_entry_per_app() {
        let system = Voice { system: true, label: "System Sounds".into(), level: 1.0, ..Voice::default() };
        let all = [system, voice("brave", false, 1.0, true), voice("Discord", true, 0.5, false), voice("Brave", true, 0.4, false), voice("brave", true, 0.6, true)];
        let apps = mix(all.iter());
        assert_eq!(apps.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["brave", "Discord", "System Sounds"]);
        // The idle tab at full volume doesn't count, and one of the two running ones can be heard.
        assert_eq!((apps[0].level, apps[0].muted, apps[0].playing), (0.6, false, true));
        assert!(apps[2].system && apps[2].id == "system");
    }

    #[test]
    fn embedded_browsers_are_their_programs() {
        let mut teams = voice("msedgewebview2", true, 1.0, false);
        let mut chat = teams.clone();
        (teams.label, chat.label) = ("Microsoft Teams".into(), "WhatsApp".into());
        assert_eq!(mix([teams, chat].iter()).iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["Microsoft Teams", "WhatsApp"]);
    }
}
