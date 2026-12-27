// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Which apps use the microphone and the camera right now, and whether that means a call. The microphone's come from
//! the recording sessions in Core Audio, the camera's from the camera frame server, through Media Foundation. Both
//! push changes. (Windows' own record of it, the CapabilityAccessManager consent store, is no longer kept up to date
//! by newer builds.)

use std::time::Instant;

use windows::{
    Win32::{
        Foundation::HMODULE,
        Media::MediaFoundation::*,
        System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    },
    core::{HRESULT, IUnknown, Interface, PCSTR, PCWSTR, Ref, Result, implement, s, w},
};

use crate::{
    process::{App, text},
    worker::{Mail, Msg},
};

/// Apps whose use of the microphone means a call (executable names).
const CALL_APPS: [&str; 15] = [
    "Discord", "DiscordPTB", "DiscordCanary", "ms-teams", "Teams", "Zoom", "Slack", "Skype", "WhatsApp", "WhatsApp.Root",
    "Telegram", "Signal", "Viber", "CiscoCollabHost", "Webex",
];

/// An app using the microphone or the camera.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppUse {
    /// What to show, e.g. "Microsoft Teams".
    pub name: String,
    /// The executable's name without ".exe", e.g. "ms-teams".
    pub exe: String,
    /// The executable, for its icon; empty if unknown.
    pub path: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Call { pub app: AppUse, pub since: Instant }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PrivacyState {
    /// By name, each once.
    pub microphone: Vec<AppUse>,
    /// The default microphone is muted: the apps still hold it, they just get silence.
    pub muted: bool,
    pub camera: Vec<AppUse>,
    /// A call app has the microphone. Discord keeps it for as long as one is in a voice channel.
    pub call: Option<Call>,
}

pub(crate) fn state(microphone: &[App], camera: &[App], muted: bool, call: Option<&Call>) -> PrivacyState {
    PrivacyState { microphone: uses(microphone), muted, camera: uses(camera), call: call_of(microphone, call) }
}

fn uses(apps: &[App]) -> Vec<AppUse> {
    let mut all: Vec<AppUse> = apps.iter().map(one).collect();
    all.sort_by_cached_key(|u| (u.name.to_lowercase(), u.exe.to_lowercase()));
    all.dedup_by(|a, b| a.name == b.name);
    all
}

fn one(app: &App) -> AppUse { AppUse { name: app.name.clone(), exe: app.exe.clone(), path: app.path.clone() } }

/// The call goes on for as long as its app records, whatever else starts to.
fn call_of(microphone: &[App], call: Option<&Call>) -> Option<Call> {
    if let Some(call) = call && microphone.iter().any(|a| a.exe.eq_ignore_ascii_case(&call.app.exe)) { return Some(call.clone()); }
    let app = microphone.iter().find(|a| CALL_APPS.iter().any(|c| c.eq_ignore_ascii_case(&a.exe)))?;
    Some(Call { app: one(app), since: Instant::now() })
}

/// Reports from the camera frame server, for as long as it lives. Media Foundation is looked for at run time: the N
/// editions of Windows don't have it, and the program must start there too.
pub(crate) struct CameraWatch { monitor: Option<IMFSensorActivityMonitor>, shutdown: unsafe extern "system" fn() -> HRESULT }

impl CameraWatch {
    pub fn start(mail: Mail) -> Option<CameraWatch> {
        unsafe {
            let library = |name: PCWSTR| LoadLibraryExW(name, None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok();
            let find = |from: HMODULE, name: PCSTR| GetProcAddress(from, name);
            let (platform, sensors) = (library(w!("mfplat.dll"))?, library(w!("mfsensorgroup.dll"))?);
            type Startup = unsafe extern "system" fn(u32, u32) -> HRESULT;
            type Shutdown = unsafe extern "system" fn() -> HRESULT;
            type Create = unsafe extern "system" fn(*mut std::ffi::c_void, *mut *mut std::ffi::c_void) -> HRESULT;
            let startup: Startup = std::mem::transmute(find(platform, s!("MFStartup"))?);
            let shutdown: Shutdown = std::mem::transmute(find(platform, s!("MFShutdown"))?);
            let create: Create = std::mem::transmute(find(sensors, s!("MFCreateSensorActivityMonitor"))?);

            startup(MF_VERSION, MFSTARTUP_LITE).ok().ok()?;
            let mut watch = CameraWatch { monitor: None, shutdown };
            let news: IMFSensorActivitiesReportCallback = CameraNews(mail).into();
            let mut monitor = std::ptr::null_mut();
            create(news.as_raw(), &mut monitor).ok().ok()?;
            let monitor = IUnknown::from_raw(monitor).cast::<IMFSensorActivityMonitor>().ok()?;
            monitor.Start().ok()?;
            watch.monitor = Some(monitor);
            Some(watch)
        }
    }
}

impl Drop for CameraWatch {
    fn drop(&mut self) {
        unsafe {
            if let Some(monitor) = self.monitor.take() { let _ = monitor.Stop(); }
            let _ = (self.shutdown)();
        }
    }
}

#[implement(IMFSensorActivitiesReportCallback)]
struct CameraNews(Mail);

impl IMFSensorActivitiesReportCallback_Impl for CameraNews_Impl {
    fn OnActivitiesReport(&self, report: Ref<IMFSensorActivitiesReport>) -> Result<()> {
        // A camera unplugged in mid-report makes this fail; the next report has the new picture.
        let report = report.ok()?;
        let cameras: Vec<_> = unsafe { (0..report.GetCount()?).map(|i| streaming(&report.GetActivityReport(i)?)).collect::<Result<_>>()? };
        self.0.post(Msg::Cameras(cameras));
        Ok(())
    }
}

/// A camera and the processes taking pictures from it.
fn streaming(camera: &IMFSensorActivityReport) -> Result<(String, Vec<u32>)> {
    unsafe {
        let (mut link, mut written) = ([0u16; 1024], 0);
        camera.GetSymbolicLink(&mut link, &mut written)?;
        let mut processes = Vec::new();
        for i in 0..camera.GetProcessCount()? {
            let activity = camera.GetProcessActivity(i)?;
            if activity.GetStreamingState()?.as_bool() { processes.push(activity.GetProcessId()?); }
        }
        Ok((text(&link), processes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only starts listening; no camera is opened.
    #[test]
    fn the_camera_server_can_be_asked() {
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        let (mail, inbox) = std::sync::mpsc::channel();
        let watch = CameraWatch::start(Mail(mail));
        assert!(watch.is_some());
        if let Ok(Msg::Cameras(cameras)) = inbox.recv_timeout(std::time::Duration::from_secs(1)) { println!("{cameras:?}"); }
    }

    fn app(name: &str, exe: &str) -> App { App { name: name.into(), exe: exe.into(), ..App::default() } }

    #[test]
    fn names_once_and_in_order() {
        let s = state(&[app("OBS Studio", "obs64"), app("discord", "Discord"), app("OBS Studio", "obs-browser")], &[], true, None);
        assert_eq!(s.microphone.iter().map(|u| u.name.as_str()).collect::<Vec<_>>(), ["discord", "OBS Studio"]);
        assert!(s.muted && s.camera.is_empty());
    }

    #[test]
    fn calls() {
        let (discord, teams, recorder) = (app("Discord", "discord"), app("Microsoft Teams", "ms-teams"), app("Sound Recorder", "SoundRec"));
        let of = |mic: &[App], call: Option<&Call>| state(mic, &[], false, call).call;
        assert_eq!(of(&[recorder.clone()], None), None);
        let call = of(&[recorder.clone(), discord.clone()], None).unwrap();
        assert_eq!(call.app.name, "Discord");
        // Another app starting to record, a call one too, doesn't restart the clock.
        assert_eq!(of(&[teams.clone(), recorder.clone(), discord], Some(&call)), Some(call.clone()));
        assert_eq!(of(&[teams], Some(&call)).unwrap().app.name, "Microsoft Teams");
        assert_eq!(of(&[recorder], Some(&call)), None);
    }
}
