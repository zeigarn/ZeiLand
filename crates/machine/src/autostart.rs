// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! "Start with Windows": a Task Scheduler task at sign-in with the highest rights, so that ZeiLand starts as
//! administrator (for the CPU temperature) without a prompt every time. The task has had this name and shape since
//! the first version; the setup and older versions know it by them.
use std::{fs::OpenOptions, io::{Read, Write}, os::windows::fs::OpenOptionsExt, path::Path};

use windows::{
    Win32::{Security::{LookupAccountSidW, PSID, SID_NAME_USE}, Storage::FileSystem::FILE_SHARE_READ, System::RemoteDesktop::*},
    core::PWSTR,
};

use crate::{elevation::{run_hidden, user_sid}, os};

const TASK: &str = "ZeiLand";

/// Whether the task exists. Blocks (a tool is asked).
pub fn is_enabled() -> bool { run_hidden("schtasks.exe", &format!("/Query /TN \"{TASK}\""), false) == Some(0) }

/// Makes or removes the task; the user may be asked for administrator rights. False if it didn't happen. Blocks:
/// for the setup's `--enable-autostart` and `--disable-autostart`, which have nothing else to do.
pub fn set_enabled(on: bool) -> bool {
    if on { create().unwrap_or(false) } else { run_hidden("schtasks.exe", &format!("/Delete /TN \"{TASK}\" /F"), true) == Some(0) }
}

/// `is_enabled` for the UI thread.
pub fn query(done: impl FnOnce(bool) + Send + 'static) { os::spawn("autostart", move || done(is_enabled())); }

/// `set_enabled` for the UI thread; `done` hears whether it happened.
pub fn set(on: bool, done: impl FnOnce(bool) + Send + 'static) { os::spawn("autostart", move || done(set_enabled(on))); }

fn create() -> Option<bool> {
    let exe = std::env::current_exe().ok()?;
    let xml = task_xml(&whose()?, exe.to_str()?);
    // schtasks wants the definition as a UTF-16 file.
    let bytes: Vec<u8> = std::iter::once(0xFEFF).chain(xml.encode_utf16()).flat_map(u16::to_le_bytes).collect();
    let path = std::env::temp_dir().join(format!("ZeiLand-task-{}.xml", std::process::id()));
    let done = register(&path, &bytes);
    let _ = std::fs::remove_file(&path);
    done
}

fn register(path: &Path, definition: &[u8]) -> Option<bool> {
    std::fs::File::create(path).ok()?.write_all(definition).ok()?;
    // Any program of the user can write to this folder, and what schtasks reads will run as administrator: the file is
    // held so that nobody changes it, and looked at once more.
    let mut held = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ.0).open(path).ok()?;
    let mut now = Vec::new();
    held.read_to_end(&mut now).ok()?;
    if now != definition { return None; }
    Some(run_hidden("schtasks.exe", &format!("/Create /TN \"{TASK}\" /XML \"{}\" /F", path.display()), true) == Some(0))
}

/// Whose sign-in it is: the one who sits at this screen. The setup may run as somebody else, the administrator whose
/// password was typed on an account without rights.
fn whose() -> Option<String> {
    let ours = user_name()?;
    let part = |what| unsafe {
        let (mut text, mut bytes) = (PWSTR::null(), 0);
        WTSQuerySessionInformationW(None, WTS_CURRENT_SESSION, what, &mut text, &mut bytes).ok()?;
        let said = text.to_string().ok();
        WTSFreeMemory(text.0.cast());
        said.filter(|s| !s.is_empty())
    };
    let Some(name) = part(WTSUserName) else { return Some(ours) };
    if ours.rsplit('\\').next().is_some_and(|o| o.to_lowercase() == name.to_lowercase()) { return Some(ours); }
    Some(match part(WTSDomainName) { Some(d) => format!(r"{d}\{name}"), None => name })
}

/// "PC\name", as the Task Scheduler writes it.
fn user_name() -> Option<String> {
    let mut sid = user_sid()?;
    let (mut name, mut domain) = ([0u16; 257], [0u16; 257]);
    let (mut n, mut d, mut kind) = (name.len() as u32, domain.len() as u32, SID_NAME_USE::default());
    unsafe {
        LookupAccountSidW(None, PSID(sid.as_mut_ptr().cast()), Some(PWSTR(name.as_mut_ptr())), &mut n, Some(PWSTR(domain.as_mut_ptr())), &mut d, &mut kind).ok()?;
    }
    Some(format!(r"{}\{}", String::from_utf16_lossy(&domain[..d as usize]), String::from_utf16_lossy(&name[..n as usize])))
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

/// No time limit (tasks are stopped after 72 hours otherwise) and normal priority (theirs is below normal).
fn task_xml(user: &str, exe: &str) -> String {
    let (user, exe) = (escape(user), escape(exe));
    format!(r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.4" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>ZeiLand</Description></RegistrationInfo>
  <Triggers>
    <LogonTrigger><Enabled>true</Enabled><UserId>{user}</UserId><Delay>PT3S</Delay></LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>false</StartWhenAvailable>
    <IdleSettings><StopOnIdleEnd>false</StopOnIdleEnd><RestartOnIdle>false</RestartOnIdle></IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>5</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec><Command>{exe}</Command></Exec>
  </Actions>
</Task>"#)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn definition() {
        let xml = task_xml(r"PC\Ann & Bo", r"C:\Program Files\ZEIGARN\ZeiLand\ZeiLand.exe");
        assert_eq!(xml.matches(r"<UserId>PC\Ann &amp; Bo</UserId>").count(), 2);
        assert!(xml.contains(r"<Command>C:\Program Files\ZEIGARN\ZeiLand\ZeiLand.exe</Command>"));
        assert!(xml.contains("<RunLevel>HighestAvailable</RunLevel>") && xml.contains("<Priority>5</Priority>"));
    }

    #[test]
    fn user() {
        assert!(user_name().unwrap().contains('\\'));
        // Whoever runs this sits at the screen.
        assert_eq!(whose(), user_name());
    }
}
