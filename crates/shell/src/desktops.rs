// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Windows' virtual desktops, as far as Windows lets other programs near them: which there are, what they are called and
//! which window is on which. Changing is done the way a user does it, by keys; the parts of Windows that could do more
//! have no fixed form and change with its updates.
use ::windows::{
    Win32::{System::{Com::*, Registry::*}, UI::{Shell::{IVirtualDesktopManager, VirtualDesktopManager}, WindowsAndMessaging::*}, Foundation::*},
    core::{BOOL, GUID, HSTRING},
};

use crate::{keys::press, util::*, windows::is_cloaked};

#[derive(Clone, Debug, PartialEq)]
pub struct Desktop { pub id: GUID, pub name: Option<String>, pub current: bool, /** The topmost first. */ pub windows: Vec<isize> }

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops";

fn value(key: &str, name: &str, kind: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let mut size = 0u32;
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, &key, &name, kind, None, None, Some(&mut size)).ok().ok()?;
        let mut data = vec![0u8; size as usize];
        RegGetValueW(HKEY_CURRENT_USER, &key, &name, kind, None, Some(data.as_mut_ptr().cast()), Some(&mut size)).ok().ok()?;
        data.truncate(size as usize);
        Some(data)
    }
}

fn guid(b: &[u8]) -> Option<GUID> {
    let b: &[u8; 16] = b.try_into().ok()?;
    Some(GUID { data1: u32::from_le_bytes(b[..4].try_into().ok()?), data2: u16::from_le_bytes(b[4..6].try_into().ok()?), data3: u16::from_le_bytes(b[6..8].try_into().ok()?), data4: b[8..].try_into().ok()? })
}

/// All desktops in their order. A single one when Windows says nothing about them.
pub fn all() -> Vec<Desktop> {
    let ids: Vec<GUID> = value(KEY, "VirtualDesktopIDs", RRF_RT_REG_BINARY).map(|b| b.chunks_exact(16).filter_map(guid).collect()).unwrap_or_default();
    let now = value(KEY, "CurrentVirtualDesktop", RRF_RT_REG_BINARY).as_deref().and_then(guid);
    let mut list: Vec<Desktop> = ids.iter().map(|id| {
        let name = value(&format!(r"{KEY}\Desktops\{{{id:?}}}"), "Name", RRF_RT_REG_SZ).map(|b| String::from_utf16_lossy(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect::<Vec<_>>())).filter(|n| !n.is_empty());
        Desktop { id: *id, name, current: Some(*id) == now, windows: vec![] }
    }).collect();
    if list.is_empty() { list.push(Desktop { id: GUID::zeroed(), name: None, current: true, windows: vec![] }); }
    if !list.iter().any(|d| d.current) { list[0].current = true; }

    unsafe extern "system" fn one(h: HWND, list: LPARAM) -> BOOL { unsafe { (*(list.0 as *mut Vec<HWND>)).push(h) }; true.into() }
    let mut windows: Vec<HWND> = vec![];
    unsafe {
        let _ = EnumWindows(Some(one), LPARAM(&raw mut windows as isize));
        let manager: Option<IVirtualDesktopManager> = if list.len() > 1 { CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_ALL).ok() } else { None };
        for h in windows {
            if IsIconic(h).as_bool() || !crate::windows::could_be_program(h) || window_process(h) == std::process::id() { continue; }
            // What is on another desktop is there, but Windows hides it from sight.
            let hidden = is_cloaked(h);
            let on = match &manager { Some(m) if hidden => m.GetWindowDesktopId(h).ok().and_then(|id| list.iter().position(|d| d.id == id)), _ if hidden => None, _ => list.iter().position(|d| d.current) };
            if let Some(i) = on && !(hidden && list[i].current) { list[i].windows.push(h.0 as isize); }
        }
    }
    list
}

const CTRL: u16 = 0x11;
const WIN: u16 = 0x5B;
/// Goes some desktops to the right, or to the left when negative.
pub fn step(by: i32) { for _ in 0..by.abs().min(30) { press(&[CTRL, WIN, if by > 0 { 0x27 } else { 0x25 }]); } }
/// Makes a new one and goes there.
pub fn add() { press(&[CTRL, WIN, 0x44]); }
/// Closes the one in use; its windows go to its neighbour.
pub fn close() { press(&[CTRL, WIN, 0x73]); }


#[cfg(test)]
mod tests {
    #[test]
    fn there_is_always_one_and_one_in_use() {
        unsafe { let _ = super::CoInitializeEx(None, super::COINIT_APARTMENTTHREADED); }
        let all = super::all();
        assert!(!all.is_empty() && all.iter().filter(|d| d.current).count() == 1);
    }
}
