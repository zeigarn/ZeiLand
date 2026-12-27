// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Files and words taken out of a window of ours, to be let go of over another program.
use std::path::PathBuf;

use ::windows::{
    Win32::{
        Foundation::{GlobalFree, HWND},
        System::{Com::*, Memory::*, Ole::*},
        UI::{Shell::{Common::ITEMIDLIST, *}, WindowsAndMessaging::{SW_HIDE, ShowWindow}},
    },
    core::{HSTRING, Result},
};

/// Follows the pointer until the button goes up; True if someone took them. Windows keeps this thread busy until then,
/// so it must be the one the window belongs to, and the button must be down.
pub fn out(window: isize, files: &[PathBuf]) -> bool { unsafe { data_of(files).and_then(|d| carry(window, &d, DROPEFFECT_COPY.0 | DROPEFFECT_MOVE.0 | DROPEFFECT_LINK.0)) }.unwrap_or(false) }

pub enum Load { Files(Vec<PathBuf>), Text(String) }

/// The same for something that stays with us: whoever takes it gets a copy. A window that may lie over the place meant
/// goes `away` at once.
pub fn copy_out(window: isize, load: &Load, away: bool) -> bool {
    unsafe {
        let data = match load { Load::Files(f) => data_of(f), Load::Text(t) => words(t) };
        if away { let _ = ShowWindow(HWND(window as _), SW_HIDE); }
        data.and_then(|d| carry(window, &d, DROPEFFECT_COPY.0 | DROPEFFECT_LINK.0)).unwrap_or(false)
    }
}

unsafe fn carry(window: isize, data: &IDataObject, may: u32) -> Result<bool> {
    unsafe {
        let _ = OleInitialize(None);
        Ok(SHDoDragDrop(Some(HWND(window as _)), data, None, DROPEFFECT(may))? != DROPEFFECT_NONE)
    }
}

/// Words, in the one format every program knows.
unsafe fn words(text: &str) -> Result<IDataObject> {
    unsafe {
        let data: IDataObject = SHCreateDataObject(None, None, None)?;
        let units: Vec<u16> = text.encode_utf16().chain([0]).collect();
        let memory = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2)?;
        std::ptr::copy_nonoverlapping(units.as_ptr(), GlobalLock(memory) as *mut u16, units.len());
        let _ = GlobalUnlock(memory);
        let format = FORMATETC { cfFormat: CF_UNICODETEXT.0, dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32, ..Default::default() };
        let medium = STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u: STGMEDIUM_0 { hGlobal: memory }, ..Default::default() };
        // Once taken over, the memory is the object's.
        if let Err(e) = data.SetData(&format, &medium, true) { let _ = GlobalFree(Some(memory)); return Err(e); }
        Ok(data)
    }
}

/// The files the way Explorer hands them over, wherever each of them lies.
unsafe fn data_of(files: &[PathBuf]) -> Result<IDataObject> {
    unsafe {
        let lists: Vec<*mut ITEMIDLIST> = files.iter().map(|f| ILCreateFromPathW(&HSTRING::from(f.as_path()))).filter(|p| !p.is_null()).collect();
        let array = SHCreateShellItemArrayFromIDLists(&lists.iter().map(|p| *p as *const ITEMIDLIST).collect::<Vec<_>>());
        for p in lists { ILFree(Some(p)); }
        array?.BindToHandler(None, &BHID_DataObject)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_arrive_whole() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let data = words("Çay, ığüş 🙂").unwrap();
            let format = FORMATETC { cfFormat: CF_UNICODETEXT.0, dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32, ..Default::default() };
            let mut m = data.GetData(&format).unwrap();
            assert_eq!(::windows::core::PCWSTR(GlobalLock(m.u.hGlobal) as _).to_string().unwrap(), "Çay, ığüş 🙂");
            let _ = GlobalUnlock(m.u.hGlobal);
            ReleaseStgMedium(&mut m);
        }
    }

    #[test]
    fn files_from_two_folders() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let root = std::env::var("WINDIR").unwrap();
            let files = [PathBuf::from(format!(r"{root}\win.ini")), PathBuf::from(format!(r"{root}\System32\notepad.exe"))];
            let data = data_of(&files).unwrap();
            let format = FORMATETC { cfFormat: CF_HDROP.0, dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32, ..Default::default() };
            let mut m = data.GetData(&format).unwrap();
            let drop = HDROP(GlobalLock(m.u.hGlobal) as _);
            assert_eq!(DragQueryFileW(drop, u32::MAX, None), 2);
            let mut name = [0u16; 260];
            let n = DragQueryFileW(drop, 1, Some(&mut name)) as usize;
            assert!(String::from_utf16_lossy(&name[..n]).eq_ignore_ascii_case(&files[1].to_string_lossy()));
            let _ = GlobalUnlock(m.u.hGlobal);
            ReleaseStgMedium(&mut m);
        }
    }
}
