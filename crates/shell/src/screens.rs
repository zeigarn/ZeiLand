// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
use ::windows::Win32::{
    Foundation::{LPARAM, RECT},
    Graphics::Gdi::*,
    UI::{HiDpi::*, WindowsAndMessaging::MONITORINFOF_PRIMARY},
};
use ::windows::core::BOOL;
use zei_core::Rect;

use crate::util::to_rect;

#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub handle: isize,
    /// "\\.\DISPLAY1"
    pub device: String,
    /// All of it, and what programs may use; in pixels of the whole desktop.
    pub area: Rect,
    pub work: Rect,
    pub scale: f32,
    pub hz: u32,
    pub primary: bool,
}

/// Our panels are made for at least this much room, in design units. On a screen that has less (a small one with
/// everything enlarged) they are drawn a little smaller: better than buttons beyond its edge.
const ROOM: (f32, f32) = (900.0, 600.0);
fn fitting(area: Rect, scale: f32) -> f32 { scale.min(area.w / ROOM.0).min(area.h / ROOM.1).max(0.5) }

static PRETENDED: std::sync::OnceLock<Vec<Screen>> = std::sync::OnceLock::new();
/// For tests: other screens than those of this PC, side by side: "1366x768@1.25,1920x1080@1".
pub fn pretend(text: &str) {
    let mut x = 0.0;
    let list: Vec<Screen> = text.split(',').enumerate().filter_map(|(i, s)| {
        let (size, scale) = s.split_once('@').unwrap_or((s, "1"));
        let (w, h) = size.split_once('x')?;
        let (w, h, scale): (f32, f32, f32) = (w.parse().ok()?, h.parse().ok()?, scale.parse().ok()?);
        let area = zei_core::rect(x, 0.0, w, h);
        x += w;
        Some(Screen { handle: i as isize + 1, device: format!(r"\\.\PRETENDED{}", i + 1), area, work: area, scale: fitting(area, scale), hz: 60, primary: i == 0 })
    }).collect();
    if !list.is_empty() { let _ = PRETENDED.set(list); }
}

/// Where the screens are.
pub fn areas() -> Vec<Rect> { all().into_iter().map(|s| s.area).collect() }

/// The primary screen first.
pub fn all() -> Vec<Screen> {
    if let Some(p) = PRETENDED.get() { return p.clone(); }
    unsafe extern "system" fn one(m: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        unsafe {
            let list = &mut *(list.0 as *mut Vec<Screen>);
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(m, (&raw mut info).cast()).as_bool() {
                let (mut dx, mut dy) = (96, 96);
                let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
                let end = info.szDevice.iter().position(|c| *c == 0).unwrap_or(32);
                let device = String::from_utf16_lossy(&info.szDevice[..end]);
                let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
                let _ = EnumDisplaySettingsW(::windows::core::PCWSTR(info.szDevice.as_ptr()), ENUM_CURRENT_SETTINGS, &mut mode);
                list.push(Screen {
                    handle: m.0 as isize, device, area: to_rect(info.monitorInfo.rcMonitor), work: to_rect(info.monitorInfo.rcWork),
                    scale: fitting(to_rect(info.monitorInfo.rcMonitor), dx as f32 / 96.0), hz: mode.dmDisplayFrequency.max(30), primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
                });
            }
        }
        true.into()
    }
    let mut list: Vec<Screen> = vec![];
    unsafe { let _ = EnumDisplayMonitors(None, None, Some(one), LPARAM(&raw mut list as isize)); }
    list.sort_by_key(|s| !s.primary);
    list
}
