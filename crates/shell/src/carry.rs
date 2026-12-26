//! Files taken out of a window of ours, to be let go of over another program.
use std::path::PathBuf;

use ::windows::{
    Win32::{
        Foundation::HWND,
        System::{Com::IDataObject, Ole::*},
        UI::Shell::{Common::ITEMIDLIST, *},
    },
    core::{HSTRING, Result},
};

/// Follows the pointer until the button goes up; True if someone took them. Windows keeps this thread busy until then,
/// so it must be the one the window belongs to, and the button must be down.
pub fn out(window: isize, files: &[PathBuf]) -> bool { unsafe { carry(window, files) }.unwrap_or(false) }

unsafe fn carry(window: isize, files: &[PathBuf]) -> Result<bool> {
    unsafe {
        let _ = OleInitialize(None);
        let data = data_of(files)?;
        Ok(SHDoDragDrop(Some(HWND(window as _)), &data, None, DROPEFFECT(DROPEFFECT_COPY.0 | DROPEFFECT_MOVE.0 | DROPEFFECT_LINK.0))? != DROPEFFECT_NONE)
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
    use ::windows::Win32::System::{Com::*, Memory::*, Ole::{CF_HDROP, ReleaseStgMedium}};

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
