// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Live pictures of windows, drawn by the compositor itself into one of ours. They lie under what we draw, so a hole in
//! our drawing shows them, with any shape of corner.
use ::windows::Win32::{Foundation::*, Graphics::Dwm::*};
use zei_core::{Rect, Vec2, vec2};

use crate::util::hwnd;

pub struct Preview { id: isize, pub source: isize, last: Option<(RECT, u8)> }

impl Preview {
    pub fn new(ours: isize, source: isize) -> Option<Preview> {
        unsafe { DwmRegisterThumbnail(hwnd(ours), hwnd(source)).ok().map(|id| Preview { id, source, last: None }) }
    }

    /// The window's size, for the shape of its picture.
    pub fn size(&self) -> Option<Vec2> {
        unsafe { DwmQueryThumbnailSourceSize(self.id).ok().filter(|s| s.cx > 0 && s.cy > 0).map(|s| vec2(s.cx as f32, s.cy as f32)) }
    }

    /// Shows it in a part of our window, in pixels.
    pub fn place(&mut self, r: Rect, opacity: f32) {
        let rc = RECT { left: r.x.round() as i32, top: r.y.round() as i32, right: r.right().round() as i32, bottom: r.bottom().round() as i32 };
        let state = (rc, (opacity.clamp(0.0, 1.0) * 255.0) as u8);
        if self.last == Some(state) { return; }
        self.last = Some(state);
        let p = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY,
            rcDestination: rc, opacity: state.1, fVisible: (state.1 > 0).into(), fSourceClientAreaOnly: false.into(), ..Default::default()
        };
        unsafe { let _ = DwmUpdateThumbnailProperties(self.id, &p); }
    }
}

impl Drop for Preview { fn drop(&mut self) { unsafe { let _ = DwmUnregisterThumbnail(self.id); } } }
