// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! What the shell sees on this PC, as numbers and program names; with a file name, also a sheet of icon tiles.
use std::time::Instant;
use zei_shell::*;

fn main() {
    util::worker("see", || {
        let t = Instant::now();
        for s in screens::all() { println!("{s:?}\n  {:?}", wallpaper::read(&s)); }
        println!("screens and wallpaper {:?}", t.elapsed());
        let t = Instant::now();
        let apps = Apps::new(apps::load());
        println!("{} programs, {} games in {:?}", apps.list.len(), apps.list.iter().filter(|a| a.game).count(), t.elapsed());
        println!("pins: {:?}", apps::windows_pins(&apps));
        let mut w = Windows::default();
        let t = Instant::now();
        w.refresh(&apps);
        println!("{} windows in {:?}", w.list.len(), t.elapsed());
        let t = Instant::now();
        w.refresh(&apps);
        println!("again in {:?}", t.elapsed());
        for x in &w.list { println!("  {} {}", apps.by_id(&x.app).map(|a| a.name.as_str()).or(w.names.get(&x.app).map(|n| n.as_str())).unwrap_or("?"), if x.minimized { "(minimized)" } else { "" }); }
        println!("full screen: {:?}", windows::full_screen());
        if let Some(out) = std::env::args().nth(1) {
            let t = Instant::now();
            const N: u32 = 96;
            let mut sheet = zei_core::Pixels::new(N * 16, N * 9);
            let mut n = 0;
            for a in apps.list.iter().take(144) {
                let Some(icon) = util::shell_icon(&a.icon_of(), 256) else { println!("no icon: {}", a.name); continue };
                let tile = zei_core::pixels::tile(&icon, N - 12, zei_core::pixels::Dress::Own);
                for y in 0..tile.h { for x in 0..tile.w {
                    let mut p = tile.at(x, y);
                    for c in 0..3 { p[c] = p[c].saturating_add(((255 - p[3] as u32) * [90, 60, 40][c] / 255) as u8); }
                    p[3] = 255;
                    sheet.set(n % 16 * N + 6 + x, n / 16 * N + 6 + y, p);
                } }
                n += 1;
            }
            println!("{n} tiles in {:?}", t.elapsed());
            std::fs::write(out, [&sheet.w.to_le_bytes()[..], &sheet.h.to_le_bytes(), &sheet.data].concat()).unwrap();
        }
    }).join().unwrap();
}
