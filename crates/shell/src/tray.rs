// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Other programs' icons of the notification area. Programs look for a window of the class "Shell_TrayWnd" and send it
//! their icons; ours stands in front of Windows' own, keeps a copy and passes everything on, so that Windows' taskbar
//! is complete the moment it comes back.
use std::cell::RefCell;

use ::windows::{
    Win32::{
        Foundation::*,
        System::{DataExchange::COPYDATASTRUCT, LibraryLoader::GetModuleHandleW},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{GUID, Result, w},
};
use zei_core::{Pixels, Rect};

use crate::{taskbar, util::*};

#[derive(Clone)]
pub struct TrayIcon {
    /// Stable across restarts of the program, for pinning.
    pub key: String,
    pub owner: isize,
    pub id: u32,
    pub guid: Option<GUID>,
    pub tip: String,
    pub hidden: bool,
    pub picture: Option<Pixels>,
    /// Counts changes of the picture.
    pub changed: u32,
    message: u32,
    version: u32,
}

#[derive(Default)]
struct State { icons: Vec<TrayIcon>, dirty: bool, place: Rect }

thread_local! { static STATE: RefCell<State> = RefCell::default(); }

/// What programs send, with 32-bit handles whatever they are themselves.
#[repr(C)]
#[derive(Clone, Copy)]
struct Sent {
    signature: u32, command: u32,
    size: u32, owner: u32, id: u32, flags: u32, message: u32, icon: u32, tip: [u16; 128], state: u32, state_mask: u32,
    info: [u16; 256], version: u32, title: [u16; 64], info_flags: u32, guid: [u8; 16], balloon: u32,
}

/// "Where is my icon?"
#[repr(C)]
#[derive(Clone, Copy)]
struct Asked { signature: u32, command: u32, size: u32, _pad: u32, owner: u32, id: u32, guid: [u8; 16] }

fn read<T: Copy>(c: &COPYDATASTRUCT) -> Option<T> {
    // Older programs send a shorter piece; what is missing reads as nothing.
    let mut v = std::mem::MaybeUninit::<T>::zeroed();
    if c.lpData.is_null() || c.cbData < 24 { return None; }
    unsafe {
        std::ptr::copy_nonoverlapping(c.lpData.cast::<u8>(), v.as_mut_ptr().cast(), (c.cbData as usize).min(size_of::<T>()));
        Some(v.assume_init())
    }
}

fn wide(b: &[u16]) -> String { String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())]) }

fn receive(s: &Sent) -> bool {
    let guid = (s.flags & NIF_GUID.0 != 0).then(|| GUID::from_u128(u128::from_le_bytes(s.guid)));
    let owner = s.owner as i32 as isize;
    STATE.with_borrow_mut(|st| {
        let at = st.icons.iter().position(|i| match guid { Some(g) => i.guid == Some(g), None => i.owner == owner && i.id == s.id });
        let command = NOTIFY_ICON_MESSAGE(s.command);
        if command == NIM_DELETE {
            if let Some(at) = at { st.icons.remove(at); st.dirty = true; }
            return true;
        }
        if command == NIM_SETVERSION {
            if let Some(at) = at { st.icons[at].version = s.version; }
            return true;
        }
        if command != NIM_ADD && command != NIM_MODIFY { return true; }
        let at = match at {
            Some(at) => at,
            None => {
                if !unsafe { IsWindow(Some(hwnd(owner))) }.as_bool() { return false; }
                let program = process_path(window_process(hwnd(owner))).and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase())).unwrap_or_default();
                st.icons.push(TrayIcon {
                    key: format!("{program}:{}", guid.map_or(s.id.to_string(), |g| format!("{g:?}"))), owner, id: s.id, guid, tip: String::new(), hidden: false,
                    picture: None, changed: 0, message: 0, version: 0,
                });
                st.icons.len() - 1
            }
        };
        let i = &mut st.icons[at];
        i.owner = owner;
        i.id = s.id;
        if s.flags & NIF_MESSAGE.0 != 0 { i.message = s.message; }
        if s.flags & NIF_TIP.0 != 0 { i.tip = wide(&s.tip); }
        if s.flags & NIF_STATE.0 != 0 && s.state_mask & NIS_HIDDEN.0 != 0 { i.hidden = s.state & NIS_HIDDEN.0 != 0; }
        if s.flags & NIF_ICON.0 != 0 {
            i.picture = if s.icon == 0 { None } else { icon_pixels(HICON(s.icon as i32 as isize as _)) };
            i.changed += 1;
        }
        // Changed before we ever heard of it: said to be unknown, a program adds it anew with all that belongs to it.
        // (Balloons need nothing here: Windows' taskbar gets everything too and shows them as notifications.)
        let whole = i.message != 0;
        st.dirty = true;
        whole
    })
}

unsafe extern "system" fn procedure(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let real = || taskbar::main_bar().map(hwnd);
        // Windows' taskbar may be busy or gone: nobody waits for it longer than this.
        let pass_on = |wp: WPARAM, lp: LPARAM| {
            let mut result = 0usize;
            if let Some(r) = real() { SendMessageTimeoutW(r, m, wp, lp, SMTO_ABORTIFHUNG | SMTO_BLOCK, 1500, Some(&mut result)); }
            LRESULT(result as isize)
        };
        match m {
            WM_COPYDATA => {
                let c = &*(lp.0 as *const COPYDATASTRUCT);
                match c.dwData {
                    1 => {
                        let mine = read::<Sent>(c).is_some_and(|s| receive(&s));
                        pass_on(wp, lp);
                        return LRESULT(mine as isize);
                    }
                    3 => {
                        let place = STATE.with_borrow(|s| s.place);
                        if let Some(a) = read::<Asked>(c) && !place.is_empty() {
                            let (x, y) = if a.command == 1 { (place.x, place.y) } else { (place.right(), place.bottom()) };
                            return LRESULT(((y as i32 as u32) << 16 | (x as i32 as u32) & 0xFFFF) as i32 as isize);
                        }
                    }
                    _ => {}
                }
                pass_on(wp, lp)
            }
            // Things programs and Windows ask of the taskbar itself.
            WM_COMMAND | WM_USER..=0x7FFF => pass_on(wp, lp),
            _ => DefWindowProcW(h, m, wp, lp),
        }
    }
}

/// Receives the icons while it lives. Its window belongs to the thread that made it.
pub struct Tray(HWND);

impl Tray {
    pub fn start() -> Result<Tray> {
        unsafe {
            let module = GetModuleHandleW(None)?.into();
            for name in [w!("Shell_TrayWnd"), w!("TrayNotifyWnd")] {
                RegisterClassExW(&WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(procedure), hInstance: module, lpszClassName: name, ..Default::default() });
            }
            let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let h = CreateWindowExW(ex, w!("Shell_TrayWnd"), None, WS_POPUP | WS_CLIPCHILDREN | WS_CLIPSIBLINGS, 0, 0, 0, 0, None, None, Some(module), None)?;
            // Some programs look for the notification area inside the taskbar.
            let _ = CreateWindowExW(WINDOW_EX_STYLE(0), w!("TrayNotifyWnd"), None, WS_CHILD, 0, 0, 0, 0, Some(h), None, Some(module), None);
            // Running as administrator we would otherwise not hear ordinary programs.
            let _ = ChangeWindowMessageFilterEx(h, WM_COPYDATA, MSGFLT_ALLOW, None);
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            taskbar::STAND_IN.store(h.0 as isize, std::sync::atomic::Ordering::Relaxed);
            taskbar::announce();
            Ok(Tray(h))
        }
    }

    /// Stays the first one programs find; called now and then.
    pub fn stay_in_front(&self) {
        unsafe {
            if FindWindowW(w!("Shell_TrayWnd"), None).is_ok_and(|f| f != self.0) {
                let _ = SetWindowPos(self.0, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }

    /// The icons, if anything changed since the last time. Those of programs that ended without a word are left out.
    pub fn take(&self) -> Option<Vec<TrayIcon>> {
        STATE.with_borrow_mut(|s| {
            let n = s.icons.len();
            s.icons.retain(|i| unsafe { IsWindow(Some(hwnd(i.owner))) }.as_bool());
            if !std::mem::take(&mut s.dirty) && n == s.icons.len() { return None; }
            Some(s.icons.iter().filter(|i| !i.hidden && i.picture.is_some()).cloned().collect())
        })
    }
    /// Where our icons stand on the desktop, for programs that open something next to theirs.
    /// True when that is somewhere else than before.
    pub fn set_place(&self, r: Rect) -> bool { STATE.with_borrow_mut(|s| std::mem::replace(&mut s.place, r) != r) }
}

impl Drop for Tray { fn drop(&mut self) { taskbar::STAND_IN.store(0, std::sync::atomic::Ordering::Relaxed); unsafe { let _ = DestroyWindow(self.0); } } }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Press { Left, Right, Double, Middle, Hover }

impl TrayIcon {
    /// Tells the program its icon was pressed, the way its version of the interface expects it.
    pub fn press(&self, how: Press, x: i32, y: i32) {
        let owner = hwnd(self.owner);
        let send = |m: u32| unsafe {
            let (w, l) = if self.version >= 4 {
                (((y as u32 & 0xFFFF) << 16 | x as u32 & 0xFFFF) as usize, ((self.id & 0xFFFF) << 16 | m & 0xFFFF) as isize)
            } else { (self.id as usize, m as isize) };
            let _ = SendNotifyMessageW(owner, self.message, WPARAM(w), LPARAM(l));
        };
        unsafe { let _ = AllowSetForegroundWindow(window_process(owner)); }
        const NIN_SELECT: u32 = WM_USER;
        match how {
            Press::Hover => send(WM_MOUSEMOVE),
            Press::Left => { send(WM_LBUTTONDOWN); send(WM_LBUTTONUP); if self.version >= 3 { send(NIN_SELECT); } }
            Press::Double => { send(WM_LBUTTONDBLCLK); send(WM_LBUTTONUP); }
            Press::Middle => { send(WM_MBUTTONDOWN); send(WM_MBUTTONUP); }
            Press::Right => { send(WM_RBUTTONDOWN); send(WM_RBUTTONUP); if self.version >= 3 { send(WM_CONTEXTMENU); } }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layout_is_the_one_programs_send() {
        // 8 bytes of ours to the head, then NOTIFYICONDATAW with 32-bit handles: 956 bytes.
        assert_eq!(size_of::<Sent>(), 8 + 956);
        assert_eq!(std::mem::offset_of!(Sent, tip), 8 + 24);
        assert_eq!(std::mem::offset_of!(Sent, version), 8 + 800);
        assert_eq!(std::mem::offset_of!(Sent, guid), 8 + 936);
    }
}
