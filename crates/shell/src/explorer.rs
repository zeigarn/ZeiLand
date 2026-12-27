// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! What is chosen in the window of Explorer in front, or on the desktop.
use std::path::PathBuf;

use ::windows::{
    Win32::{
        Foundation::HWND,
        System::{Com::*, Variant::VARIANT},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{Interface, Result, w},
};

use crate::util::{class_name, take};

fn is_folder(class: &str) -> bool { matches!(class, "CabinetWClass" | "ExploreWClass") }
fn is_desktop(class: &str) -> bool { matches!(class, "Progman" | "WorkerW") }

/// Explorer's list of files (or the desktop) has the keyboard, and nobody is writing a name or in a menu. Asks no
/// other program, so it is quick enough for the keyboard hook.
pub fn has_keys() -> bool {
    unsafe {
        let front = GetForegroundWindow();
        let class = class_name(front);
        if !is_folder(&class) && !is_desktop(&class) { return false; }
        let mut g = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        if GetGUIThreadInfo(GetWindowThreadProcessId(front, None), &mut g).is_err() { return false; }
        g.flags & (GUI_INMENUMODE | GUI_POPUPMENUMODE | GUI_SYSTEMMENUMODE) == GUITHREADINFO_FLAGS(0) && g.hwndCaret.is_invalid() && matches!(class_name(g.hwndFocus).as_str(), "DirectUIHWND" | "SysListView32")
    }
}

/// The files chosen in the window in front, as paths. Asks Explorer: on a worker. It is asked from a thread with
/// windows of its own, whoever calls: to any other it does not answer ("the call is input-synchronous").
pub fn chosen() -> Vec<PathBuf> { chosen_in(unsafe { GetForegroundWindow() }.0 as isize) }

/// The window in front if it is one of Explorer's or the desktop.
pub fn in_front() -> Option<isize> { let h = unsafe { GetForegroundWindow() }; let class = class_name(h); (is_folder(&class) || is_desktop(&class)).then_some(h.0 as isize) }

/// Windows shows this while something is dragged from one program to another: the picture at the pointer, or the unseen
/// window that holds the pointer meanwhile.
pub fn is_drag(h: isize) -> bool { matches!(class_name(HWND(h as _)).as_str(), "SysDragImage" | "CLIPBRDWNDCLASS") }

/// The same as `chosen` for a window that was in front a moment ago.
pub fn chosen_in(front: isize) -> Vec<PathBuf> {
    let ask = move || unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); find(HWND(front as _)).unwrap_or_default() };
    std::thread::Builder::new().name("zei explorer".into()).spawn(ask).ok().and_then(|t| t.join().ok()).unwrap_or_default()
}

unsafe fn find(front: HWND) -> Result<Vec<PathBuf>> {
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        let class = class_name(front);
        if is_desktop(&class) {
            let (desktop, nothing, mut h) = (VARIANT::from(CSIDL_DESKTOP as i32), VARIANT::default(), 0);
            return of(&windows.FindWindowSW(&desktop, &nothing, SWC_DESKTOP, &mut h, SWFO_NEEDDISPATCH)?.cast()?, None);
        }
        // All tabs of a window have the same window; the one that is shown is its first.
        let tab = FindWindowExW(Some(front), None, w!("ShellTabWindowClass"), None).ok();
        for i in 0..windows.Count()? {
            let Ok(one) = windows.Item(&VARIANT::from(i)) else { continue };
            let Ok(web) = one.cast::<IWebBrowserApp>() else { continue };
            if web.HWND().is_ok_and(|h| h.0 == front.0 as isize) && let Ok(found) = of(&one.cast()?, tab) { return Ok(found); }
        }
        Ok(vec![])
    }
}

/// `tab`: only if it is this one.
unsafe fn of(services: &IServiceProvider, tab: Option<HWND>) -> Result<Vec<PathBuf>> {
    unsafe {
        let browser: IShellBrowser = services.QueryService(&SID_STopLevelBrowser)?;
        if let Some(t) = tab && browser.GetWindow()? != t { return Err(::windows::Win32::Foundation::E_FAIL.into()); }
        let list = browser.QueryActiveShellView()?.cast::<IFolderView2>()?.GetSelection(false)?;
        let n = list.GetCount()?;
        Ok((0..n.min(200)).filter_map(|i| Some(PathBuf::from(take(list.GetItemAt(i).ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?)))).collect())
    }
}

/// What Explorer calls a kind of file ("PNG File", "Metin Belgesi").
pub fn kind_name(path: &std::path::Path) -> String {
    let mut info = SHFILEINFOW::default();
    let name = ::windows::core::HSTRING::from(path);
    unsafe { SHGetFileInfoW(&name, Default::default(), Some(&mut info), size_of::<SHFILEINFOW>() as u32, SHGFI_TYPENAME); }
    String::from_utf16_lossy(&info.szTypeName[..info.szTypeName.iter().position(|c| *c == 0).unwrap_or(0)])
}
