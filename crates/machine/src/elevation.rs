// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Administrator mode, which only the CPU temperature needs, and getting out of it again to start other programs.
use std::sync::OnceLock;

use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE},
        Security::*,
        System::{Com::*, Threading::*},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{BOOL, HSTRING, Owned, PCWSTR, PWSTR, w},
};

use crate::os;

/// Given to a new copy of the program that replaces this one, so that it waits for this one to be gone.
pub const RESTART: &str = "--restart";

/// Whether this process has administrator rights. Asked of Windows once.
pub fn is_elevated() -> bool {
    static ANSWER: OnceLock<bool> = OnceLock::new();
    *ANSWER.get_or_init(|| unsafe {
        let mut sid = [0u32; SECURITY_MAX_SID_SIZE as usize / 4];
        let mut size = SECURITY_MAX_SID_SIZE;
        let admins = PSID(sid.as_mut_ptr().cast());
        let mut member = BOOL(0);
        CreateWellKnownSid(WinBuiltinAdministratorsSid, None, Some(admins), &mut size).is_ok()
            && CheckTokenMembership(None, admins, &mut member).is_ok()
            && member.as_bool()
    })
}

/// "Windows 10.0.26300, 25H2", for a report.
pub fn windows_version() -> String {
    use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
    const KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let text = |name| os::reg::string(HKEY_LOCAL_MACHINE, KEY, name).unwrap_or_default();
    format!("Windows 10.0.{}.{}, {}", text("CurrentBuild"), os::reg::dword(HKEY_LOCAL_MACHINE, KEY, "UBR").unwrap_or(0), text("DisplayVersion"))
}

/// Whether the user is an administrator working without the rights at the moment. On an account without them Windows
/// would ask for somebody else's password, and the program would run as that person.
pub fn can_elevate() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() { return false; }
        let token = Owned::new(token);
        let (mut kind, mut size) = (TOKEN_ELEVATION_TYPE::default(), 0);
        GetTokenInformation(*token, TokenElevationType, Some((&raw mut kind).cast()), size_of::<TOKEN_ELEVATION_TYPE>() as u32, &mut size).is_ok() && kind == TokenElevationTypeLimited
    }
}

/// Starts a second, elevated copy of this program with `RESTART`; Windows asks the user first. `done` hears whether
/// it started: then this copy should save and leave.
pub fn restart_elevated(done: impl FnOnce(bool) + Send + 'static) {
    os::spawn("elevate", move || {
        let started = std::env::current_exe().is_ok_and(|exe| shell_execute(&HSTRING::from(exe.as_path()), RESTART, Some(w!("runas")), SW_SHOWNORMAL).is_some());
        done(started);
    });
}

/// Opens a file, folder, address or `shell:AppsFolder\<id>` the way Explorer would. Explorer passes it on to the
/// running shell, so the program starts as the signed-in user even when we are elevated.
pub fn open_as_user(target: &str) {
    // A quote can't be part of a path, and would end the argument early.
    if target.is_empty() || target.contains('"') { return; }
    let target = target.to_owned();
    os::later(move || {
        let explorer = std::env::var("windir").unwrap_or_else(|_| r"C:\Windows".into()) + r"\explorer.exe";
        let mut line: Vec<u16> = format!("\"{explorer}\" \"{target}\"").encode_utf16().chain([0]).collect();
        let _ = create(&HSTRING::from(explorer), &mut line, PROCESS_CREATION_FLAGS(0)).map(|p| unsafe { CloseHandle(p) });
    });
}

/// Runs a command-line tool of Windows without a window and waits for its exit code; with `elevate` it gets
/// administrator rights, for which the user is asked when we have none. Blocks.
pub fn run_hidden(tool: &str, arguments: &str, elevate: bool) -> Option<u32> {
    // By its full path: a name alone would also be looked for next to our own exe.
    let tool = std::env::var("windir").unwrap_or_else(|_| r"C:\Windows".into()) + r"\System32\" + tool;
    let process = if elevate && !is_elevated() {
        shell_execute(&HSTRING::from(tool), arguments, Some(w!("runas")), SW_HIDE)??
    } else {
        let mut line: Vec<u16> = format!("\"{tool}\" {arguments}").encode_utf16().chain([0]).collect();
        unsafe { Owned::new(create(&HSTRING::from(tool), &mut line, CREATE_NO_WINDOW)?) }
    };
    let mut code = 0;
    unsafe {
        WaitForSingleObject(*process, INFINITE);
        GetExitCodeProcess(*process, &mut code).ok()?;
    }
    Some(code)
}

fn create(program: &HSTRING, line: &mut [u16], flags: PROCESS_CREATION_FLAGS) -> Option<HANDLE> {
    let startup = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    let mut made = PROCESS_INFORMATION::default();
    unsafe {
        CreateProcessW(program, Some(PWSTR(line.as_mut_ptr())), None, None, false, flags, None, None, &startup, &mut made).ok()?;
        let _ = CloseHandle(made.hThread);
    }
    Some(made.hProcess)
}

/// The outer none: it did not start (refused at the prompt, for one). The inner: it did, but there is no process to
/// wait for.
pub(crate) fn shell_execute(file: &HSTRING, arguments: &str, verb: Option<PCWSTR>, show: SHOW_WINDOW_CMD) -> Option<Option<Owned<HANDLE>>> {
    let arguments = HSTRING::from(arguments);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: verb.unwrap_or(PCWSTR::null()),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(arguments.as_ptr()),
        nShow: show.0,
        ..Default::default()
    };
    unsafe {
        // The shell may go through COM objects of others to start something.
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok();
        let started = ShellExecuteExW(&mut info).is_ok();
        if com { CoUninitialize(); }
        started.then(|| (!info.hProcess.is_invalid()).then(|| Owned::new(info.hProcess)))
    }
}

/// The signed-in user this process runs as: its SID, as the bytes Windows uses.
pub(crate) fn user_sid() -> Option<Vec<u64>> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let token = Owned::new(token);
        let mut size = 0;
        let _ = GetTokenInformation(*token, TokenUser, None, 0, &mut size);
        let mut data = vec![0u64; (size as usize).div_ceil(8)];
        GetTokenInformation(*token, TokenUser, Some(data.as_mut_ptr().cast()), size, &mut size).ok()?;
        let sid = (*data.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        let length = GetLengthSid(sid);
        let mut copy = vec![0u64; (length as usize).div_ceil(8)];
        CopySid(length, PSID(copy.as_mut_ptr().cast()), sid).ok()?;
        Some(copy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_give_their_exit_code() {
        assert_eq!(run_hidden("cmd.exe", "/d /c exit 7", false), Some(7));
        assert_eq!(run_hidden("no-such-tool.exe", "", false), None);
    }

    #[test]
    fn own_sid() { assert!(unsafe { IsValidSid(PSID(user_sid().unwrap().as_mut_ptr().cast())) }.as_bool()); }
}
