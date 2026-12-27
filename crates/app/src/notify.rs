// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Our icon beside the clock of Windows' own taskbar, while that is in use.
use windows::{Win32::{Foundation::*, System::LibraryLoader::GetModuleHandleW, UI::{Shell::*, WindowsAndMessaging::*}}, core::PCWSTR};

/// The message our hidden window gets from it.
pub const MESSAGE: u32 = WM_APP + 0x5A;

pub struct Icon { window: isize }

impl Icon {
    pub fn show(window: isize) -> Icon {
        let i = Icon { window };
        i.add();
        i
    }
    /// Again after Explorer has started anew.
    pub fn add(&self) {
        unsafe {
            let icon = GetModuleHandleW(None).ok().and_then(|m| LoadImageW(Some(m.into()), PCWSTR(1 as _), IMAGE_ICON, GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON), LR_SHARED).ok());
            let mut d = self.data();
            d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            d.uCallbackMessage = MESSAGE;
            d.hIcon = icon.map(|i| HICON(i.0)).unwrap_or_default();
            for (to, c) in d.szTip.iter_mut().zip("ZeiLand".encode_utf16()) { *to = c; }
            let _ = Shell_NotifyIconW(NIM_ADD, &d);
        }
    }
    fn data(&self) -> NOTIFYICONDATAW { NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: HWND(self.window as _), uID: 1, ..Default::default() } }
}

impl Drop for Icon { fn drop(&mut self) { unsafe { let _ = Shell_NotifyIconW(NIM_DELETE, &self.data()); } } }
