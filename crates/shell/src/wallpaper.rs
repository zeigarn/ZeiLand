// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
use std::path::PathBuf;

use ::windows::{
    Win32::{System::Com::*, UI::{Shell::*, WindowsAndMessaging::*}},
    core::{HSTRING, Result},
};
use zei_core::{Color, Rect, rect, rgb};

use crate::{Screen, util::{take, to_rect}};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fit { Fill, Fit, Stretch, Center, Tile, Span }

#[derive(Clone, Debug, PartialEq)]
pub struct Wallpaper {
    /// None: only the colour.
    pub picture: Option<PathBuf>,
    pub fit: Fit,
    pub color: Color,
}

/// What Windows shows behind everything on a screen. Slow (COM, files): not for the drawing thread.
pub fn read(screen: &Screen) -> Result<Wallpaper> {
    unsafe {
        let desktop: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
        let (mut path, mut plain) = (String::new(), false);
        for i in 0..desktop.GetMonitorDevicePathCount()? {
            let id = take(desktop.GetMonitorDevicePathAt(i)?);
            let id = HSTRING::from(id);
            if desktop.GetMonitorRECT(&id).is_ok_and(|r| to_rect(r) == screen.area) {
                // Asked and answered with no name: one colour, and no old copy in its place.
                match desktop.GetWallpaper(&id).map(|p| take(p)) { Ok(p) => { plain = p.is_empty(); path = p; } Err(_) => {} }
                break;
            }
        }
        let bgr = desktop.GetBackgroundColor().map(|c| c.0).unwrap_or(0);
        let color = rgb((bgr & 0xFF) << 16 | bgr & 0xFF00 | bgr >> 16 & 0xFF);
        let fit = match desktop.GetPosition().unwrap_or(DWPOS_FILL) {
            DWPOS_FIT => Fit::Fit, DWPOS_STRETCH => Fit::Stretch, DWPOS_CENTER => Fit::Center, DWPOS_TILE => Fit::Tile, DWPOS_SPAN => Fit::Span, _ => Fit::Fill,
        };
        // Windows keeps its own copy under a name without ending; the original may be gone.
        let picture = Some(PathBuf::from(path)).filter(|p| p.is_file()).or_else(|| copy().filter(|_| screen.primary && !plain));
        Ok(Wallpaper { picture, fit, color })
    }
}

/// Windows' own copy of the picture of the first screen.
pub fn copy() -> Option<PathBuf> { Some(PathBuf::from(std::env::var_os("APPDATA")?).join(r"Microsoft\Windows\Themes\TranscodedWallpaper")).filter(|p| p.is_file()) }

/// Another picture for one screen; the others keep theirs. Slow too.
pub fn set(screen: &Screen, picture: &std::path::Path) -> Result<()> {
    unsafe {
        let desktop: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
        // On an only screen it is set for all: then Windows keeps the name of the picture, not that of its own copy.
        let screens = desktop.GetMonitorDevicePathCount()?;
        for i in 0..screens {
            let id = HSTRING::from(take(desktop.GetMonitorDevicePathAt(i)?));
            if screens == 1 { return desktop.SetWallpaper(None, &HSTRING::from(picture)); }
            if desktop.GetMonitorRECT(&id).is_ok_and(|r| to_rect(r) == screen.area) { return desktop.SetWallpaper(&id, &HSTRING::from(picture)); }
        }
        Err(::windows::core::Error::empty())
    }
}

/// No picture on any screen, only the colour.
pub fn none() { unsafe { let _ = SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, Some(::windows::core::w!("").as_ptr() as *mut _), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE); } }

/// Where a picture of `w` × `h` lies on a screen of the size of `area` (relative to the screen).
pub fn place(fit: Fit, w: f32, h: f32, area: Rect, desktop: Rect) -> Rect {
    let whole = rect(0.0, 0.0, area.w, area.h);
    let by = |k: f32, r: Rect| Rect::centered(r.center(), w * k, h * k);
    match fit {
        Fit::Fill => by((area.w / w).max(area.h / h), whole),
        Fit::Fit => by((area.w / w).min(area.h / h), whole),
        Fit::Stretch => whole,
        Fit::Center => by(1.0, whole),
        Fit::Tile => rect(0.0, 0.0, w, h),
        Fit::Span => by((desktop.w / w).max(desktop.h / h), desktop.offset(-area.x, -area.y)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places() {
        let s = rect(0.0, 0.0, 200.0, 100.0);
        assert_eq!(place(Fit::Fill, 100.0, 100.0, s, s), rect(0.0, -50.0, 200.0, 200.0));
        assert_eq!(place(Fit::Fit, 100.0, 100.0, s, s), rect(50.0, 0.0, 100.0, 100.0));
        let right = rect(200.0, 0.0, 200.0, 100.0);
        assert_eq!(place(Fit::Span, 400.0, 100.0, right, rect(0.0, 0.0, 400.0, 100.0)), rect(-200.0, 0.0, 400.0, 100.0));
    }
}
