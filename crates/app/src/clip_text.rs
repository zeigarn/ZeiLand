// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Plain text on the clipboard, for our own text fields.
use windows::Win32::{Foundation::*, System::{DataExchange::*, Memory::*, Ole::CF_UNICODETEXT}};
use windows::core::w;

struct Open;
impl Open { fn new() -> Option<Open> { (0..5).find_map(|_| unsafe { OpenClipboard(None).ok().map(|_| Open).or_else(|| { std::thread::sleep(std::time::Duration::from_millis(4)); None }) }) } }
impl Drop for Open { fn drop(&mut self) { unsafe { let _ = CloseClipboard(); } } }

pub fn get() -> Option<String> {
    if crate::host::on_stage() { return Some(OURS.with_borrow(Clone::clone)).filter(|s| !s.is_empty()); }
    let _open = Open::new()?;
    unsafe {
        let h = HGLOBAL(GetClipboardData(CF_UNICODETEXT.0 as u32).ok()?.0);
        let p = GlobalLock(h) as *const u16;
        if p.is_null() { return None; }
        let max = GlobalSize(h) / 2;
        let text = std::slice::from_raw_parts(p, max);
        let s = String::from_utf16_lossy(&text[..text.iter().position(|c| *c == 0).unwrap_or(max)]);
        let _ = GlobalUnlock(h);
        Some(s)
    }
}

pub fn set(s: &str) { put(s, false); }
/// A code or a password: no history of the clipboard keeps it, neither ours nor that of Windows.
pub fn set_private(s: &str) { put(s, true); }

thread_local! { static OURS: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) }; }
/// The text on the clipboard was put there by us.
pub fn is_ours(s: &str) -> bool { OURS.with_borrow(|o| !o.is_empty() && o == s) }

fn put(s: &str, private: bool) {
    OURS.set(s.to_owned());
    // A play on the stage leaves what the user has copied alone.
    if crate::host::on_stage() { return; }
    let Some(_open) = Open::new() else { return };
    unsafe {
        let wide: Vec<u16> = s.encode_utf16().chain([0]).collect();
        let Ok(h) = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2) else { return };
        let p = GlobalLock(h) as *mut u16;
        if p.is_null() { return; }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), p, wide.len());
        let _ = GlobalUnlock(h);
        let _ = EmptyClipboard();
        if private {
            for name in [w!("ExcludeClipboardContentFromMonitorProcessing"), w!("CanIncludeInClipboardHistory"), w!("CanUploadToCloudClipboard")] {
                // Four zero bytes: "no".
                if let Ok(no) = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, 4) { let _ = SetClipboardData(RegisterClipboardFormatW(name), Some(HANDLE(no.0))); }
            }
        }
        let _ = SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(h.0)));
    }
}
