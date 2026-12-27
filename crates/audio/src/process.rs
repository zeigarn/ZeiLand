// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Whose sound is it: from a process to the app a person would name.

use std::{collections::HashMap, ffi::c_void};

use windows::{
    ApplicationModel::AppInfo,
    Win32::{
        Foundation::{CloseHandle, HANDLE, WIN32_ERROR},
        Storage::{
            FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
            Packaging::Appx::{GetApplicationUserModelId, GetPackageFamilyName},
        },
        System::{
            Diagnostics::ToolHelp::*,
            Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
        },
        UI::Shell::SHLoadIndirectString,
    },
    core::{HSTRING, PWSTR},
};

/// The app behind a process.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct App {
    /// "Discord", "Brave Browser", "Microsoft Teams".
    pub name: String,
    /// The executable's name without ".exe".
    pub exe: String,
    /// Empty when the process may not be looked into.
    pub path: String,
    pub app_id: Option<String>,
    pub family: Option<String>,
}

struct Process(HANDLE);

impl Process {
    fn open(id: u32) -> Option<Process> { unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok().map(Process) } }

    fn path(&self) -> Option<String> {
        let mut buffer = [0u16; 1024];
        let mut length = buffer.len() as u32;
        unsafe { QueryFullProcessImageNameW(self.0, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut length).ok()? };
        Some(String::from_utf16_lossy(&buffer[..length as usize]))
    }

    /// A Store app's package family name or app id; None for a desktop app.
    fn packaged(&self, ask: unsafe fn(HANDLE, *mut u32, Option<PWSTR>) -> WIN32_ERROR) -> Option<String> {
        let mut buffer = [0u16; 256];
        let mut length = buffer.len() as u32;
        let done = unsafe { ask(self.0, &mut length, Some(PWSTR(buffer.as_mut_ptr()))) };
        (done.0 == 0 && length > 1).then(|| String::from_utf16_lossy(&buffer[..length as usize - 1]))
    }
}

impl Drop for Process {
    fn drop(&mut self) { unsafe { let _ = CloseHandle(self.0); } }
}

/// Looks processes up; the names, which mean reading files, are remembered.
#[derive(Default)]
pub(crate) struct Apps { names: HashMap<String, String> }

impl Apps {
    /// None once the process has gone.
    pub fn of(&mut self, id: u32) -> Option<App> {
        let process = Process::open(id);
        let Some(path) = process.as_ref().and_then(Process::path) else {
            // Protected ones (some games' guards) can't be opened; the process list still names them.
            let exe = listed_name(id)?;
            return Some(App { name: exe.clone(), exe, ..App::default() });
        };
        let process = process?;
        let app_id = process.packaged(GetApplicationUserModelId);
        let family = process.packaged(GetPackageFamilyName);
        let exe = stem(&path).to_string();
        let key = app_id.as_ref().unwrap_or(&path).to_lowercase();
        let name = self.names.entry(key).or_insert_with(|| {
            app_id.as_deref().and_then(store_name).or_else(|| description(&path)).unwrap_or_else(|| exe.clone())
        });
        Some(App { name: name.clone(), exe, path, app_id, family })
    }
}

/// "Discord" from "C:\...\Discord.exe".
pub(crate) fn stem(path: &str) -> &str {
    let file = path.rsplit(['\\', '/']).next().unwrap_or(path);
    without_exe(file)
}

fn without_exe(name: &str) -> &str {
    match name.len().checked_sub(4) {
        Some(at) if name.is_char_boundary(at) && name[at..].eq_ignore_ascii_case(".exe") => &name[..at],
        _ => name,
    }
}

/// Whether an app is the one a media player's id means: a Store app's package family ("Family!App"), an executable
/// name ("Spotify.exe"), or a desktop app id named after its executable ("MSEdge", "Brave").
pub(crate) fn same_app(player: &str, exe: &str, family: Option<&str>) -> bool {
    match player.split_once('!') {
        Some((wanted, _)) if !wanted.is_empty() => family.is_some_and(|f| f.eq_ignore_ascii_case(wanted)),
        _ => !exe.is_empty() && without_exe(player).eq_ignore_ascii_case(exe),
    }
}

/// Whether the process belongs to the app a player's id means (see `Player::app`).
pub fn is_app(player: &str, process: u32) -> bool {
    let Some(process) = Process::open(process) else { return false };
    if player.contains('!') { return same_app(player, "", process.packaged(GetPackageFamilyName).as_deref()); }
    process.path().is_some_and(|p| same_app(player, stem(&p), None))
}

fn listed_name(id: u32) -> Option<String> {
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(list, &mut entry).is_ok();
        while more && entry.th32ProcessID != id { more = Process32NextW(list, &mut entry).is_ok(); }
        let _ = CloseHandle(list);
        more.then(|| without_exe(&text(&entry.szExeFile)).to_string())
    }
}

/// Up to the terminating zero.
pub(crate) fn text(buffer: &[u16]) -> String {
    String::from_utf16_lossy(&buffer[..buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len())])
}

fn store_name(app_id: &str) -> Option<String> {
    let name = AppInfo::GetFromAppUserModelId(&HSTRING::from(app_id)).ok()?.DisplayInfo().ok()?.DisplayName().ok()?;
    (!name.is_empty()).then(|| name.to_string_lossy())
}

/// The file description, "Brave Browser" for brave.exe.
fn description(path: &str) -> Option<String> {
    let path = HSTRING::from(path);
    unsafe {
        let size = GetFileVersionInfoSizeW(&path, None);
        if size == 0 { return None; }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&path, None, size, data.as_mut_ptr().cast()).ok()?;
        let query = |block: &HSTRING| {
            let (mut at, mut length) = (std::ptr::null_mut::<c_void>(), 0u32);
            (VerQueryValueW(data.as_ptr().cast(), block, &mut at, &mut length).as_bool() && length > 0 && !at.is_null()).then_some((at, length))
        };
        let own = query(&HSTRING::from("\\VarFileInfo\\Translation")).filter(|(_, bytes)| *bytes >= 4)
            .map(|(at, _)| { let [lang, page] = *at.cast::<[u16; 2]>(); format!("{lang:04X}{page:04X}") });
        // Some files name a language they have no texts in; the usual English ones come next, as Explorer does it.
        own.into_iter().chain(["040904B0", "040904E4", "04090000"].map(String::from)).find_map(|language| {
            let (at, length) = query(&HSTRING::from(format!("\\StringFileInfo\\{language}\\FileDescription")))?;
            let name = text(std::slice::from_raw_parts(at.cast::<u16>(), length as usize)).trim().to_string();
            (!name.is_empty()).then_some(name)
        })
    }
}

/// A text that may only point to one in a library ("@%SystemRoot%\System32\AudioSrv.Dll,-202").
pub(crate) fn resolve(name: String) -> String {
    if !name.starts_with('@') { return name; }
    let mut buffer = [0u16; 256];
    match unsafe { SHLoadIndirectString(&HSTRING::from(name.as_str()), &mut buffer, None) } {
        Ok(()) => text(&buffer),
        Err(_) => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn players_and_processes() {
        assert!(same_app("Spotify.exe", "Spotify", None));
        assert!(same_app("spotify.EXE", "Spotify", None));
        assert!(same_app("Brave", "brave", None));
        assert!(same_app("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", "Spotify", Some("spotifyab.spotifymusic_zpdnekdrzrea0")));
        assert!(!same_app("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", "Spotify", None));
        assert!(!same_app("Brave", "Discord", None));
        assert!(!same_app("", "", None));
        // A browser's web app: its id names a package the browser process isn't in.
        assert!(!same_app("music.youtube.com-5929F88E_vezhnr0wkvrcy!App", "brave", None));
    }

    #[test]
    fn stems() {
        assert_eq!(stem(r"C:\Apps\Discord.exe"), "Discord");
        assert_eq!(stem(r"C:\Apps\WhatsApp.Root.exe"), "WhatsApp.Root");
        assert_eq!(stem("ş.ex"), "ş.ex");
        assert_eq!(stem("exe"), "exe");
    }

    #[test]
    fn this_process() {
        let me = Apps::default().of(std::process::id()).unwrap();
        assert!(me.path.to_lowercase().ends_with(".exe") && !me.exe.is_empty() && !me.name.is_empty(), "{me:?}");
        assert!(is_app(&format!("{}.exe", me.exe), std::process::id()));
        assert!(Apps::default().of(0xFFFF_FFF0).is_none());
    }
}
