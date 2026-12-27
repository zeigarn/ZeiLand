// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
use zei_core::{Pixels, Rect, pixels::{self, Dress}};
use zei_gfx::Painter;
use zei_shell::util::shell_icon;

pub const TILE: u32 = 192;

/// Reads an icon from the shell and dresses it, if wanted. On the icon thread.
pub fn load(source: &str, dress: Option<Dress>) -> Option<Pixels> {
    let mut px = shell_icon(source, 256)?;
    // Windows sets an icon that only exists in small sizes into a thin frame; the small one alone looks better.
    if framed(&px) { px = shell_icon(source, 48).unwrap_or(px); }
    Some(match dress { Some(d) => pixels::tile(&px, TILE, d), None => px })
}

fn framed(px: &Pixels) -> bool {
    if px.w < 200 { return false; }
    let line = (0..px.w).filter(|x| (0..6).any(|y| px.at(*x, y)[3] > 20)).count() as u32 > px.w * 8 / 10;
    // Between the frame and the small picture in the middle there is nothing.
    line && (px.w / 10..px.w / 4).all(|i| px.at(i, px.h / 2)[3] < 20 && px.at(px.w / 2, i)[3] < 20)
}

/// Our own icons, by the names they have in the dock.
pub fn draw_own(p: &mut Painter, which: &str, r: Rect) -> bool { which.strip_prefix("own:").is_some_and(|w| p.own_sign(w, r)) }

#[cfg(test)]
mod tests {
    use super::*;

    /// Our wallpapers, to look at.
    #[test]
    #[ignore]
    fn papers() {
        let Ok(out) = std::env::var("ZL_PAPERS") else { return };
        for (n, w, h, day) in [("night", 2560, 1440, false), ("day", 2560, 1440, true), ("wide", 3440, 1440, false), ("tall", 1080, 1920, true)] {
            let t = std::time::Instant::now();
            let p = zei_core::paper::wall(w, h, day);
            println!("{n}: {} ms", t.elapsed().as_millis());
            zei_gfx::save_png(&p, &std::path::Path::new(&out).join(format!("paper-{n}.png"))).unwrap();
        }
    }

    /// All icons of this computer in every dress, to look at: cargo test -p zeiland sheet -- --ignored
    #[test]
    #[ignore]
    fn sheet() {
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED) };
        let Ok(out) = std::env::var("ZL_SHEET") else { return };
        let apps = zei_shell::apps::load();
        const S: u32 = 88;
        let cols = 5;
        let icons: Vec<Pixels> = apps.iter().filter_map(|a| load(&a.icon_of(), None)).collect();
        let rows = icons.len().div_ceil(cols) as u32;
        let mut sheet = Pixels::new(cols as u32 * (S * 4 + 24), rows * (S + 8));
        for y in 0..sheet.h { for x in 0..sheet.w { sheet.set(x, y, [120, 90, 70, 255]); } }
        for (i, px) in icons.iter().enumerate() {
            let (cx, cy) = ((i % cols) as u32 * (S * 4 + 24), (i / cols) as u32 * (S + 8));
            for (j, d) in [None, Some(Dress::Light), Some(Dress::Own), Some(Dress::One(zei_core::rgb(0xF5EBD2)))].into_iter().enumerate() {
                let t = match d { Some(d) => pixels::tile(px, 80, d), None => px.clone() };
                for y in 0..80 { for x in 0..80 {
                    let p = t.at(x * t.w / 80, y * t.h / 80);
                    let at = (cx + 4 + j as u32 * S + x, cy + 4 + y);
                    let g = sheet.at(at.0, at.1);
                    let v: [u8; 4] = std::array::from_fn(|c| (p[c] as u32 + g[c] as u32 * (255 - p[3] as u32) / 255).min(255) as u8);
                    sheet.set(at.0, at.1, v);
                } }
            }
        }
        zei_gfx::save_png(&sheet, std::path::Path::new(&out)).unwrap();
    }
}
