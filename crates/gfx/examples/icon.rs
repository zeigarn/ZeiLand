//! Draws the program's icon: cargo run -p zei-gfx --example icon -- crates/app/res/zeiland.ico
use std::path::Path;
use zei_core::*;
use zei_gfx::*;

fn main() -> Result<()> {
    let to = std::env::args().nth(1).unwrap_or("zeiland.ico".into());
    let gpu = Gpu::new(false)?;
    let mut all: Vec<(u32, Vec<u8>)> = vec![];
    for n in [16u32, 20, 24, 32, 40, 48, 64, 128, 256] {
        // Drawn four times as large and averaged: cleaner edges at 16 pixels than any hinting.
        let k = if n < 64 { 4 } else { 1 };
        let size = n * k;
        let s = size as f32;
        let back = Backdrop::new(&gpu, size, size)?;
        back.paint(|p| {
            p.gradient(rect(0.0, 0.0, s, s), 0.0, rgb(0x5B8CFF), rgb(0x7A3BFF));
            p.circle(vec2(s * 0.80, s * 0.16), s * 0.34, rgb(0xFF7AC6).alpha(0.75));
            p.circle(vec2(s * 0.14, s * 0.92), s * 0.36, rgb(0x29E0FF).alpha(0.70));
        })?;
        let picture = gpu.image(&back.pixels()?)?;
        let mut surface = Surface::offscreen(&gpu, size, size)?;
        surface.frame(1.0, Some(&back), (0.0, 0.0), |p| {
            let r = rect(0.0, 0.0, s, s).inset(s * 0.03);
            p.image(&picture, r, 1.0, r.w * 0.225);
            // A piece of glass on it, and the letter on the glass.
            let g = r.inset(r.w * if n < 32 { 0.10 } else { 0.13 });
            p.glass(&Glass { shadow: 0.35, shadow_soft: s * 0.10, shadow_down: s * 0.03, bezel: s * 0.09, thickness: s * 0.12, blur: (s / 40.0).log2().max(0.5), tint: rgb(0x0A0A14).alpha(0.52), rim: 0.8, rim_width: (s * 0.008).max(1.0), ..Glass::bar(Shape::new(g, g.w * 0.24), true) });
            p.text("Z", rect(g.x, g.y - g.h * 0.01, g.w, g.h), &TextStyle::new(g.w * 0.74, 850).center());
        })?;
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
        if n == 256 { save_png(&px, Path::new(&to).with_extension("png").as_path())?; all.push((n, std::fs::read(Path::new(&to).with_extension("png")).unwrap())); }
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
