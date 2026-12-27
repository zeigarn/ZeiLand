// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The clipboard itself: opening it, reading what matters from it, putting something on it.
use std::{
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::PathBuf,
    sync::OnceLock,
    thread::sleep,
    time::Duration,
};

use windows::{
    Win32::{
        Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND},
        System::{
            DataExchange::*,
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
            Ole::{CF_DIB, CF_DIBV5, CF_HDROP, CF_UNICODETEXT},
        },
        UI::Shell::{DragQueryFileW, HDROP},
    },
    core::w,
};

/// More than this is not kept, and not even read.
const TEXT_MOST: usize = 16 << 20;
const PICTURE_MOST: usize = 512 << 20;

struct Formats { html: u32, rtf: u32, png: u32, effect: u32, exclude: u32, history: u32, ignore: u32 }

fn formats() -> &'static Formats {
    static NAMES: OnceLock<Formats> = OnceLock::new();
    NAMES.get_or_init(|| unsafe {
        Formats {
            html: RegisterClipboardFormatW(w!("HTML Format")), rtf: RegisterClipboardFormatW(w!("Rich Text Format")),
            png: RegisterClipboardFormatW(w!("PNG")), effect: RegisterClipboardFormatW(w!("Preferred DropEffect")),
            exclude: RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")),
            history: RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")), ignore: RegisterClipboardFormatW(w!("Clipboard Viewer Ignore")),
        }
    })
}

/// The clipboard, ours while this exists.
pub struct Clip(());

impl Clip {
    /// Another program may have it open, usually for a few milliseconds: tried again for about a second.
    pub fn open(window: HWND) -> Option<Clip> {
        for wait in [0, 5, 10, 20, 40, 80, 120, 160, 240, 320] {
            sleep(Duration::from_millis(wait));
            if unsafe { OpenClipboard(Some(window)) }.is_ok() { return Some(Clip(())); }
        }
        None
    }

    /// Whether the program that put it there asks for it not to be kept, as password managers do. Nothing is read then.
    pub fn private(&self) -> bool {
        let f = formats();
        has(f.exclude) || has(f.ignore) || has(f.history) && self.bytes(f.history, 64).is_none_or(|b| b.iter().take(4).all(|b| *b == 0))
    }

    /// A copy of what is there in this format.
    fn bytes(&self, format: u32, most: usize) -> Option<Vec<u8>> {
        if !has(format) { return None; }
        unsafe {
            let handle = HGLOBAL(GetClipboardData(format).ok()?.0);
            let size = GlobalSize(handle);
            if size == 0 || size > most { return None; }
            let at = GlobalLock(handle).cast::<u8>();
            if at.is_null() { return None; }
            let copy = std::slice::from_raw_parts(at, size).to_vec();
            let _ = GlobalUnlock(handle);
            Some(copy)
        }
    }

    /// Text and its looks, files, a picture: only what will be used, since each may have to be made first by the
    /// program it comes from.
    pub fn read(&self) -> Raw {
        let f = formats();
        let files = self.files();
        if !files.is_empty() { return Raw { files, ..Raw::default() }; }
        let text = self.bytes(CF_UNICODETEXT.0 as u32, TEXT_MOST).map(|b| wide(&b)).filter(|t| !t.trim().is_empty());
        let looks = |format| self.bytes(format, TEXT_MOST);
        if text.is_some() { return Raw { text, html: looks(f.html), rtf: looks(f.rtf), ..Raw::default() }; }
        // A picture from a browser comes with a bit of HTML around it, which nobody wants to see.
        let picture = self.picture();
        if picture.is_some() { return Raw { picture, ..Raw::default() }; }
        Raw { html: looks(f.html), rtf: looks(f.rtf), ..Raw::default() }
    }

    pub fn picture(&self) -> Option<RawPicture> {
        if let Some(png) = self.bytes(formats().png, PICTURE_MOST) && let Some(part) = crate::picture::png_part(&png) { return Some(RawPicture::Png(part.to_vec())); }
        // Windows makes one of these from the other; the one named first is the original.
        let mut format = 0;
        loop {
            format = unsafe { EnumClipboardFormats(format) };
            if format == 0 { return None; }
            if format == CF_DIB.0 as u32 || format == CF_DIBV5.0 as u32 { return self.bytes(format, PICTURE_MOST).map(RawPicture::Dib); }
        }
    }

    fn files(&self) -> Vec<PathBuf> {
        if !has(CF_HDROP.0 as u32) { return vec![]; }
        unsafe {
            let Ok(handle) = GetClipboardData(CF_HDROP.0 as u32) else { return vec![] };
            let drop = HDROP(handle.0);
            (0..DragQueryFileW(drop, u32::MAX, None).min(10_000)).map(|i| {
                let mut b = vec![0u16; DragQueryFileW(drop, i, None) as usize + 1];
                let n = DragQueryFileW(drop, i, Some(&mut b)) as usize;
                PathBuf::from(std::ffi::OsString::from_wide(&b[..n]))
            }).filter(|p| !p.as_os_str().is_empty()).collect()
        }
    }

    /// Takes away what is there and puts this in its place, in the order given: the best first.
    pub fn put(self, things: &[(u32, Vec<u8>)]) -> bool {
        unsafe {
            if EmptyClipboard().is_err() { return false; }
            let mut any = false;
            for (format, bytes) in things { any |= put_one(*format, bytes); }
            any
        }
    }
}

impl Drop for Clip { fn drop(&mut self) { let _ = unsafe { CloseClipboard() }; } }

fn has(format: u32) -> bool { unsafe { IsClipboardFormatAvailable(format) }.is_ok() }

unsafe fn put_one(format: u32, bytes: &[u8]) -> bool {
    unsafe {
        let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)) else { return false };
        let at = GlobalLock(memory).cast::<u8>();
        if at.is_null() { let _ = GlobalFree(Some(memory)); return false; }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), at, bytes.len());
        let _ = GlobalUnlock(memory);
        // It belongs to the clipboard from here on, unless it was refused.
        let taken = SetClipboardData(format, Some(HANDLE(memory.0))).is_ok();
        if !taken { let _ = GlobalFree(Some(memory)); }
        taken
    }
}

#[derive(Default)]
pub struct Raw { pub text: Option<String>, pub html: Option<Vec<u8>>, pub rtf: Option<Vec<u8>>, pub files: Vec<PathBuf>, pub picture: Option<RawPicture> }

pub enum RawPicture { Png(Vec<u8>), Dib(Vec<u8>) }

fn wide(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|c| *c != 0).collect();
    String::from_utf16_lossy(&units)
}

// ---- What to put for what -----------------------------------------------------------------------

pub type Thing = (u32, Vec<u8>);

pub fn text_thing(text: &str) -> Thing { (CF_UNICODETEXT.0 as u32, text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()) }
pub fn html_thing(html: Vec<u8>) -> Thing { (formats().html, html) }
pub fn rtf_thing(rtf: Vec<u8>) -> Thing { (formats().rtf, rtf) }

/// For programs of today and of yesterday.
pub fn picture_things(png: Vec<u8>, px: &zei_core::Pixels) -> Vec<Thing> {
    let (v5, dib) = crate::picture::to_dib(px);
    vec![(formats().png, png), (if v5 { CF_DIBV5.0 } else { CF_DIB.0 } as u32, dib)]
}

/// Files to be copied, never moved: what was cut then may since have been pasted.
pub fn files_things(files: &[PathBuf]) -> Vec<Thing> {
    // DROPFILES: where the names begin, a place, no, and that they are in UTF-16.
    let mut drop: Vec<u8> = [20u32, 0, 0, 0, 1].into_iter().flat_map(u32::to_le_bytes).collect();
    for f in files { drop.extend(f.as_os_str().encode_wide().chain([0]).flat_map(u16::to_le_bytes)); }
    drop.extend([0, 0]);
    const COPY: u32 = 1;
    vec![(CF_HDROP.0 as u32, drop), (formats().effect, COPY.to_le_bytes().to_vec())]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts() {
        assert_eq!(wide(&text_thing("ışık\r\n").1), "ışık\r\n");
        assert_eq!(wide(&[b'a', 0, 0, 0, b'b', 0]), "a");
    }

    #[test]
    fn file_lists() {
        let drop = &files_things(&[PathBuf::from(r"C:\a.txt"), PathBuf::from(r"D:\ş")])[0].1;
        let names: Vec<u16> = drop[20..].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        assert_eq!(String::from_utf16_lossy(&names), "C:\\a.txt\0D:\\ş\0\0");
    }
}
