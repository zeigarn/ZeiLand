// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! What Windows says has changed on the screen, picture by picture: only the places, never the pictures.
//! With a word behind it: also with a small window of ours, kept out of the picture, that changes all the time.
use {std::time::{Duration, Instant}, windows::{Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*}, core::w}, zei_gfx::*};
fn main() {
    let gpu = Gpu::new(true).unwrap();
    let m = unsafe { MonitorFromPoint(Default::default(), MONITOR_DEFAULTTOPRIMARY) };
    let c = ScreenCapture::start(&gpu, m.0 as isize, || {}).unwrap();
    let own = std::env::args().nth(1).map(|_| unsafe {
        let h = CreateWindowExW(WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, w!("Static"), w!(""), WS_POPUP | WS_VISIBLE, 40, 40, 90, 90, None, None, None, None).unwrap();
        let _ = SetWindowDisplayAffinity(h, WDA_EXCLUDEFROMCAPTURE); h
    });
    for i in 0..12 {
        let t = Instant::now();
        while t.elapsed() < Duration::from_millis(250) {
            if let Some(h) = own { unsafe {
                let mut msg = MSG::default(); while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() { DispatchMessageW(&msg); }
                let dc = GetDC(Some(h)); let b = CreateSolidBrush(COLORREF(t.elapsed().as_millis() as u32 * 900 + i)); FillRect(dc, &RECT { left: 0, top: 0, right: 90, bottom: 90 }, b); let _ = DeleteObject(b.into()); ReleaseDC(Some(h), dc);
            } }
            std::thread::sleep(Duration::from_millis(16));
        }
        let all = c.changed();
        println!("{} changes, {} of them where our own window is: {:?}", all.len(), all.iter().filter(|r| r.x >= 40.0 && r.y >= 40.0 && r.right() <= 130.0 && r.bottom() <= 130.0).count(), all.iter().take(3).collect::<Vec<_>>());
    }
}
