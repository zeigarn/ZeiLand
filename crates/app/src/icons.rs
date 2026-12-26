use zei_core::{Pixels, Rect, pixels};
use zei_gfx::Painter;
use zei_shell::util::shell_icon;

pub const TILE: u32 = 192;

/// Reads an icon from the shell, as a tile if wanted. On the icon thread.
pub fn load(source: &str, tile: bool) -> Option<Pixels> {
    let mut px = shell_icon(source, 256)?;
    // Windows sets an icon that only exists in small sizes into a thin frame; the small one alone looks better.
    if framed(&px) { px = shell_icon(source, 48).unwrap_or(px); }
    Some(if tile { pixels::tile(&px, TILE) } else { px })
}

fn framed(px: &Pixels) -> bool {
    if px.w < 200 { return false; }
    let line = (0..px.w).filter(|x| (0..6).any(|y| px.at(*x, y)[3] > 20)).count() as u32 > px.w * 8 / 10;
    // Between the frame and the small picture in the middle there is nothing.
    line && (px.w / 10..px.w / 4).all(|i| px.at(i, px.h / 2)[3] < 20 && px.at(px.w / 2, i)[3] < 20)
}

/// Our own icons, by the names they have in the dock.
pub fn draw_own(p: &mut Painter, which: &str, r: Rect) -> bool { which.strip_prefix("own:").is_some_and(|w| p.own_sign(w, r)) }
