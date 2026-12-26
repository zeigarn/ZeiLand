use zei_core::{Pixels, pixels, vec2, *};
use zei_gfx::{Face, Painter, icon};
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

/// Our own icons, drawn the way the others look.
pub fn draw_own(p: &mut Painter, which: &str, r: Rect) -> bool {
    let radius = r.w * 0.225;
    let mut tile = |top: u32, bottom: u32, glyph: char, face: Face, ink: Color, size: f32| {
        p.squircle_gradient(r, radius, rgb(top), rgb(bottom));
        p.icon(glyph, r.center(), r.w * size, ink, face);
    };
    match which {
        "own:apps" => {
            p.squircle_gradient(r, radius, rgb(0xFDFDFF), rgb(0xE4E6EC));
            let colors = [0xFF453A, 0xFF9F0A, 0xFFD60A, 0x30D158, 0x40C8E0, 0x0A84FF, 0x5E5CE6, 0xBF5AF2, 0xFF375F];
            let (s, gap) = (r.w * 0.165, r.w * 0.065);
            let start = r.w / 2.0 - (s * 3.0 + gap * 2.0) / 2.0;
            for (i, c) in colors.iter().enumerate() {
                let q = rect(r.x + start + (i % 3) as f32 * (s + gap), r.y + start + (i / 3) as f32 * (s + gap), s, s);
                p.squircle(q, s * 0.28, rgb(*c));
            }
        }
        "own:settings" => tile(0x9A9AA2, 0x5C5C64, icon::GEAR_SIX, Face::IconFill, WHITE, 0.66),
        "own:downloads" => tile(0x5AC8FA, 0x0A6CFF, icon::DOWNLOAD_SIMPLE, Face::IconBold, WHITE, 0.52),
        "own:bin" | "own:bin-full" => {
            p.squircle_gradient(r, radius, rgb(0xF4F5F8), rgb(0xD9DBE2));
            p.icon(icon::TRASH, vec2(r.cx(), r.cy()), r.w * 0.58, rgb(0x55585F), if which == "own:bin" { Face::Icon } else { Face::IconFill });
        }
        _ => return false,
    }
    true
}
