// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
use std::{path::PathBuf, thread};

use ::windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{Com::*, Threading::*},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{HSTRING, Owned, PWSTR, Result},
};
use zei_core::{Pixels, Rect, rect};

pub fn hwnd(h: isize) -> HWND { HWND(h as _) }

pub fn to_rect(r: RECT) -> Rect { rect(r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32) }

/// Runs on a thread of its own, set up for COM the way the shell's objects want it.
pub fn worker<T: Send + 'static>(name: &str, f: impl FnOnce() -> T + Send + 'static) -> thread::JoinHandle<T> {
    thread::Builder::new().name(format!("zei {name}")).spawn(move || {
        unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE); }
        f()
    }).expect("a thread")
}

/// A string COM allocated for us.
pub fn take(p: PWSTR) -> String {
    unsafe {
        if p.is_null() { return String::new(); }
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0.cast()));
        s
    }
}

pub fn process_path(pid: u32) -> Option<PathBuf> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = [0u16; 1024];
        let mut n = buffer.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(process);
        ok.then(|| PathBuf::from(String::from_utf16_lossy(&buffer[..n as usize])))
    }
}

pub fn window_process(h: HWND) -> u32 { let mut pid = 0; unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) }; pid }

/// Whose a process is, as Windows keeps it (only to compare).
pub fn user_of(pid: u32) -> Option<Vec<u8>> {
    use ::windows::Win32::Security::*;
    unsafe {
        let process = Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?);
        let mut token = HANDLE::default();
        OpenProcessToken(*process, TOKEN_QUERY, &mut token).ok()?;
        let token = Owned::new(token);
        // Room for the longest there is, on the right boundary.
        let (mut room, mut n) = ([0u64; 32], 0);
        GetTokenInformation(*token, TokenUser, Some(room.as_mut_ptr().cast()), size_of_val(&room) as u32, &mut n).ok()?;
        let sid = (*room.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        Some(std::slice::from_raw_parts(sid.0.cast::<u8>(), GetLengthSid(sid) as usize).to_vec())
    }
}

pub fn class_name(h: HWND) -> String {
    let mut b = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

pub fn window_title(h: HWND) -> String {
    // Asks the window manager, not the window: a program that hangs cannot hold us up.
    let mut b = [0u16; 512];
    let n = unsafe { InternalGetWindowText(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

/// The picture the shell shows for something ("shell:AppsFolder\…", a file, a folder), without thumbnails.
pub fn shell_icon(parsing: &str, size: i32) -> Option<Pixels> {
    unsafe {
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(parsing), None).ok()?;
        let bitmap = item.GetImage(SIZE { cx: size, cy: size }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK).ok()?;
        let px = bitmap_pixels(bitmap);
        let _ = DeleteObject(bitmap.into());
        px
    }
}

/// A file's preview if the shell has one, else its icon.
pub fn shell_thumbnail(path: &str, size: i32) -> Option<Pixels> {
    unsafe {
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
        let bitmap = item.GetImage(SIZE { cx: size, cy: size }, SIIGBF_RESIZETOFIT).ok()?;
        let px = bitmap_pixels(bitmap);
        let _ = DeleteObject(bitmap.into());
        px
    }
}

pub fn bitmap_pixels(bitmap: HBITMAP) -> Option<Pixels> {
    unsafe {
        let mut info = BITMAP::default();
        if GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some((&raw mut info).cast())) == 0 { return None; }
        let (w, h) = (info.bmWidth.max(0) as u32, info.bmHeight.unsigned_abs());
        if w == 0 || h == 0 || w > 4096 || h > 4096 { return None; }
        let mut px = Pixels::new(w, h);
        let mut head = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w as i32, biHeight: -(h as i32), biPlanes: 1, biBitCount: 32, ..Default::default()
            }, ..Default::default()
        };
        let dc = GetDC(None);
        let rows = GetDIBits(dc, bitmap, 0, h, Some(px.data.as_mut_ptr().cast()), &mut head, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        if rows == 0 { return None; }
        // Old bitmaps carry no transparency at all.
        if px.data.as_chunks::<4>().0.iter().all(|p| p[3] == 0) { for p in px.data.as_chunks_mut::<4>().0 { p[3] = 255; } }
        Some(px)
    }
}

/// An icon handle as a picture (tray icons, window icons).
pub fn icon_pixels(icon: HICON) -> Option<Pixels> {
    unsafe {
        let mut info = ICONINFO::default();
        GetIconInfo(icon, &mut info).ok()?;
        let color = if info.hbmColor.is_invalid() { None } else { bitmap_pixels(info.hbmColor) };
        let mask = bitmap_pixels(info.hbmMask);
        let _ = DeleteObject(info.hbmMask.into());
        if !info.hbmColor.is_invalid() { let _ = DeleteObject(info.hbmColor.into()); }
        let mut px = color?;
        let has_alpha = px.data.as_chunks::<4>().0.iter().any(|p| p[3] != 255);
        for (i, p) in px.data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            if !has_alpha {
                // The old way: a black-and-white picture says where the icon is.
                if let Some(m) = &mask && m.data.get(i * 4).is_some_and(|v| *v > 127) { *p = [0; 4]; }
            } else {
                for c in 0..3 { p[c] = (p[c] as u32 * p[3] as u32 / 255) as u8; }
            }
        }
        Some(px)
    }
}

pub fn known_folder(id: &::windows::core::GUID) -> Result<PathBuf> {
    unsafe { Ok(PathBuf::from(take(SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None)?))) }
}
