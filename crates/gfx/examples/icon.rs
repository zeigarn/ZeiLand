// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Draws the program's icon: cargo run -p zei-gfx --example icon -- crates/app/res/zeiland.ico [one of its own things: apps, bin …]
use std::path::Path;
use zei_core::*;
use zei_gfx::*;

/// Averaged, still premultiplied.
fn small(px: &Pixels, n: u32, k: u32) -> Pixels {
    let mut out = Pixels::new(n, n);
    for y in 0..n { for x in 0..n {
        let mut sum = [0u32; 4];
        for (dx, dy) in (0..k * k).map(|i| (i % k, i / k)) { let p = px.at(x * k + dx, y * k + dy); for c in 0..4 { sum[c] += p[c] as u32; } }
        out.set(x, y, sum.map(|v| (v / (k * k)) as u8));
    } }
    out
}

fn main() -> Result<()> {
    let to = std::env::args().nth(1).unwrap_or("zeiland.ico".into());
    let own = std::env::args().nth(2).unwrap_or_default();
    let gpu = Gpu::new(false)?;
    let mut all: Vec<(u32, Vec<u8>)> = vec![];
    for n in [16u32, 20, 24, 32, 40, 48, 64, 128, 256] {
        // Drawn four times as large and averaged: cleaner edges at 16 pixels than any hinting.
        let k = 4;
        let size = n * k;
        let s = size as f32;
        let mut surface = Surface::offscreen(&gpu, size, size)?;
        surface.frame(1.0, None, (0.0, 0.0), |p| { let r = rect(0.0, 0.0, s, s).inset(s * if n <= 24 { 0.0 } else { 0.02 }); if own.is_empty() { p.sign(r, n <= 24) } else { p.own_sign(&own, r); } })?;
        let px = surface.pixels()?;
        let mut out = Pixels::new(n, n);
        for y in 0..n { for x in 0..n {
            let mut sum = [0u32; 4];
            for (dx, dy) in (0..k * k).map(|i| (i % k, i / k)) { let p = px.at(x * k + dx, y * k + dy); for c in 0..4 { sum[c] += p[c] as u32; } }
            let mut q = sum.map(|v| (v / (k * k)) as u8);
            // Icons are not premultiplied.
            if q[3] > 0 { for c in 0..3 { q[c] = (q[c] as u32 * 255 / q[3] as u32).min(255) as u8; } }
            out.set(x, y, q);
        } }
        let averaged = small(&px, n, k);
        if n == 256 { save_png(&averaged, Path::new(&to).with_extension("png").as_path())?; all.push((n, std::fs::read(Path::new(&to).with_extension("png")).unwrap())); }
        else {
            let mut b: Vec<u8> = vec![];
            for v in [40i32, n as i32, n as i32 * 2] { b.extend(v.to_le_bytes()); }
            b.extend([1, 0, 32, 0]);
            b.extend([0; 24]);
            for y in (0..n).rev() { for x in 0..n { b.extend(out.at(x, y)); } }
            b.extend(vec![0u8; (n.div_ceil(32) * 4 * n) as usize]); // the old mask, unused
            all.push((n, b));
        }
    }
    let mut f: Vec<u8> = vec![0, 0, 1, 0, all.len() as u8, 0];
    let mut at = 6 + 16 * all.len() as u32;
    for (n, b) in &all { f.extend([(*n % 256) as u8, (*n % 256) as u8, 0, 0, 1, 0, 32, 0]); f.extend((b.len() as u32).to_le_bytes()); f.extend(at.to_le_bytes()); at += b.len() as u32; }
    for (_, b) in &all { f.extend(b); }
    std::fs::write(&to, f).unwrap();
    Ok(())
}
